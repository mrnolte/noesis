//! Ontologies from the web, through the cache.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::cache::{Cache, CacheEntry, Response};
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
    /// Timeout of one request, including redirects.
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
    /// conditional requests and offline policy. An offline cache miss or transport failure
    /// is unknown rather than evidence that an ontology is unavailable.
    pub fn probe(&self, iri: &str) -> Option<bool> {
        let iri = iri.split('#').next().unwrap_or(iri);
        match self.get(iri) {
            Ok((entry, _)) => {
                let content_type = entry.content_type.as_deref().unwrap_or("");
                // An ontology in a format Noesis reads, other RDF, or a page about it.
                let other = ["text/html", "application/xhtml+xml", "application/ld+json"];
                if model::Format::from_media_type(content_type).is_some()
                    || other.contains(&model::format::media_type(content_type).as_str())
                {
                    return Some(true);
                }
                let bytes = std::fs::read(entry.content).ok()?;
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
        if !is_http(iri) {
            return Err(Attempt::NotHttp);
        }
        let now = SystemTime::now();
        let cached = self.cache.lookup(iri);
        let stale = |entry: &CacheEntry| {
            now.duration_since(entry.checked)
                .is_ok_and(|age| age > self.max_age)
        };
        let from_cache = |entry: CacheEntry| {
            let stale = stale(&entry);
            obtained(entry, Obtained::Cached { stale })
        };
        let Some(agent) = &self.agent else {
            return cached.map(from_cache).ok_or(Attempt::Offline);
        };
        if let Some(entry) = &cached
            && !stale(entry)
        {
            return Ok(from_cache(entry.clone()));
        }
        match self.fetch(agent, iri, now) {
            Ok(found) => Ok(found),
            Err(attempt) => match cached {
                // The server cannot be asked: the cache serves.
                Some(entry) => {
                    tracing::info!(%iri, ?attempt, "web import from the cache");
                    Ok(from_cache(entry))
                }
                None => Err(attempt),
            },
        }
    }

    /// Asks the server for `iri` again however old the cache entry is („Refresh“), conditionally if cached;
    /// offline it fails with [`Attempt::Offline`].
    pub fn refresh(&self, iri: &str) -> Result<(CacheEntry, WebSource), Attempt> {
        if !is_http(iri) {
            return Err(Attempt::NotHttp);
        }
        let agent = self.agent.as_ref().ok_or(Attempt::Offline)?;
        self.fetch(agent, iri, SystemTime::now())
    }

    /// Asks the server for `iri`, redirect by redirect: each address is asked conditionally with the entry of its own
    /// resource, so that a 304 confirms that resource and no other.
    fn fetch(
        &self,
        agent: &ureq::Agent,
        iri: &str,
        now: SystemTime,
    ) -> Result<(CacheEntry, WebSource), Attempt> {
        let started = Instant::now();
        let mut address = normal(iri)?;
        for _ in 0..=MAX_REDIRECTS {
            let cached = self.cache.entry(&address);
            let left = self
                .timeout
                .checked_sub(started.elapsed())
                .filter(|left| !left.is_zero())
                .ok_or_else(|| network("the server took too long to answer"))?;
            let mut request = agent
                .get(&address)
                .config()
                .timeout_global(Some(left))
                .build()
                .header("Accept", ACCEPT);
            if let Some(entry) = &cached {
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
            match (status, cached) {
                (200, _) => {}
                (304, Some(entry)) => {
                    let entry = self.cache.confirm(iri, &entry, now).map_err(cache_error)?;
                    return Ok(obtained(entry, Obtained::Revalidated));
                }
                (301 | 302 | 303 | 307 | 308, _) => {
                    let location = header("Location").ok_or(Attempt::Http { status })?;
                    let next = oxiri::Iri::parse_unchecked(address.as_str())
                        .resolve_unchecked(&location)
                        .into_inner();
                    if !is_http(&next) {
                        return Err(network(format!("cannot follow a redirect to {next}")));
                    }
                    address = normal(&next)?;
                    continue;
                }
                _ => return Err(Attempt::Http { status }),
            }
            let etag = header("ETag");
            let last_modified = header("Last-Modified");
            let content_type = header("Content-Type");
            let bytes = response
                .body_mut()
                .with_config()
                .limit(MAX_BYTES)
                .read_to_vec()
                .map_err(network)?;
            let entry = self
                .cache
                .store(
                    &Response {
                        requested: iri,
                        iri: &address,
                        bytes: &bytes,
                        etag,
                        last_modified,
                        content_type,
                    },
                    now,
                )
                .map_err(cache_error)?;
            return Ok(obtained(entry, Obtained::Fetched));
        }
        Err(network("too many redirects"))
    }
}

/// `entry` with its source, obtained as `how` says.
fn obtained(entry: CacheEntry, how: Obtained) -> (CacheEntry, WebSource) {
    let source = WebSource {
        iri: entry.iri.clone(),
        fetched: entry.fetched,
        how,
    };
    (entry, source)
}

/// `iri` as the address requested, which names the resource in the cache: without fragment, with a path.
fn normal(iri: &str) -> Result<String, Attempt> {
    iri.parse::<ureq::http::Uri>()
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
