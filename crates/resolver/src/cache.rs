//! The cache of ontologies loaded over the network, shared by all projects.
//!
//! One folder per entry, named after the hash of the IRI after redirects (the key): `content.<ext>` holds the
//! bytes as served (the same path through every refresh, so a document loaded from it stays the same document),
//! `meta.txt` the IRI, ETag, Last-Modified, content type, fetch and check times, the BLAKE3 hash of the content and
//! the name of the content file. Files are replaced individually through a synced temporary file and rename. An
//! entry counts only while the content has the hash its metadata name, so a lookup never pairs bytes with the
//! metadata of other bytes, whoever writes at the same time. A requested IRI that redirects elsewhere has an alias
//! file `<hash>.alias` naming the key, and none once it no longer redirects. Directory-sync durability is not
//! provided.

use std::fs;
use std::io;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use camino::{Utf8Path, Utf8PathBuf};

const META: &str = "meta.txt";

/// The cache folder.
#[derive(Clone, Debug)]
pub struct Cache {
    dir: Utf8PathBuf,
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
    /// When the content was downloaded.
    pub fetched: SystemTime,
    /// When the content was last downloaded or confirmed (the validity counts from here).
    pub checked: SystemTime,
    /// The BLAKE3 hash of the content, in hex.
    pub hash: String,
    /// The file with the content.
    pub content: Utf8PathBuf,
}

/// What a response brings into the cache.
#[derive(Clone, Debug, Default)]
pub struct Response<'a> {
    /// The IRI requested.
    pub requested: &'a str,
    /// The IRI after redirects.
    pub iri: &'a str,
    /// The body.
    pub bytes: &'a [u8],
    /// The ETag header.
    pub etag: Option<String>,
    /// The Last-Modified header.
    pub last_modified: Option<String>,
    /// The Content-Type header.
    pub content_type: Option<String>,
}

impl Cache {
    /// The cache in `dir`; the folder is created on the first write.
    pub fn new(dir: impl Into<Utf8PathBuf>) -> Cache {
        Cache { dir: dir.into() }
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

    /// The entry for `iri` (requested or after redirects), if its metadata parse and its content file has the hash
    /// they name. Reads the content to check it.
    pub fn lookup(&self, iri: &str) -> Option<CacheEntry> {
        let alias = self.dir.join(format!("{}.alias", key(iri)));
        let target = fs::read_to_string(alias)
            .ok()
            .map(|text| text.trim().to_owned());
        self.entry(target.as_deref().unwrap_or(iri))
    }

    /// The entry of the resource `iri` itself, like [`lookup`](Cache::lookup) but without following an alias: the one
    /// whose ETag and date a request for `iri` may name.
    pub fn entry(&self, iri: &str) -> Option<CacheEntry> {
        let folder = self.dir.join(key(iri));
        let meta = fs::read_to_string(folder.join(META)).ok()?;
        let entry = parse_meta(&meta, &folder)?;
        let bytes = fs::read(&entry.content).ok()?;
        (entry.iri == iri && blake3::hash(&bytes).to_hex().as_str() == entry.hash).then_some(entry)
    }

    /// Stores `response` at `now` and returns the entry.
    pub fn store(&self, response: &Response<'_>, now: SystemTime) -> io::Result<CacheEntry> {
        let now = whole_seconds(now);
        let folder = self.dir.join(key(response.iri));
        fs::create_dir_all(&folder)?;
        let hash = blake3::hash(response.bytes).to_hex().to_string();
        let name = format!("content.{}", extension(response));
        let content = folder.join(&name);
        write(&content, response.bytes)?;
        let entry = CacheEntry {
            iri: response.iri.to_owned(),
            etag: response.etag.clone(),
            last_modified: response.last_modified.clone(),
            content_type: response.content_type.clone(),
            fetched: now,
            checked: now,
            hash,
            content,
        };
        write(&folder.join(META), meta(&entry).as_bytes())?;
        // Remove content left under another media type.
        for old in folder.read_dir_utf8()?.flatten() {
            let file = old.file_name();
            if file.starts_with("content.") && file != name {
                let _ = fs::remove_file(old.path());
            }
        }
        self.lead(response.requested, response.iri)?;
        Ok(entry)
    }

    /// Records that the request for `requested` ended at `entry`, which the server confirmed at `now` (HTTP 304), and
    /// returns the updated entry ([`touch`](Cache::touch)).
    pub fn confirm(
        &self,
        requested: &str,
        entry: &CacheEntry,
        now: SystemTime,
    ) -> io::Result<CacheEntry> {
        let entry = self.touch(entry, now)?;
        self.lead(requested, &entry.iri)?;
        Ok(entry)
    }

    /// Makes `requested` lead to the entry of `iri`: through an alias, or through none if they are the same.
    fn lead(&self, requested: &str, iri: &str) -> io::Result<()> {
        let alias = self.dir.join(format!("{}.alias", key(requested)));
        if requested != iri {
            write(&alias, iri.as_bytes())?;
        } else if alias.exists()
            && let Err(err) = fs::remove_file(&alias)
        {
            // The entry is there; a lookup through the stale alias finds the old target until the next request.
            tracing::warn!(%alias, %err, "cannot remove a cache alias");
        }
        Ok(())
    }

    /// Records that `entry` was confirmed at `now` (HTTP 304) and returns the updated entry: the entry the cache
    /// holds now, with only its check time new. If it holds other bytes by now (stored meanwhile), those stay and are
    /// returned unconfirmed; if it holds none, the entry is gone ([`io::ErrorKind::NotFound`]).
    pub fn touch(&self, entry: &CacheEntry, now: SystemTime) -> io::Result<CacheEntry> {
        let folder = self.dir.join(key(&entry.iri));
        let current = fs::read_to_string(folder.join(META))
            .ok()
            .and_then(|text| parse_meta(&text, &folder))
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        if current.hash != entry.hash {
            return Ok(current);
        }
        let entry = CacheEntry {
            checked: whole_seconds(now),
            ..current
        };
        write(&folder.join(META), meta(&entry).as_bytes())?;
        Ok(entry)
    }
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
    atomic_file::write(path, bytes, &atomic_file::Policy::CACHE).map(|_| ())
}

/// `time` without its fraction of a second, as `meta.txt` keeps it.
fn whole_seconds(time: SystemTime) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds(time))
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
    line("blake3", &entry.hash);
    if let Some(name) = entry.content.file_name() {
        line("content", name);
    }
    out
}

fn parse_meta(text: &str, folder: &Utf8Path) -> Option<CacheEntry> {
    let mut iri = None;
    let mut etag = None;
    let mut last_modified = None;
    let mut content_type = None;
    let mut fetched = None;
    let mut checked = None;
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
            "blake3" => hash = Some(value),
            "content" if !value.contains(['/', '\\']) => content = Some(folder.join(value)),
            _ => {}
        }
    }
    let time = |s: u64| UNIX_EPOCH + Duration::from_secs(s);
    Some(CacheEntry {
        iri: iri?,
        etag,
        last_modified,
        content_type,
        fetched: time(fetched?),
        checked: time(checked?),
        hash: hash?,
        content: content?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache() -> (tempfile::TempDir, Cache) {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = Utf8PathBuf::from_path_buf(dir.path().to_owned()).expect("UTF-8");
        (dir, Cache::new(path.join("cache")))
    }

    #[test]
    fn entry_round_trip_with_alias() {
        let (_dir, cache) = cache();
        let now = UNIX_EPOCH + Duration::from_secs(1_760_000_000);
        let stored = cache
            .store(
                &Response {
                    requested: "http://www.w3.org/2006/time",
                    iri: "https://www.w3.org/2006/time.ttl",
                    bytes: b"@prefix : <x#> .",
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
        let touched = cache.touch(&stored, later).expect("touches");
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
            bytes: b"x",
            content_type: Some(content_type.to_owned()),
            ..Response::default()
        };
        cache
            .store(&response("application/rdf+xml"), now)
            .expect("stores");
        let entry = cache.store(&response("text/turtle"), now).expect("stores");
        let files: Vec<String> = entry
            .content
            .parent()
            .expect("folder")
            .read_dir_utf8()
            .expect("lists")
            .flatten()
            .map(|e| e.file_name().to_owned())
            .collect();
        assert!(files.contains(&"content.ttl".to_owned()), "{files:?}");
        assert!(!files.contains(&"content.rdf".to_owned()), "{files:?}");
    }

    fn response<'a>(requested: &'a str, iri: &'a str, bytes: &'a [u8]) -> Response<'a> {
        Response {
            requested,
            iri,
            bytes,
            content_type: Some("text/turtle".to_owned()),
            ..Response::default()
        }
    }

    #[test]
    fn direct_store_removes_an_old_redirect_alias() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        cache
            .store(&response("http://e/A", "http://e/B", b"B"), now)
            .expect("stores");
        assert_eq!(
            cache.lookup("http://e/A").map(|e| e.iri),
            Some("http://e/B".to_owned())
        );
        let direct = cache
            .store(&response("http://e/A", "http://e/A", b"A"), now)
            .expect("stores");
        assert_eq!(cache.lookup("http://e/A"), Some(direct));
        // A new target replaces the alias.
        cache
            .store(&response("http://e/A", "http://e/C", b"C"), now)
            .expect("stores");
        assert_eq!(
            cache.lookup("http://e/A").map(|e| e.iri),
            Some("http://e/C".to_owned())
        );
    }

    #[test]
    fn touch_with_an_old_handle_keeps_the_new_entry() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let old = cache
            .store(&response("http://e/C", "http://e/C", b"old"), now)
            .expect("stores");
        let new = cache
            .store(&response("http://e/C", "http://e/C", b"new"), now)
            .expect("stores");
        let touched = cache.touch(&old, now).expect("touches");
        assert_eq!(touched, new);
        let found = cache.lookup("http://e/C").expect("found");
        assert_eq!(found, new);
        assert_eq!(fs::read(&found.content).expect("reads"), b"new");
    }

    #[test]
    fn lookup_never_pairs_bytes_with_foreign_metadata() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let entry = cache
            .store(&response("http://e/D", "http://e/D", b"one"), now)
            .expect("stores");
        // Another writer's bytes under the metadata of these.
        fs::write(&entry.content, b"two").expect("writes");
        assert_eq!(cache.lookup("http://e/D"), None);
        let again = cache
            .store(&response("http://e/D", "http://e/D", b"two"), now)
            .expect("stores");
        assert_eq!(cache.lookup("http://e/D"), Some(again));
    }

    #[test]
    fn touch_of_a_gone_entry_publishes_nothing() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let entry = cache
            .store(&response("http://e/G", "http://e/G", b"g"), now)
            .expect("stores");
        let folder = entry.content.parent().expect("folder").to_owned();
        fs::remove_dir_all(&folder).expect("removes");
        assert!(cache.touch(&entry, now).is_err());
        assert!(!folder.join(META).exists());
    }

    #[test]
    fn touch_keeps_the_validators_stored_meanwhile() {
        let (_dir, cache) = cache();
        let now = SystemTime::now();
        let old = cache
            .store(&response("http://e/V", "http://e/V", b"v"), now)
            .expect("stores");
        let newer = cache
            .store(
                &Response {
                    etag: Some("\"2\"".to_owned()),
                    ..response("http://e/V", "http://e/V", b"v")
                },
                now,
            )
            .expect("stores");
        let touched = cache.touch(&old, now).expect("touches");
        assert_eq!(touched.etag, newer.etag);
    }
}
