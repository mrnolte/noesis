//! Ontologies from the web, through the cache.

use std::io::Read as _;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::cache::{Bytes, Cache, CacheEntry, Confirmation, Response};
use crate::problem::{Attempt, Obtained, WebSource};
use crate::project::is_http;

/// Media types asked for, most preferred first (content negotiation).
const ACCEPT: &str = "text/turtle, application/rdf+xml;q=0.9, application/owl+xml;q=0.8, \
    text/owl-functional;q=0.7, text/owl-manchester;q=0.7, application/xml;q=0.5, */*;q=0.1";

/// Size limit of one download (GO base is about 160 MB).
const MAX_BYTES: u64 = 2 << 30;

/// How many redirects one fetch follows.
const MAX_REDIRECTS: usize = 10;

/// How web imports are fetched.
#[derive(Clone, Debug)]
pub struct WebOptions {
    /// No network access, only the cache.
    pub offline: bool,
    /// How long the server may take for each step until it answers: finding it, connecting and answering, over all
    /// redirects together; and how long it may pause while it sends the content, which itself may take longer.
    pub timeout: Duration,
    /// How long a cache entry is used without asking the server again.
    pub max_age: Duration,
}

/// The default validity of a cache entry.
pub const DEFAULT_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The default timeout of a request; the specification names none.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

impl Default for WebOptions {
    fn default() -> Self {
        WebOptions {
            offline: false,
            timeout: DEFAULT_TIMEOUT,
            max_age: DEFAULT_MAX_AGE,
        }
    }
}

/// Fetches ontologies through the cache.
#[derive(Clone)]
pub struct Web {
    cache: Cache,
    agent: Option<ureq::Agent>,
    timeout: Duration,
    max_age: Duration,
}

impl Web {
    /// Whether an ontology IRI serves RDF or HTML (OOPS! P37). Uses the ordinary cache,
    /// conditional requests and offline policy. An offline cache miss, a transport failure or a server that
    /// cannot answer now, or not within the timeout for all of it, is unknown rather than evidence that an
    /// ontology is unavailable.
    pub fn probe(&self, iri: &str) -> Option<bool> {
        let iri = iri.split('#').next().unwrap_or(iri);
        // Of a large ontology, or a slow server, no more is read than an answer is worth.
        let started = Instant::now();
        match self.get_unless(iri, &|| started.elapsed() > self.timeout) {
            Ok((entry, _)) => {
                let content_type = entry.content_type.as_deref().unwrap_or("");
                // An ontology in a format Noesis reads, other RDF, or a page about it.
                let other = ["text/html", "application/xhtml+xml", "application/ld+json"];
                if model::Format::from_media_type(content_type).is_some()
                    || other.contains(&model::format::media_type(content_type).as_str())
                {
                    return Some(true);
                }
                let bytes = &entry.bytes;
                let head =
                    String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
                Some(
                    head.contains("<html")
                        || head.contains("<!doctype html")
                        || head.contains("<rdf:rdf")
                        || head.contains("@prefix ")
                        || head.contains("ontology("),
                )
            }
            // It may answer later: too many requests, or trouble of its own.
            Err(Attempt::Http {
                status: 408 | 429 | 500..,
            }) => None,
            Err(Attempt::Http { .. } | Attempt::NotHttp) => Some(false),
            Err(_) => None,
        }
    }

    /// Fetches through `cache` as `options` say.
    pub fn new(cache: Cache, options: &WebOptions) -> Web {
        Web {
            cache,
            agent: (!options.offline).then(agent),
            timeout: options.timeout,
            max_age: options.max_age,
        }
    }

    /// The cache.
    pub fn cache(&self) -> &Cache {
        &self.cache
    }

    /// The content of `iri`: from the cache while valid, else asked from the server (conditionally, if cached).
    /// Offline or after a fetch failure, an existing entry is used even when stale; an offline miss fails.
    pub fn get(&self, iri: &str) -> Result<(CacheEntry, WebSource), Attempt> {
        self.get_unless(iri, &|| false)
    }

    /// [`get`](Web::get), which stops asking the server once `cancelled` holds, also while the content comes in.
    pub fn get_unless(
        &self,
        iri: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(CacheEntry, WebSource), Attempt> {
        if !is_http(iri) {
            return Err(Attempt::NotHttp);
        }
        let cached = self.cache.lookup(iri);
        let Some(agent) = &self.agent else {
            return cached
                .map(|entry| self.as_cached(entry))
                .ok_or(Attempt::Offline);
        };
        if let Some(entry) = cached
            && !self.stale(&entry)
        {
            return Ok(self.as_cached(entry));
        }
        self.fetch(agent, iri, cancelled).or_else(|attempt| {
            // The server cannot be asked: the cache serves, with what it holds now. Others may have changed it since
            // the request left.
            let entry = self.cache.lookup(iri).ok_or_else(|| attempt.clone())?;
            logging::warn!(
                "an import comes from the cache",
                iri = logging::iri(iri),
                why = attempt
            );
            Ok(self.as_cached(entry))
        })
    }

    /// Whether `entry` is older than its validity. A check time in the future comes from a wrong clock and says nothing.
    fn stale(&self, entry: &CacheEntry) -> bool {
        SystemTime::now()
            .duration_since(entry.checked)
            .map_or(true, |age| age > self.max_age)
    }

    /// `entry` as the cache holds it, without a confirmation by the server.
    fn as_cached(&self, entry: CacheEntry) -> (CacheEntry, WebSource) {
        let stale = self.stale(&entry);
        obtained(entry, Obtained::Cached { stale })
    }

    /// Asks the server for `iri` again however old the cache entry is („Refresh“), conditionally if cached;
    /// offline it fails with [`Attempt::Offline`]. It stops once `cancelled` holds, also while the content comes in.
    pub fn refresh(
        &self,
        iri: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(CacheEntry, WebSource), Attempt> {
        if !is_http(iri) {
            return Err(Attempt::NotHttp);
        }
        let agent = self.agent.as_ref().ok_or(Attempt::Offline)?;
        self.fetch(agent, iri, cancelled)
    }

    /// Asks the server for `iri`, redirect by redirect: each address is asked conditionally with the entry of its own
    /// resource, so that a 304 confirms that resource and no other. The cache is not locked meanwhile: what a 304
    /// confirms is settled with what the cache holds then.
    fn fetch(
        &self,
        agent: &ureq::Agent,
        iri: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(CacheEntry, WebSource), Attempt> {
        let now = SystemTime::now();
        let started = Instant::now();
        let mut address = normal(iri)?;
        let mut redirects = Vec::new();
        let mut conditional = true;
        while redirects.len() <= MAX_REDIRECTS {
            // Only its validators and hash are needed, and whether it is a web page; the content does not stay in
            // memory during the request.
            let cached = conditional
                .then(|| self.cache.entry(&address))
                .flatten()
                .map(|entry| {
                    let page = is_web_page(entry.content_type.as_deref(), &entry.bytes);
                    let bytes = Bytes::default();
                    (CacheEntry { bytes, ..entry }, page)
                });
            if cancelled() {
                return Err(network(CANCELLED));
            }
            let left = self
                .timeout
                .checked_sub(started.elapsed())
                .filter(|left| !left.is_zero())
                .ok_or_else(|| network("the server took too long to answer"))?;
            // No limit for the whole, which would count the content too: it takes as long as it takes while it comes.
            let mut request = agent
                .get(&address)
                .config()
                .timeout_resolve(Some(left))
                .timeout_connect(Some(left))
                .timeout_recv_response(Some(left))
                .timeout_per_read(Some(self.timeout))
                .timeout_per_write(Some(self.timeout))
                .build()
                .header("Accept", ACCEPT);
            if let Some((entry, _)) = &cached {
                if let Some(etag) = &entry.etag {
                    request = request.header("If-None-Match", etag);
                }
                if let Some(date) = &entry.last_modified {
                    request = request.header("If-Modified-Since", date);
                }
            }
            let mut response = request.call().map_err(network)?;
            let status = response.status().as_u16();
            let header = |name: &str| {
                response
                    .headers()
                    .get(name)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned)
            };
            let location = response
                .headers()
                .get("Location")
                .map(|v| ascii(v.as_bytes()));
            match (status, cached) {
                (200, _) => {}
                (304, Some((entry, page))) => {
                    self.keep_ontologies(iri, &redirects, &address, page)?;
                    let confirmation = self
                        .cache
                        .confirm(iri, &redirects, &entry, now)
                        .map_err(cache_error)?;
                    match confirmation {
                        Confirmation::Confirmed(entry) => {
                            return Ok(obtained(entry, Obtained::Revalidated));
                        }
                        Confirmation::Superseded(entry) => return Ok(self.as_cached(entry)),
                        // The content is lost: this address is asked once more, for all of it.
                        Confirmation::Gone => {
                            conditional = false;
                            continue;
                        }
                    }
                }
                (301 | 302 | 303 | 307 | 308, _) => {
                    let location = location.ok_or(Attempt::Http { status })?;
                    let next = oxiri::Iri::parse_unchecked(address.as_str())
                        .resolve_unchecked(&location)
                        .into_inner();
                    if !is_http(&next) {
                        return Err(network(format!("cannot follow a redirect to {next}")));
                    }
                    redirects.push(std::mem::replace(&mut address, normal(&next)?));
                    conditional = true;
                    continue;
                }
                _ => return Err(Attempt::Http { status }),
            }
            let etag = header("ETag");
            let last_modified = header("Last-Modified");
            let content_type = header("Content-Type");
            let bytes = content(&mut response, cancelled)?;
            let page = is_web_page(content_type.as_deref(), &bytes);
            self.keep_ontologies(iri, &redirects, &address, page)?;
            let entry = self
                .cache
                .store(
                    &Response {
                        requested: iri,
                        redirects: &redirects,
                        iri: &address,
                        bytes: bytes.into(),
                        etag,
                        last_modified,
                        content_type,
                    },
                    now,
                )
                .map_err(cache_error)?;
            // A later request was answered first: the cache keeps its answer.
            return Ok(if entry.checked == now {
                obtained(entry, Obtained::Fetched)
            } else {
                self.as_cached(entry)
            });
        }
        Err(network("too many redirects"))
    }

    /// Fails if the cache would lose an ontology to the answer of `address`, reached from `iri` through `redirects`:
    /// if the answer is a web `page` (of a network that wants a login, of a server under maintenance) and the cache
    /// serves an ontology for one of these addresses, all of which lead to the answer once it is recorded.
    /// What another request stores between this check and the record is not seen.
    fn keep_ontologies(
        &self,
        iri: &str,
        redirects: &[String],
        address: &str,
        page: bool,
    ) -> Result<(), Attempt> {
        let mut led = [iri, address]
            .into_iter()
            .chain(redirects.iter().map(String::as_str));
        let loses = page
            && led.any(|from| {
                self.cache
                    .lookup(from)
                    .is_some_and(|had| !is_web_page(had.content_type.as_deref(), &had.bytes))
            });
        if loses {
            return Err(network(format!(
                "{address} answered with a web page instead of an ontology"
            )));
        }
        Ok(())
    }
}

/// `entry` with its source, obtained as `how` says.
fn obtained(entry: CacheEntry, how: Obtained) -> (CacheEntry, WebSource) {
    let source = WebSource {
        iri: entry.iri.clone(),
        fetched: entry.fetched,
        checked: entry.checked,
        how,
    };
    (entry, source)
}

/// Whether an answer is a page to look at and no ontology, whatever its media type says about one.
fn is_web_page(content_type: Option<&str>, bytes: &[u8]) -> bool {
    let media = content_type.map(model::format::media_type);
    matches!(
        media.as_deref(),
        Some("text/html" | "application/xhtml+xml")
    ) && (begins_as_html(bytes) || model::detect(bytes, None).is_none())
}

/// Whether `bytes` begin with an element of HTML, whose first tags may be left out: `<html> <head>` on one line looks
/// like the start of a triple.
fn begins_as_html(bytes: &[u8]) -> bool {
    /// More than what stands before the first element.
    const HEAD: usize = 64 * 1024;
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(HEAD)]);
    let mut rest = text.trim_start_matches('\u{feff}').trim_start();
    loop {
        let end = match rest {
            _ if rest.starts_with("<!--") => "-->",
            _ if rest.starts_with("<?") => "?>",
            _ if rest.starts_with("<!") => ">",
            _ => break,
        };
        let Some((_, after)) = rest.split_once(end) else {
            return false;
        };
        rest = after.trim_start();
    }
    rest.strip_prefix('<')
        .and_then(|tag| tag.split(|c: char| c.is_whitespace() || c == '>').next())
        .is_some_and(|name| {
            ["html", "head", "body", "title", "meta"]
                .iter()
                .any(|tag| name.eq_ignore_ascii_case(tag))
        })
}

/// The message of a fetch that was cancelled; whoever cancelled it does not look at it.
const CANCELLED: &str = "cancelled";

/// The content `response` brings, read piece by piece, so that it ends soon once `cancelled` holds.
fn content(
    response: &mut ureq::http::Response<ureq::Body>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, Attempt> {
    let mut reader = response.body_mut().with_config().limit(MAX_BYTES).reader();
    let mut bytes = Vec::new();
    let mut piece = vec![0; 64 * 1024];
    loop {
        if cancelled() {
            return Err(network(CANCELLED));
        }
        match reader.read(&mut piece) {
            Ok(0) => return Ok(bytes),
            Ok(n) => bytes.extend_from_slice(&piece[..n]),
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err) => return Err(network(err)),
        }
    }
}

/// The bytes `iri` of an IRI as a URI: those of other than ASCII characters percent-encoded, the rest as it is.
fn ascii(iri: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(iri.len());
    for &b in iri {
        if b.is_ascii() {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// `iri` as the address requested, which names the resource in the cache: a URI without fragment, with a path. The
/// name of a server with other than ASCII letters is not supported.
fn normal(iri: &str) -> Result<String, Attempt> {
    let server = iri.split_once("://").map_or("", |(_, rest)| rest);
    let server = server.split(['/', '?', '#']).next().unwrap_or_default();
    if !server.is_ascii() {
        return Err(network(format!(
            "the name of the server {server} has other than ASCII letters, which is not supported"
        )));
    }
    ascii(iri.as_bytes())
        .parse::<ureq::http::Uri>()
        .map(|uri| uri.to_string())
        .map_err(network)
}

fn network(err: impl std::fmt::Display) -> Attempt {
    Attempt::Network {
        message: err.to_string(),
    }
}

fn cache_error(err: std::io::Error) -> Attempt {
    network(format!("the cache cannot be written: {err}"))
}

/// Follows no redirect itself: [`Web::fetch`] does.
fn agent() -> ureq::Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .user_agent(concat!("Noesis/", env!("CARGO_PKG_VERSION")))
        .tls_config(tls)
        .build()
        .new_agent()
}
