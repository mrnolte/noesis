//! The cache of ontologies loaded over the network, shared by all projects and processes.
//!
//! What belongs to one address is named after the hash of its IRI (the key):
//!
//! - The folder `<key>` is the entry of a resource: `content.<ext>` holds the bytes as served (the same path through
//!   every refresh, so a document loaded from it stays the same document), `meta.txt` the IRI, ETag, Last-Modified,
//!   content type, fetch and check times, the BLAKE3 hash of the content and the name of the content file.
//! - `<key>.alias` holds the IRI an address redirects to and when the request that found it left.
//! - `<key>.lock` is empty and stays. Whoever changes the entry or the alias of the address locks it, never
//!   two addresses at once: operations cannot block each other for good. Under the lock files are renamed and small
//!   ones written, and content of the cache is read where it must be checked; new content is written before.
//!
//! Time decides between answers: the entry and the alias of an address each carry the time their request left, the
//! later one says whether the address answers itself, and an answer to an earlier request replaces neither. A time
//! in the future comes from a clock that was wrong and counts as the earliest.
//!
//! Replacing `meta.txt` publishes a version: before that its content waits as `content.next`, afterwards it takes its
//! place. Readers do not lock. They take the content that has the hash the metadata name, from either file, so they
//! see the previous version or the new one, also where a writer ended in between or the folder is read-only; the
//! next access that gets the lock completes what is left. Where the file system has no locks, writers at the same
//! time may cost a cache miss, never a mix. Directory-sync durability is not provided.

use std::fmt;
use std::fs::{self, File};
use std::io;
use std::ops::Deref;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use atomic_file::{Policy, Prepared};
use camino::{Utf8Path, Utf8PathBuf};
use tasks::pause;

use crate::lock::{Lock, TryLock};

const META: &str = "meta.txt";

/// The content of a version until it is published and in its place.
const NEXT: &str = "content.next";

/// How long a change waits for others at the same address, who hold the lock only for work on local files.
const PATIENCE: Duration = Duration::from_secs(10);

/// After this time the temporary file of a writer is left over: writing the largest download takes less.
const ABANDONED: Duration = Duration::from_secs(60 * 60);

/// How often a reader starts again when writers publish while it reads.
const READS: usize = 3;

/// The cache folder.
#[derive(Clone, Debug)]
pub struct Cache {
    dir: Utf8PathBuf,
    patience: Duration,
    try_lock: TryLock,
}

/// One cached ontology.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheEntry {
    /// The IRI after redirects.
    pub iri: String,
    /// The ETag of the response, for conditional requests.
    pub etag: Option<String>,
    /// The Last-Modified date of the response, for conditional requests.
    pub last_modified: Option<String>,
    /// The media type the server named.
    pub content_type: Option<String>,
    /// When the content was downloaded, in whole seconds.
    pub fetched: SystemTime,
    /// When the last request left that downloaded or confirmed the content (the validity counts from here).
    pub checked: SystemTime,
    /// The BLAKE3 hash of the content, in hex.
    pub hash: String,
    /// The file with the content; it may hold another version by the time it is read.
    pub content: Utf8PathBuf,
    /// The content these metadata belong to.
    pub bytes: Bytes,
}

/// The content of an entry, shared by its copies.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Bytes(Arc<Vec<u8>>);

impl Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(bytes: Vec<u8>) -> Bytes {
        Bytes(Arc::new(bytes))
    }
}

impl From<&str> for Bytes {
    fn from(text: &str) -> Bytes {
        text.as_bytes().to_vec().into()
    }
}

/// The length alone: the content may be hundreds of megabytes.
impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0.len())
    }
}

/// What a response brings into the cache.
#[derive(Clone, Debug, Default)]
pub struct Response<'a> {
    /// The IRI requested.
    pub requested: &'a str,
    /// The addresses that redirected on the way from the requested IRI, in any order.
    pub redirects: &'a [String],
    /// The IRI after redirects.
    pub iri: &'a str,
    /// The body.
    pub bytes: Bytes,
    /// The ETag header.
    pub etag: Option<String>,
    /// The Last-Modified header.
    pub last_modified: Option<String>,
    /// The Content-Type header.
    pub content_type: Option<String>,
}

/// What the confirmation of a version (HTTP 304) meets in the cache.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirmation {
    /// The cache still holds the version: its entry, checked at the time of the request or later.
    Confirmed(CacheEntry),
    /// The cache holds other content by now, which the server did not confirm: its entry, as it was stored.
    Superseded(CacheEntry),
    /// The cache holds no whole content any more.
    Gone,
}

impl Cache {
    /// The cache in `dir`; the folder is created on the first write.
    pub fn new(dir: impl Into<Utf8PathBuf>) -> Cache {
        Cache {
            dir: dir.into(),
            patience: PATIENCE,
            try_lock: File::try_lock,
        }
    }

    /// The cache a content file ([`CacheEntry::content`]) lies in.
    pub fn holding(content: &Utf8Path) -> Option<Cache> {
        Some(Cache::new(content.parent()?.parent()?))
    }

    /// The same cache, whose changes fail once others kept them waiting for `patience`.
    #[must_use]
    pub fn with_patience(self, patience: Duration) -> Cache {
        Cache { patience, ..self }
    }

    /// The per-user cache folder: `%LOCALAPPDATA%\Noesis\cache` on Windows, `~/Library/Caches/Noesis` on macOS,
    /// `$XDG_CACHE_HOME/noesis` (or `~/.cache/noesis`) elsewhere.
    pub fn default_dir() -> Option<Utf8PathBuf> {
        let base = Utf8PathBuf::from_path_buf(dirs::cache_dir()?).ok()?;
        Some(if cfg!(windows) {
            base.join("Noesis").join("cache")
        } else if cfg!(target_os = "macos") {
            base.join("Noesis")
        } else {
            base.join("noesis")
        })
    }

    /// The cache folder.
    pub fn dir(&self) -> &Utf8Path {
        &self.dir
    }

    /// The entry for `iri` (requested or after redirects), if the cache holds a whole version of it.
    pub fn lookup(&self, iri: &str) -> Option<CacheEntry> {
        self.entry(&self.target(iri)?)
    }

    /// When the entry for `iri` ([`lookup`](Cache::lookup)) was last checked, by its metadata alone: whether the
    /// content is whole is not looked at.
    pub fn checked(&self, iri: &str) -> Option<SystemTime> {
        let target = self.target(iri)?;
        let entry = self.place(&target).published().ok()??;
        Some(entry.checked)
    }

    /// The entry of the resource `iri` itself, like [`lookup`](Cache::lookup) but without following an alias: the one
    /// whose ETag and date a request for `iri` may name.
    pub fn entry(&self, iri: &str) -> Option<CacheEntry> {
        let place = self.place(iri);
        let (entry, waits) = place.current().ok()??;
        // Its writer ended early, or is about to put the content in its place: then it holds the lock.
        if waits && let Ok(lock) = self.lock(&place, Duration::ZERO) {
            place.complete(&lock);
        }
        Some(entry)
    }

    /// Stores `response` to a request that left at `now` and returns the entry the cache holds then: that of a later
    /// request (its `checked` is later) if there is one. The addresses that redirected lead there from now on.
    pub fn store(&self, response: &Response<'_>, now: SystemTime) -> io::Result<CacheEntry> {
        let place = self.place(response.iri);
        let entry = place.entry_of(response, now);
        // The long part, before the lock.
        let prepared = atomic_file::prepare(place.folder.join(NEXT), &entry.bytes, &Policy::CACHE)?;
        let entry = {
            let lock = self.lock(&place, self.patience)?;
            place.complete(&lock);
            let later = place
                .published()?
                .filter(|held| trusted(held.checked) > now)
                .and_then(|_| place.current().ok()?);
            let entry = match later {
                Some((later, _)) => later,
                None => {
                    place.publish(&lock, prepared, &entry)?;
                    entry
                }
            };
            place.forget_alias(now);
            entry
        };
        self.lead(response.requested, response.redirects, &entry.iri, now)?;
        Ok(entry)
    }

    /// Records that the request for `requested`, which left at `now`, ended at the resource of `entry` through
    /// `redirects` ([`Response::redirects`]), and that the server confirmed the content of `entry` (HTTP 304): only a
    /// version with that content is confirmed.
    pub fn confirm(
        &self,
        requested: &str,
        redirects: &[String],
        entry: &CacheEntry,
        now: SystemTime,
    ) -> io::Result<Confirmation> {
        let place = self.place(&entry.iri);
        let confirmation = {
            let lock = self.lock(&place, self.patience)?;
            place.complete(&lock);
            let confirmation = match place.current().ok().flatten() {
                None => return Ok(Confirmation::Gone),
                Some((held, _)) if held.hash != entry.hash => Confirmation::Superseded(held),
                Some((held, _)) if trusted(held.checked) > now => Confirmation::Confirmed(held),
                Some((held, _)) => {
                    let entry = CacheEntry {
                        checked: now,
                        ..held
                    };
                    write(&place.folder.join(META), meta(&entry).as_bytes())?;
                    Confirmation::Confirmed(entry)
                }
            };
            place.forget_alias(now);
            confirmation
        };
        self.lead(requested, redirects, &entry.iri, now)?;
        Ok(confirmation)
    }

    /// Makes `requested` and `redirects` lead to `iri`, except `iri` itself and those a request after `now` found to
    /// lead elsewhere.
    fn lead(
        &self,
        requested: &str,
        redirects: &[String],
        iri: &str,
        now: SystemTime,
    ) -> io::Result<()> {
        let mut led: Vec<&str> = Vec::new();
        for from in std::iter::once(requested).chain(redirects.iter().map(String::as_str)) {
            if from == iri || led.contains(&from) {
                continue;
            }
            led.push(from);
            let place = self.place(from);
            let _lock = self.lock(&place, self.patience)?;
            if place
                .alias()
                .is_ok_and(|alias| alias.is_some_and(|a| trusted(a.found) > now))
            {
                continue;
            }
            write(&place.alias, format!("{iri}\n{}\n", nanos(now)).as_bytes())?;
        }
        Ok(())
    }

    /// The address whose entry serves `iri`; `None` if that is unknown, as a file cannot be read.
    fn target(&self, iri: &str) -> Option<String> {
        self.place(iri)
            .target()
            .inspect_err(|err| {
                logging::warn!(
                    "cannot read the web cache",
                    iri = logging::iri(iri),
                    why = err
                )
            })
            .ok()
    }

    /// Locks `place` for changes.
    fn lock(&self, place: &Place<'_>, patience: Duration) -> io::Result<Lock> {
        fs::create_dir_all(&self.dir)?;
        Lock::take(&place.lock, patience, self.try_lock)
    }

    /// Where the cache keeps what belongs to the address `iri`.
    fn place<'a>(&self, iri: &'a str) -> Place<'a> {
        let key = key(iri);
        Place {
            iri,
            alias: self.dir.join(format!("{key}.alias")),
            lock: self.dir.join(format!("{key}.lock")),
            folder: self.dir.join(key),
        }
    }
}

/// The files of one address.
struct Place<'a> {
    iri: &'a str,
    folder: Utf8PathBuf,
    alias: Utf8PathBuf,
    lock: Utf8PathBuf,
}

/// Where an address redirects to.
struct Alias {
    to: String,
    /// When the request left that found the redirect.
    found: SystemTime,
}

impl Place<'_> {
    /// The address whose entry serves this one: its own, unless a later request found it redirecting.
    fn target(&self) -> io::Result<String> {
        let own = self.published()?.map(|entry| trusted(entry.checked));
        Ok(match self.alias()? {
            Some(alias) if own.is_none_or(|own| trusted(alias.found) >= own) => alias.to,
            _ => self.iri.to_owned(),
        })
    }

    fn alias(&self) -> io::Result<Option<Alias>> {
        let Some(text) = read(&self.alias)? else {
            return Ok(None);
        };
        let text = String::from_utf8_lossy(&text);
        let mut lines = text.lines();
        let to = lines.next().unwrap_or_default().trim().to_owned();
        let found = match lines.next().and_then(|line| line.parse().ok()) {
            Some(nanos) => UNIX_EPOCH + Duration::from_nanos(nanos),
            // Earlier versions wrote no time.
            None => fs::metadata(&self.alias)?.modified()?,
        };
        Ok(Some(Alias { to, found }))
    }

    /// Removes the alias unless a request after `now` found it. One that stays is older than the entry and leads
    /// nowhere.
    fn forget_alias(&self, now: SystemTime) {
        let forgotten = self.alias().and_then(|alias| match alias {
            Some(alias) if trusted(alias.found) <= now => {
                atomic_file::retry(&self.alias, &Policy::CACHE, || fs::remove_file(&self.alias))
            }
            _ => Ok(()),
        });
        if let Err(err) = forgotten {
            logging::warn!(
                "cannot remove an old cache alias",
                file = self.alias,
                why = err
            );
        }
    }

    /// The entry as the metadata say, without its content; `None` if there is none or its metadata cannot be parsed.
    fn published(&self) -> io::Result<Option<CacheEntry>> {
        let text = read(&self.folder.join(META))?;
        Ok(text
            .and_then(|text| parse_meta(&String::from_utf8_lossy(&text), &self.folder))
            .filter(|entry| entry.iri == self.iri))
    }

    /// The entry with the content its metadata name, and whether that still waits for its place. An error means that a
    /// file could not be read, so that the content may still be there.
    fn current(&self) -> io::Result<Option<(CacheEntry, bool)>> {
        let mut missing = Ok(None);
        // A writer may publish or move the content between the reads.
        for _ in 0..READS {
            let Some(entry) = self.published()? else {
                return Ok(None);
            };
            missing = Ok(None);
            let files = [
                (entry.content.clone(), false),
                (self.folder.join(NEXT), true),
            ];
            for (file, waits) in files {
                match read(&file) {
                    Ok(Some(bytes)) if hash(&bytes) == entry.hash => {
                        let bytes = bytes.into();
                        return Ok(Some((CacheEntry { bytes, ..entry }, waits)));
                    }
                    Ok(_) => {}
                    Err(err) => missing = Err(err),
                }
            }
        }
        missing
    }

    /// The entry `response` to a request that left at `now` makes.
    fn entry_of(&self, response: &Response<'_>, now: SystemTime) -> CacheEntry {
        CacheEntry {
            iri: response.iri.to_owned(),
            etag: response.etag.clone(),
            last_modified: response.last_modified.clone(),
            content_type: response.content_type.clone(),
            fetched: UNIX_EPOCH + Duration::from_secs(seconds(now)),
            checked: now,
            hash: hash(&response.bytes),
            content: self.folder.join(format!("content.{}", extension(response))),
            bytes: response.bytes.clone(),
        }
    }

    /// Replaces the entry by `entry`, whose content is `prepared`.
    fn publish(&self, lock: &Lock, prepared: Prepared, entry: &CacheEntry) -> io::Result<()> {
        prepared.replace(self.folder.join(NEXT), &Policy::CACHE)?;
        pause::point("cache.prepared");
        write(&self.folder.join(META), meta(entry).as_bytes())?;
        pause::point("cache.published");
        self.put_in_place(lock, &entry.content);
        Ok(())
    }

    /// Puts content that waits for its place there if it is published, else removes it. It stays if that cannot be
    /// told, and without the lock, when another writer may be about to publish it.
    fn complete(&self, lock: &Lock) {
        let next = self.folder.join(NEXT);
        if !lock.held() || !next.exists() {
            return;
        }
        match self.current() {
            Ok(Some((entry, true))) => self.put_in_place(lock, &entry.content),
            Ok(_) => {
                if let Err(err) =
                    atomic_file::retry(&next, &Policy::CACHE, || fs::remove_file(&next))
                {
                    logging::warn!(
                        "cannot remove cache content never published",
                        file = next,
                        why = err
                    );
                }
            }
            Err(err) => {
                logging::warn!(
                    "cannot tell whether cache content is published",
                    file = next,
                    why = err
                )
            }
        }
    }

    /// Moves the published content to `content` and removes what else is left of earlier versions. If it cannot be
    /// moved, readers take it from where it is.
    fn put_in_place(&self, lock: &Lock, content: &Utf8Path) {
        let next = self.folder.join(NEXT);
        if let Err(err) = atomic_file::retry(content, &Policy::CACHE, || fs::rename(&next, content))
        {
            // Not found: another writer moved it, where there are no locks.
            logging::warn!(
                "cannot put cache content in its place",
                file = content,
                why = err
            );
            return;
        }
        pause::point("cache.placed");
        if !lock.held() {
            return;
        }
        for old in self.folder.read_dir_utf8().into_iter().flatten().flatten() {
            if old.file_name().starts_with("content.")
                && old.path() != content
                && let Err(err) = fs::remove_file(old.path())
            {
                logging::debug!(
                    "cannot remove old cache content",
                    file = old.path(),
                    why = err
                );
            }
        }
        atomic_file::remove_abandoned(&self.folder, ABANDONED);
    }
}

/// What the file `path` holds; `None` if there is none.
fn read(path: &Utf8Path) -> io::Result<Option<Vec<u8>>> {
    match atomic_file::retry(path, &Policy::CACHE, || fs::read(path)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

/// `time` for a comparison: the earliest there is if it lies in the future, so that a clock once ahead does not keep
/// later answers out.
fn trusted(time: SystemTime) -> SystemTime {
    if time > SystemTime::now() {
        UNIX_EPOCH
    } else {
        time
    }
}

fn nanos(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX))
}

/// The hash of `bytes` as the metadata name it.
fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// The folder name of `iri`: 32 hex digits of its BLAKE3 hash.
fn key(iri: &str) -> String {
    let hex = blake3::hash(iri.as_bytes()).to_hex();
    hex[..32].to_owned()
}

/// The extension of the content file: the usual one of the format the server's media type names, else the
/// extension of the IRI if it names a format (`.rdf` stays `.rdf` there), else `owl`.
fn extension(response: &Response<'_>) -> &'static str {
    if let Some(format) = response
        .content_type
        .as_deref()
        .and_then(model::Format::from_media_type)
    {
        return format.extension();
    }
    let path = response.iri.split(['?', '#']).next().unwrap_or_default();
    let last = path.rsplit('/').next().unwrap_or_default();
    last.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .and_then(|ext| model::Format::extensions().find(|known| *known == ext))
        .unwrap_or("owl")
}

fn write(path: &Utf8Path, bytes: &[u8]) -> io::Result<()> {
    atomic_file::write(path, bytes, &Policy::CACHE).map(|_| ())
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn meta(entry: &CacheEntry) -> String {
    let mut out = String::new();
    let mut line = |key: &str, value: &str| {
        out.push_str(key);
        out.push_str(": ");
        out.push_str(&value.replace(['\r', '\n'], " "));
        out.push('\n');
    };
    line("iri", &entry.iri);
    if let Some(etag) = &entry.etag {
        line("etag", etag);
    }
    if let Some(date) = &entry.last_modified {
        line("last-modified", date);
    }
    if let Some(media) = &entry.content_type {
        line("content-type", media);
    }
    line("fetched", &seconds(entry.fetched).to_string());
    line("checked", &seconds(entry.checked).to_string());
    line(
        "checked-nanos",
        &(nanos(entry.checked) % 1_000_000_000).to_string(),
    );
    line("blake3", &entry.hash);
    if let Some(name) = entry.content.file_name() {
        line("content", name);
    }
    out
}

/// The entry the metadata `text` in `folder` describe, still without its content.
fn parse_meta(text: &str, folder: &Utf8Path) -> Option<CacheEntry> {
    let mut iri = None;
    let mut etag = None;
    let mut last_modified = None;
    let mut content_type = None;
    let mut fetched = None;
    let mut checked = None;
    // The fraction of a second of the check time; earlier versions wrote none.
    let mut fraction = 0;
    let mut hash = None;
    let mut content = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(": ") else {
            continue;
        };
        let value = value.to_owned();
        match key {
            "iri" => iri = Some(value),
            "etag" => etag = Some(value),
            "last-modified" => last_modified = Some(value),
            "content-type" => content_type = Some(value),
            "fetched" => fetched = value.parse::<u64>().ok(),
            "checked" => checked = value.parse::<u64>().ok(),
            "checked-nanos" => fraction = value.parse().unwrap_or(0),
            "blake3" => hash = Some(value),
            "content" if !value.contains(['/', '\\']) => content = Some(folder.join(value)),
            _ => {}
        }
    }
    // Damaged metadata may name a time the system cannot represent.
    let time = |s: u64| UNIX_EPOCH.checked_add(Duration::from_secs(s));
    Some(CacheEntry {
        iri: iri?,
        etag,
        last_modified,
        content_type,
        fetched: time(fetched?)?,
        checked: time(checked?)?.checked_add(Duration::from_nanos(fraction))?,
        hash: hash?,
        content: content?,
        bytes: Bytes::default(),
    })
}

#[cfg(test)]
mod tests {
    use std::fs::TryLockError;

    use super::*;

    fn cache() -> (tempfile::TempDir, Cache) {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = Utf8PathBuf::from_path_buf(dir.path().to_owned()).expect("UTF-8");
        (dir, Cache::new(path.join("cache")))
    }

    fn confirmed(confirmation: io::Result<Confirmation>) -> CacheEntry {
        match confirmation {
            Ok(Confirmation::Confirmed(entry)) => entry,
            other => panic!("not confirmed: {other:?}"),
        }
    }

    #[test]
    fn entry_round_trip_with_alias() {
        let (_dir, cache) = cache();
        let now = UNIX_EPOCH + Duration::from_secs(1_760_000_000);
        let stored = cache
            .store(
                &Response {
                    requested: "http://www.w3.org/2006/time",
                    redirects: &[],
                    iri: "https://www.w3.org/2006/time.ttl",
                    bytes: "@prefix : <x#> .".into(),
                    etag: Some("\"abc\"".to_owned()),
                    last_modified: None,
                    content_type: Some("text/turtle; charset=utf-8".to_owned()),
                },
                now,
            )
            .expect("stores");
        assert_eq!(stored.content.extension(), Some("ttl"));
        assert_eq!(
            stored.hash,
            blake3::hash(b"@prefix : <x#> .").to_hex().to_string()
        );
        assert_eq!(
            cache.lookup("http://www.w3.org/2006/time"),
            Some(stored.clone())
        );
        assert_eq!(
            cache.lookup("https://www.w3.org/2006/time.ttl"),
            Some(stored.clone())
        );
        assert_eq!(cache.lookup("http://e/other"), None);

        let later = now + Duration::from_secs(60);
        let requested = "http://www.w3.org/2006/time";
        let touched = confirmed(cache.confirm(requested, &[], &stored, later));
        assert_eq!(touched.checked, later);
        assert_eq!(touched.fetched, now);
        assert_eq!(cache.lookup("http://www.w3.org/2006/time"), Some(touched));
    }

    #[test]
    fn new_media_type_replaces_content() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let response = |content_type: &str| Response {
            requested: "http://e/o",
            iri: "http://e/o",
            bytes: "x".into(),
            content_type: Some(content_type.to_owned()),
            ..Response::default()
        };
        cache
            .store(&response("application/rdf+xml"), now)
            .expect("stores");
        let entry = cache.store(&response("text/turtle"), now).expect("stores");
        let mut files: Vec<String> = entry
            .content
            .parent()
            .expect("folder")
            .read_dir_utf8()
            .expect("lists")
            .flatten()
            .map(|e| e.file_name().to_owned())
            .collect();
        files.sort();
        assert_eq!(files, ["content.ttl", "meta.txt"]);
    }

    fn response<'a>(requested: &'a str, iri: &'a str, body: &str) -> Response<'a> {
        Response {
            requested,
            iri,
            bytes: body.into(),
            content_type: Some("text/turtle".to_owned()),
            ..Response::default()
        }
    }

    #[test]
    fn direct_store_removes_an_old_redirect_alias() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        cache
            .store(&response("http://e/A", "http://e/B", "B"), now)
            .expect("stores");
        assert_eq!(
            cache.lookup("http://e/A").map(|e| e.iri),
            Some("http://e/B".to_owned())
        );
        let direct = cache
            .store(&response("http://e/A", "http://e/A", "A"), now)
            .expect("stores");
        assert_eq!(cache.lookup("http://e/A"), Some(direct));
        // A new target replaces the alias.
        cache
            .store(&response("http://e/A", "http://e/C", "C"), now)
            .expect("stores");
        assert_eq!(
            cache.lookup("http://e/A").map(|e| e.iri),
            Some("http://e/C".to_owned())
        );
    }

    #[test]
    fn a_confirmation_of_an_old_version_keeps_the_new_entry() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let old = cache
            .store(&response("http://e/C", "http://e/C", "old"), now)
            .expect("stores");
        let new = cache
            .store(&response("http://e/C", "http://e/C", "new"), now)
            .expect("stores");
        let confirmation = cache.confirm("http://e/C", &[], &old, now);
        assert_eq!(
            confirmation.ok(),
            Some(Confirmation::Superseded(new.clone()))
        );
        let found = cache.lookup("http://e/C").expect("found");
        assert_eq!(found, new);
        assert_eq!(fs::read(&found.content).expect("reads"), b"new");
    }

    #[test]
    fn lookup_never_pairs_bytes_with_foreign_metadata() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let entry = cache
            .store(&response("http://e/D", "http://e/D", "one"), now)
            .expect("stores");
        // Another writer's bytes under the metadata of these.
        fs::write(&entry.content, b"two").expect("writes");
        assert_eq!(cache.lookup("http://e/D"), None);
        let again = cache
            .store(&response("http://e/D", "http://e/D", "two"), now)
            .expect("stores");
        assert_eq!(cache.lookup("http://e/D"), Some(again));
    }

    #[test]
    fn a_confirmation_of_a_gone_entry_publishes_nothing() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let entry = cache
            .store(&response("http://e/G", "http://e/G", "g"), now)
            .expect("stores");
        let folder = entry.content.parent().expect("folder").to_owned();
        fs::remove_dir_all(&folder).expect("removes");
        assert_eq!(
            cache.confirm("http://e/G", &[], &entry, now).ok(),
            Some(Confirmation::Gone)
        );
        assert!(!folder.join(META).exists());
    }

    #[test]
    fn a_confirmation_keeps_the_validators_stored_meanwhile() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let old = cache
            .store(&response("http://e/V", "http://e/V", "v"), now)
            .expect("stores");
        let newer = cache
            .store(
                &Response {
                    etag: Some("\"2\"".to_owned()),
                    ..response("http://e/V", "http://e/V", "v")
                },
                now,
            )
            .expect("stores");
        let touched = confirmed(cache.confirm("http://e/V", &[], &old, now));
        assert_eq!(touched.etag, newer.etag);
    }

    #[test]
    fn an_entry_without_a_lock_file_is_read_and_replaced() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let stored = cache
            .store(&response("http://e/L", "http://e/L", "l"), now)
            .expect("stores");
        fs::remove_file(cache.place("http://e/L").lock).expect("removes");
        assert_eq!(cache.lookup("http://e/L"), Some(stored));
        let next = cache
            .store(&response("http://e/L", "http://e/L", "m"), now)
            .expect("stores");
        assert_eq!(cache.lookup("http://e/L"), Some(next));
    }

    #[test]
    fn a_lookup_of_an_unknown_address_leaves_no_trace() {
        let (_dir, cache) = cache();
        assert_eq!(cache.lookup("http://e/U"), None);
        assert!(!cache.dir().exists());
    }

    #[test]
    fn a_version_that_cannot_take_its_place_is_read_all_the_same() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let old = cache
            .store(&response("http://e/P", "http://e/P", "old"), now)
            .expect("stores");
        // A folder where the content in the other format belongs.
        let taken = old.content.with_extension("owl");
        fs::create_dir_all(taken.join("full")).expect("creates");
        let rdf = Response {
            content_type: Some("application/rdf+xml".to_owned()),
            ..response("http://e/P", "http://e/P", "new")
        };
        let new = cache.store(&rdf, now).expect("stores");
        assert_eq!(cache.lookup("http://e/P"), Some(new.clone()));
        fs::remove_dir_all(&taken).expect("removes");
        // The next access completes what was left.
        assert_eq!(cache.lookup("http://e/P"), Some(new.clone()));
        assert_eq!(fs::read(&new.content).expect("content"), b"new");
        assert!(!old.content.exists());
    }

    /// Keeps the file `path` from being read, though not from being removed, until the result is dropped.
    #[cfg(windows)]
    fn unreadable(path: &Utf8Path) -> File {
        use std::os::windows::fs::OpenOptionsExt as _;
        /// `FILE_SHARE_DELETE`.
        const DELETE: u32 = 4;
        File::options()
            .read(true)
            .share_mode(DELETE)
            .open(path)
            .unwrap_or_else(|e| panic!("{e}"))
    }

    #[cfg(unix)]
    fn unreadable(path: &Utf8Path) -> Unreadable {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(0o000))
            .unwrap_or_else(|e| panic!("{e}"));
        Unreadable(path.to_owned())
    }

    /// A file without permissions; it gets them back when this is dropped.
    #[cfg(unix)]
    struct Unreadable(Utf8PathBuf);

    #[cfg(unix)]
    impl Drop for Unreadable {
        fn drop(&mut self) {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o644));
        }
    }

    #[test]
    fn content_that_cannot_be_read_for_a_moment_is_kept() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let folder = cache.place("http://e/U").folder;
        // Its place is taken: the only copy waits.
        fs::create_dir_all(folder.join("content.ttl/full")).expect("creates");
        let turtle = Response {
            content_type: Some("text/turtle".to_owned()),
            ..response("http://e/U", "http://e/U", "only")
        };
        let only = cache.store(&turtle, now).expect("stores");
        let closed = unreadable(&folder.join(NEXT));
        assert_eq!(cache.lookup("http://e/U"), None);
        let confirmed = cache.confirm("http://e/U", &[], &only, now);
        assert_eq!(confirmed.expect("answers"), Confirmation::Gone);
        drop(closed);
        assert_eq!(cache.lookup("http://e/U"), Some(only));
    }

    #[test]
    fn times_no_clock_can_show_are_no_entry() {
        let (_dir, cache) = cache();
        let folder = cache.place("http://e/T").folder;
        let store = || {
            cache
                .store(
                    &response("http://e/T", "http://e/T", "t"),
                    SystemTime::now(),
                )
                .expect("stores")
        };
        for key in ["fetched", "checked"] {
            store();
            let meta = fs::read_to_string(folder.join(META)).expect("metadata");
            let damaged: String = meta
                .lines()
                .map(|line| match line.split_once(": ") {
                    Some((found, _)) if found == key => format!("{key}: {}\n", u64::MAX),
                    _ => format!("{line}\n"),
                })
                .collect();
            assert_ne!(damaged, meta);
            fs::write(folder.join(META), damaged).expect("writes");
            assert_eq!(cache.lookup("http://e/T"), None, "{key}");
            let stored = store();
            assert_eq!(cache.lookup("http://e/T"), Some(stored), "{key}");
        }
    }

    #[test]
    fn metadata_that_cannot_be_read_are_no_missing_entry() {
        let (_dir, cache) = cache();
        let folder = cache.place("http://e/X").folder;
        fs::create_dir_all(folder.join(META)).expect("creates");
        let stored = cache.store(
            &response("http://e/X", "http://e/X", "x"),
            SystemTime::now(),
        );
        assert!(stored.is_err());
        // Nothing was replaced on the assumption that there is no entry.
        assert!(!folder.join(NEXT).exists());
    }

    #[test]
    fn temporary_files_of_dead_writers_go_with_the_next_version() {
        let (_dir, cache) = cache();
        let folder = cache.place("http://e/Z").folder;
        fs::create_dir_all(&folder).expect("creates");
        let (dead, live) = (
            folder.join(".noesis-dead.tmp"),
            folder.join(".noesis-live.tmp"),
        );
        fs::write(&live, b"half").expect("writes");
        let file = File::create(&dead).expect("creates");
        file.set_modified(SystemTime::now() - 2 * ABANDONED)
            .expect("ages");
        drop(file);
        cache
            .store(
                &response("http://e/Z", "http://e/Z", "z"),
                SystemTime::now(),
            )
            .expect("stores");
        assert!(!dead.exists());
        assert!(live.exists());
    }

    #[test]
    fn writers_without_locks_leave_a_whole_version() {
        let (_dir, cache) = cache();
        let cache = Cache {
            try_lock: |_| Err(TryLockError::Error(io::ErrorKind::Unsupported.into())),
            ..cache
        };
        let published = pause::hold("cache.published");
        let first = std::thread::spawn({
            let cache = cache.clone();
            move || {
                cache.store(
                    &response("http://e/W", "http://e/W", "one"),
                    SystemTime::now(),
                )
            }
        });
        assert!(published.reached(Duration::from_secs(20)));
        let one = cache.lookup("http://e/W").expect("published");
        assert_eq!(&one.bytes[..], b"one");
        let rdf = Response {
            content_type: Some("application/rdf+xml".to_owned()),
            ..response("http://e/W", "http://e/W", "two")
        };
        let two = cache.store(&rdf, SystemTime::now()).expect("stores");
        published.release();
        assert!(first.join().expect("ends").is_ok());
        assert_eq!(cache.lookup("http://e/W"), Some(two.clone()));
        assert_eq!(fs::read(&two.content).expect("content"), b"two");
    }

    #[test]
    fn an_alias_without_a_time_counts_from_its_file() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let earlier = now - Duration::from_secs(60);
        for iri in ["http://e/I", "http://e/J"] {
            cache
                .store(&response(iri, iri, iri), earlier)
                .expect("stores");
        }
        // As earlier versions wrote it.
        fs::write(cache.place("http://e/I").alias, "http://e/J").expect("writes");
        let leads = || cache.lookup("http://e/I").map(|entry| entry.iri);
        assert_eq!(leads().as_deref(), Some("http://e/J"));
        std::thread::sleep(Duration::from_millis(20));
        cache
            .store(
                &response("http://e/I", "http://e/I", "own"),
                SystemTime::now(),
            )
            .expect("stores");
        assert_eq!(leads().as_deref(), Some("http://e/I"));
    }

    #[test]
    fn an_older_confirmation_keeps_the_check_time() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let stored = cache
            .store(&response("http://e/T", "http://e/T", "t"), now)
            .expect("stores");
        let older = now - Duration::from_secs(60);
        assert_eq!(
            confirmed(cache.confirm("http://e/T", &[], &stored, older)),
            stored
        );
        assert_eq!(cache.lookup("http://e/T"), Some(stored));
    }

    #[test]
    fn the_latest_request_decides_where_an_address_leads() {
        const A: &str = "http://e/a";
        const B: &str = "http://e/b";
        let earlier = SystemTime::now() - Duration::from_secs(60);
        let later = earlier + Duration::from_millis(1);
        let first = |cache: &Cache| cache.store(&response(A, B, "of b"), earlier);
        let second = |cache: &Cache| cache.store(&response(B, A, "of a"), later);
        for swapped in [false, true] {
            let (_dir, cache) = cache();
            if swapped {
                second(&cache).expect("stores");
                first(&cache).expect("stores");
            } else {
                first(&cache).expect("stores");
                second(&cache).expect("stores");
            }
            // The later request found `B` redirecting and `A` answering.
            for iri in [A, B] {
                let found = cache.lookup(iri).map(|entry| entry.iri);
                assert_eq!(found.as_deref(), Some(A), "{iri}, swapped: {swapped}");
            }
            assert!(cache.entry(B).is_some());
        }
    }

    #[test]
    fn an_alias_older_than_the_own_content_leads_nowhere() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let earlier = now - Duration::from_secs(60);
        cache
            .store(&response("http://e/M", "http://e/N", "n"), earlier)
            .expect("stores");
        let alias = cache.place("http://e/M").alias;
        let old = fs::read(&alias).expect("alias");
        let own = cache
            .store(&response("http://e/M", "http://e/M", "m"), now)
            .expect("stores");
        // As a process leaves it that ends before it removes the alias.
        fs::write(&alias, old).expect("writes");
        assert_eq!(cache.lookup("http://e/M"), Some(own));
    }

    #[test]
    fn leftovers_that_cannot_be_removed_do_not_stop_storing() {
        let (_dir, cache) = cache();
        let folder = cache.place("http://e/F").folder;
        fs::create_dir_all(folder.join("content.old").join("full")).expect("creates");
        fs::create_dir_all(cache.place("http://e/Q").folder.join(NEXT)).expect("creates");
        let now = SystemTime::now();
        let stored = cache
            .store(&response("http://e/Q", "http://e/F", "f"), now)
            .expect("stores");
        assert_eq!(cache.lookup("http://e/Q"), Some(stored));
    }
}
