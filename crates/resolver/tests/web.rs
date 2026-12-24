//! Web imports through the cache, against a local HTTP server.

mod common;

#[test]
fn web_probe_accepts_html_and_rdf_and_skips_offline_misses() {
    use common::Folder;
    use testkit::http::{Reply, Server};
    let server = Server::start(|request| {
        let (status, content_type, body) = match request.path.as_str() {
            "/html" => (200, "text/html", "<html>Ontology</html>"),
            "/rdf" => (
                200,
                "text/turtle",
                "<http://e/o> a <http://www.w3.org/2002/07/owl#Ontology> .",
            ),
            "/text" => (200, "text/plain", "unrelated text"),
            _ => (404, "text/html", "missing"),
        };
        Reply {
            status,
            headers: vec![("Content-Type".into(), content_type.into())],
            body: body.as_bytes().to_vec(),
            delay: std::time::Duration::ZERO,
            pieces: None,
        }
    });
    let folder = Folder::new();
    let cache = resolver::Cache::new(folder.path.join("cache"));
    let web = resolver::Web::new(cache.clone(), &resolver::WebOptions::default());
    assert_eq!(web.probe(&server.url("/html")), Some(true));
    assert_eq!(web.probe(&server.url("/rdf")), Some(true));
    assert_eq!(web.probe(&server.url("/text")), Some(false));
    assert_eq!(web.probe(&server.url("/404")), Some(false));
    let offline = resolver::Web::new(
        cache,
        &resolver::WebOptions {
            offline: true,
            ..resolver::WebOptions::default()
        },
    );
    assert_eq!(offline.probe(&server.url("/html")), Some(true));
    assert_eq!(offline.probe(&server.url("/uncached")), None);
    assert_eq!(server.requests().len(), 4);
}

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use camino::Utf8Path;
use common::Folder;
use resolver::{Attempt, Cache, CacheEntry, Obtained, Web, WebOptions};
use testkit::http::{Reply, Server};

const TTL: &str =
    "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/o> a owl:Ontology .\n";

fn web(folder: &Folder, options: WebOptions) -> Web {
    Web::new(Cache::new(folder.path.join("cache")), &options)
}

fn quick() -> WebOptions {
    WebOptions {
        timeout: Duration::from_secs(5),
        ..WebOptions::default()
    }
}

#[test]
fn fetch_stores_entry() {
    let server = Server::start(|_| Reply::ok("text/turtle", TTL).header("ETag", "\"v1\""));
    let folder = Folder::new();
    let web = web(&folder, quick());
    let (entry, source) = web.get(&server.url("/o")).expect("fetches");
    assert_eq!(source.how, Obtained::Fetched);
    assert_eq!(entry.iri, server.url("/o"));
    assert_eq!(entry.etag.as_deref(), Some("\"v1\""));
    assert_eq!(
        std::fs::read_to_string(&entry.content).expect("cached"),
        TTL
    );
    assert!(server.requests()[0].headers["accept"].starts_with("text/turtle"));

    // Valid: no second request.
    let (again, source) = web.get(&server.url("/o")).expect("from the cache");
    assert_eq!(source.how, Obtained::Cached { stale: false });
    assert_eq!(again.content, entry.content);
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn cache_key_is_the_iri_after_redirects() {
    let server = Server::start(|request| match request.path.as_str() {
        "/old" => Reply::status(301).header("Location", "/new.ttl"),
        _ => Reply::ok("text/turtle", TTL),
    });
    let folder = Folder::new();
    let web = web(&folder, quick());
    let (entry, source) = web.get(&server.url("/old")).expect("fetches");
    assert_eq!(entry.iri, server.url("/new.ttl"));
    assert_eq!(source.iri, server.url("/new.ttl"));
    let cache = Cache::new(folder.path.join("cache"));
    assert_eq!(cache.lookup(&server.url("/old")), Some(entry.clone()));
    assert_eq!(cache.lookup(&server.url("/new.ttl")), Some(entry));
}

/// The ways to ask for a cached address again: offline, within its validity and with a refresh.
fn asked_again(folder: &Folder, iri: &str) -> [CacheEntry; 3] {
    let offline = web(
        folder,
        WebOptions {
            offline: true,
            ..quick()
        },
    );
    let online = web(folder, quick());
    [
        offline.get(iri),
        online.get(iri),
        online.refresh(iri, &|| false),
    ]
    .map(|found| found.unwrap_or_else(|e| panic!("{iri}: {e:?}")).0)
}

const C_TTL: &str = "<http://e/c> <http://e/p> 1 .";

#[test]
fn a_redirect_target_loses_its_own_obsolete_alias() {
    let calls = AtomicUsize::new(0);
    let server = Server::start(move |request| match request.path.as_str() {
        "/b" if calls.fetch_add(1, Ordering::SeqCst) == 0 => {
            Reply::status(302).header("Location", "/c")
        }
        "/c" => Reply::ok("text/turtle", C_TTL),
        "/a" => Reply::status(302).header("Location", "/b"),
        "/b" => Reply::ok("text/turtle", TTL),
        _ => Reply::status(404),
    });
    let folder = Folder::new();
    let online = web(&folder, quick());
    let [a, b, c] = ["/a", "/b", "/c"].map(|path| server.url(path));
    let (old, _) = online.get(&b).expect("first redirect");
    assert_eq!(old.iri, c);
    let (current, _) = online.get(&a).expect("new target");
    assert_eq!(current.iri, b);
    assert_ne!(current.hash, old.hash);
    for (iri, expected) in [(&a, &current), (&b, &current), (&c, &old)] {
        for found in asked_again(&folder, iri) {
            assert_eq!(
                (&found.iri, &found.hash),
                (&expected.iri, &expected.hash),
                "{iri} led elsewhere"
            );
        }
    }
}

#[test]
fn a_confirmed_redirect_target_loses_its_own_obsolete_alias() {
    // What `/b` does: answer itself, redirect to `/c`, answer itself again.
    let redirects = Arc::new(AtomicBool::new(false));
    let redirecting = Arc::clone(&redirects);
    let server = Server::start(move |request| match request.path.as_str() {
        "/b" if redirecting.load(Ordering::SeqCst) => Reply::status(302).header("Location", "/c"),
        "/b" if request.headers.contains_key("if-none-match") => Reply::status(304),
        "/b" => Reply::ok("text/turtle", TTL).header("ETag", "\"b\""),
        "/c" => Reply::ok("text/turtle", C_TTL),
        _ => Reply::status(302).header("Location", "/b"),
    });
    let folder = Folder::new();
    let online = web(&folder, quick());
    let [a, b, c] = ["/a", "/b", "/c"].map(|path| server.url(path));
    let (own, _) = online.get(&b).expect("own content");
    redirects.store(true, Ordering::SeqCst);
    let (other, _) = online.refresh(&b, &|| false).expect("redirect");
    assert_eq!(other.iri, c);
    redirects.store(false, Ordering::SeqCst);
    let (_, source) = online.get(&a).expect("confirmation");
    assert_eq!(source.how, Obtained::Revalidated);
    for (iri, expected) in [(&a, &own), (&b, &own), (&c, &other)] {
        for found in asked_again(&folder, iri) {
            assert_eq!(
                (&found.iri, &found.hash),
                (&expected.iri, &expected.hash),
                "{iri} led elsewhere"
            );
        }
    }
}

#[test]
fn an_address_redirecting_in_between_leads_to_the_new_end() {
    let moved = Arc::new(AtomicBool::new(false));
    let now_moved = Arc::clone(&moved);
    let server = Server::start(move |request| match request.path.as_str() {
        "/a" => Reply::status(302).header("Location", "/b"),
        "/b" if now_moved.load(Ordering::SeqCst) => Reply::status(302).header("Location", "/d"),
        "/b" => Reply::status(302).header("Location", "/c"),
        "/c" => Reply::ok("text/turtle", C_TTL),
        _ => Reply::ok("text/turtle", TTL),
    });
    let folder = Folder::new();
    let online = web(&folder, quick());
    let [a, b, c, d] = ["/a", "/b", "/c", "/d"].map(|path| server.url(path));
    online.get(&b).expect("first end");
    moved.store(true, Ordering::SeqCst);
    online.get(&a).expect("new end");
    for (iri, end) in [(&a, &d), (&b, &d), (&c, &c), (&d, &d)] {
        for found in asked_again(&folder, iri) {
            assert_eq!(&found.iri, end, "{iri} led elsewhere");
        }
    }
}

#[test]
fn conditional_request_with_etag() {
    let server = Server::start(|request| match request.headers.get("if-none-match") {
        Some(tag) if tag == "\"v1\"" => Reply::status(304),
        _ => Reply::ok("text/turtle", TTL).header("ETag", "\"v1\""),
    });
    let folder = Folder::new();
    let options = WebOptions {
        max_age: Duration::ZERO,
        ..quick()
    };
    let web = web(&folder, options);
    let (first, _) = web.get(&server.url("/o")).expect("fetches");
    std::thread::sleep(Duration::from_millis(1100));
    let (second, source) = web.get(&server.url("/o")).expect("revalidates");
    assert_eq!(source.how, Obtained::Revalidated);
    assert_eq!(second.fetched, first.fetched);
    assert!(second.checked > first.checked);
    assert_eq!(server.requests().len(), 2);
    assert_eq!(server.requests()[1].headers["if-none-match"], "\"v1\"");
}

/// A server whose content has the ETag `"v1"`. A request that names it gets `status` as the answer, after `change`
/// was done to the cache of `folder` for the address asked.
fn change_during_request(
    folder: &Folder,
    status: u16,
    change: impl Fn(&Cache, &str) + Send + Sync + 'static,
) -> Server {
    let cache = Cache::new(folder.path.join("cache"));
    Server::start(move |request| {
        if request.headers.get("if-none-match").map(String::as_str) != Some("\"v1\"") {
            return Reply::ok("text/turtle", TTL).header("ETag", "\"v1\"");
        }
        let iri = format!("http://{}{}", request.headers["host"], request.path);
        change(&cache, &iri);
        Reply::status(status)
    })
}

const NEW_TTL: &str = "<http://e/new> <http://e/p> 1 .";

/// When [`store_new`] says it asked the server.
fn new_time() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(10)
}

/// Another program stores new content of `iri`, with the media type `media`, for `requested`.
fn store_new(cache: &Cache, requested: &str, iri: &str, media: &str) {
    cache
        .store(
            &resolver::Response {
                requested,
                iri,
                bytes: NEW_TTL.into(),
                etag: Some("\"v2\"".to_owned()),
                content_type: Some(media.to_owned()),
                ..resolver::Response::default()
            },
            new_time(),
        )
        .unwrap_or_else(|e| panic!("second writer: {e}"));
}

/// Stores the content with the ETag `"v1"` for `iri`, too old to be used without asking the server.
fn store_expired(cache: &Cache, iri: &str) -> CacheEntry {
    cache
        .store(
            &resolver::Response {
                requested: iri,
                iri,
                bytes: TTL.into(),
                etag: Some("\"v1\"".to_owned()),
                content_type: Some("text/turtle".to_owned()),
                ..resolver::Response::default()
            },
            UNIX_EPOCH,
        )
        .unwrap_or_else(|e| panic!("expired entry: {e}"))
}

#[test]
fn a_late_confirmation_only_applies_to_the_requested_version() {
    let folder = Folder::new();
    let server = change_during_request(&folder, 304, |cache, iri| {
        store_new(cache, iri, iri, "text/turtle");
    });
    let iri = server.url("/o");
    let web = web(&folder, quick());
    let old = store_expired(web.cache(), &iri);
    let (entry, source) = web.refresh(&iri, &|| false).expect("refresh");
    assert_ne!(old.hash, entry.hash);
    assert_eq!(entry.etag.as_deref(), Some("\"v2\""));
    assert_eq!(entry.checked, new_time());
    assert_eq!(web.cache().lookup(&iri), Some(entry));
    assert_eq!(
        source.how,
        Obtained::Cached { stale: true },
        "confirmed a different representation"
    );
}

#[test]
fn a_late_answer_to_an_older_request_keeps_the_newer_content() {
    let folder = Folder::new();
    let newer = web(&folder, quick());
    let asked = AtomicUsize::new(0);
    let server = Server::start(move |request| {
        if asked.fetch_add(1, Ordering::SeqCst) > 0 {
            return Reply::ok("text/turtle", NEW_TTL);
        }
        // The next request leaves later and is answered before this one.
        let iri = format!("http://{}{}", request.headers["host"], request.path);
        let answered = newer.refresh(&iri, &|| false).map(|(_, source)| source.how);
        assert_eq!(answered, Ok(Obtained::Fetched));
        Reply::ok("text/turtle", TTL)
    });
    let iri = server.url("/o");
    let web = web(&folder, quick());
    let (entry, source) = web.get(&iri).expect("answers");
    assert_eq!(server.requests().len(), 2);
    let kept = std::fs::read_to_string(&entry.content).expect("content");
    assert_eq!(kept, NEW_TTL, "the older answer replaced the newer one");
    assert_eq!(source.how, Obtained::Cached { stale: false });
    assert_eq!(web.cache().lookup(&iri), Some(entry));
}

#[test]
fn an_entry_checked_in_the_future_is_asked_for_again() {
    // The clock was ahead when the entry was stored.
    let future = SystemTime::now() + Duration::from_secs(24 * 60 * 60);
    let server = Server::start(|_| Reply::ok("text/turtle", NEW_TTL));
    let folder = Folder::new();
    let iri = server.url("/o");
    let web = web(&folder, quick());
    web.cache()
        .store(
            &resolver::Response {
                requested: &iri,
                iri: &iri,
                bytes: TTL.into(),
                content_type: Some("text/turtle".to_owned()),
                ..resolver::Response::default()
            },
            future,
        )
        .expect("entry");
    let (entry, source) = web.get(&iri).expect("answers");
    assert_eq!(source.how, Obtained::Fetched);
    assert!(entry.checked < future);
    assert_eq!(web.cache().lookup(&iri), Some(entry));
}

/// Breaks the content file of an entry.
type Damage = fn(&Utf8Path);

fn delete(content: &Utf8Path) {
    std::fs::remove_file(content).unwrap_or_else(|e| panic!("{e}"));
}

fn overwrite(content: &Utf8Path) {
    std::fs::write(content, "half a fi").unwrap_or_else(|e| panic!("{e}"));
}

/// Does `damage` to the content of `iri` in `cache`.
fn damaging(damage: Damage) -> impl Fn(&Cache, &str) + Send + Sync + 'static {
    move |cache, iri| {
        let entry = cache.lookup(iri).unwrap_or_else(|| panic!("no entry"));
        damage(&entry.content);
    }
}

#[test]
fn a_confirmation_of_lost_content_fetches_it_again() {
    for damage in [delete as Damage, overwrite] {
        let folder = Folder::new();
        let server = change_during_request(&folder, 304, damaging(damage));
        let iri = server.url("/o");
        let web = web(&folder, quick());
        web.get(&iri).expect("fetch");
        let (entry, source) = web.refresh(&iri, &|| false).expect("refresh");
        assert_eq!(
            std::fs::read_to_string(&entry.content).unwrap_or_default(),
            TTL
        );
        assert_eq!(source.how, Obtained::Fetched);
        assert_eq!(web.cache().lookup(&iri), Some(entry));
        let conditional: Vec<bool> = server
            .requests()
            .iter()
            .map(|request| request.headers.contains_key("if-none-match"))
            .collect();
        assert_eq!(conditional, [false, true, false]);
    }
}

#[test]
fn a_failed_request_uses_the_current_cached_version() {
    for media in ["text/turtle", "application/rdf+xml"] {
        let folder = Folder::new();
        let server = change_during_request(&folder, 503, move |cache, iri| {
            store_new(cache, iri, iri, media);
        });
        let iri = server.url("/o");
        let web = web(&folder, quick());
        let old = store_expired(web.cache(), &iri);
        let (fallback, source) = web.get(&iri).expect("fallback");
        let current = web.cache().lookup(&iri).expect("new entry");
        assert_ne!(old.hash, current.hash);
        assert_ne!(
            fallback.hash, old.hash,
            "fallback returned old metadata for new bytes"
        );
        assert_eq!(fallback.etag.as_deref(), Some("\"v2\""));
        assert_eq!(fallback.checked, new_time());
        assert_eq!(fallback, current);
        assert_eq!(source.fetched, new_time());
        assert_eq!(
            std::fs::read_to_string(&fallback.content).unwrap_or_default(),
            NEW_TTL
        );
    }
}

#[test]
fn a_failed_request_follows_a_redirect_recorded_meanwhile() {
    let folder = Folder::new();
    let server = change_during_request(&folder, 503, |cache, iri| {
        store_new(cache, iri, "http://e/elsewhere", "text/turtle");
    });
    let iri = server.url("/o");
    let web = web(&folder, quick());
    store_expired(web.cache(), &iri);
    let (fallback, source) = web.get(&iri).expect("fallback");
    assert_eq!(fallback.iri, "http://e/elsewhere");
    assert_eq!(source.iri, "http://e/elsewhere");
    assert_eq!(fallback.checked, new_time());
}

#[test]
fn a_failed_request_fails_once_the_cached_content_is_lost() {
    for damage in [delete as Damage, overwrite] {
        let folder = Folder::new();
        let server = change_during_request(&folder, 503, damaging(damage));
        let iri = server.url("/o");
        let web = web(&folder, quick());
        store_expired(web.cache(), &iri);
        assert_eq!(
            web.get(&iri).map(|(entry, _)| entry.hash),
            Err(Attempt::Http { status: 503 })
        );
    }
}

#[test]
fn unreachable_server_uses_the_cache_without_error() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let server = Server::start(move |_| {
        if counter.fetch_add(1, Ordering::SeqCst) == 0 {
            Reply::ok("text/turtle", TTL)
        } else {
            Reply::status(503)
        }
    });
    let folder = Folder::new();
    let options = WebOptions {
        max_age: Duration::ZERO,
        ..quick()
    };
    let web = web(&folder, options);
    let (fetched, _) = web.get(&server.url("/o")).expect("fetches");
    std::thread::sleep(Duration::from_millis(1100));
    let (entry, source) = web.get(&server.url("/o")).expect("from the cache");
    assert_eq!(entry, fetched);
    assert_eq!(source.how, Obtained::Cached { stale: true });
}

#[test]
fn offline_makes_no_request() {
    let server = Server::start(|_| Reply::ok("text/turtle", TTL));
    let folder = Folder::new();
    let offline = WebOptions {
        offline: true,
        ..quick()
    };
    assert_eq!(
        web(&folder, offline.clone())
            .get(&server.url("/o"))
            .map(|_| ()),
        Err(Attempt::Offline)
    );
    assert!(server.requests().is_empty());

    web(&folder, quick())
        .get(&server.url("/o"))
        .expect("fetches");
    let (_, source) = web(&folder, offline)
        .get(&server.url("/o"))
        .expect("from the cache");
    assert!(matches!(source.how, Obtained::Cached { .. }));
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn http_error_is_reported() {
    let server = Server::start(|_| Reply::status(404));
    let folder = Folder::new();
    assert_eq!(
        web(&folder, quick()).get(&server.url("/qa")).map(|_| ()),
        Err(Attempt::Http { status: 404 })
    );
}

#[test]
fn timeout_is_a_network_error() {
    let server = Server::start(|_| {
        let mut reply = Reply::ok("text/turtle", TTL);
        reply.delay = Duration::from_secs(3);
        reply
    });
    let folder = Folder::new();
    let options = WebOptions {
        timeout: Duration::from_millis(300),
        ..WebOptions::default()
    };
    let result = web(&folder, options).get(&server.url("/slow"));
    assert!(matches!(result, Err(Attempt::Network { .. })), "{result:?}");
}

#[test]
fn only_http_iris_are_fetched() {
    let folder = Folder::new();
    assert_eq!(
        web(&folder, quick()).get("urn:x:y").map(|_| ()),
        Err(Attempt::NotHttp)
    );
}

/// Against the real web; needs network.
#[test]
#[ignore = "needs network access"]
fn fetch_owl_time_from_the_web() {
    let folder = Folder::new();
    let (entry, source) = web(&folder, WebOptions::default())
        .get("http://www.w3.org/2006/time")
        .expect("fetches OWL-Time");
    assert_eq!(source.how, Obtained::Fetched);
    let bytes = std::fs::read(&entry.content).expect("cached");
    assert!(model::detect(&bytes, entry.content.extension()).is_some());
}

#[test]
fn redirected_import_is_in_the_closure() {
    let b = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/b> a owl:Ontology .\n<http://e/b#p> a owl:ObjectProperty .\n";
    let server = Server::start(move |request| match request.path.as_str() {
        "/old" => Reply::status(301).header("Location", "/older"),
        "/older" => Reply::status(302).header("Location", "/new.ttl"),
        _ => Reply::ok("text/turtle", b),
    });
    let project = Folder::new();
    let cache = Folder::new();
    project.write(
        "a.ttl",
        &format!(
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
             <http://e/a> a owl:Ontology ; owl:imports <{}> .\n\
             <http://e/a#C> a owl:Class ; rdfs:subClassOf [ a owl:Restriction ; owl:onProperty <http://e/b#p> ; owl:someValuesFrom <http://e/a#C> ] .\n",
            server.url("/old")
        ),
    );
    let tasks = tasks::TaskManager::new().unwrap_or_else(|e| panic!("{e}"));
    let group = tasks.group("Open", tasks::TaskKind::Load, true);
    let options = resolver::ProjectOptions {
        cache: Some(cache.path.clone()),
        ..resolver::ProjectOptions::default()
    };
    let opened = resolver::open(&project.path, &options, &group).unwrap_or_else(|e| panic!("{e}"));
    let a = opened
        .documents
        .iter()
        .find(|d| d.path.file_name() == Some("a.ttl"))
        .unwrap_or_else(|| panic!("a not loaded"));
    assert_eq!(a.parsed.components.len(), 4);
}

#[test]
fn probe_accepts_media_types_in_any_case() {
    let folder = Folder::new();
    let cache = Cache::new(folder.path.join("cache"));
    // Full IRIs only: no marker the content sniffing would find.
    let body = "<http://e/o> a <http://www.w3.org/2002/07/owl#Ontology> .";
    let now = std::time::SystemTime::now();
    for (n, media) in [
        "text/turtle",
        "Text/Turtle",
        "TEXT/TURTLE; charset=UTF-8",
        "application/x-turtle",
        "application/n-triples",
        "Application/RDF+XML",
    ]
    .into_iter()
    .enumerate()
    {
        let url = format!("http://e/{n}");
        cache
            .store(
                &resolver::Response {
                    requested: &url,
                    iri: &url,
                    bytes: body.into(),
                    content_type: Some(media.to_owned()),
                    ..resolver::Response::default()
                },
                now,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        let web = Web::new(
            cache.clone(),
            &WebOptions {
                offline: true,
                ..WebOptions::default()
            },
        );
        assert_eq!(web.probe(&url), Some(true), "{media}");
    }
}

#[test]
fn validators_belong_to_the_final_resource() {
    let calls = AtomicUsize::new(0);
    let server = Server::start(move |request| match request.path.as_str() {
        "/old" => Reply::ok("text/turtle", TTL).header("ETag", "\"1\""),
        "/a" if calls.fetch_add(1, Ordering::SeqCst) == 0 => {
            Reply::status(302).header("Location", "/old")
        }
        "/a" if request
            .headers
            .get("if-none-match")
            .is_some_and(|tag| tag == "\"1\"") =>
        {
            Reply::status(304)
        }
        "/a" => Reply::ok("text/turtle", &TTL.replace("/o>", "/new>")).header("ETag", "\"1\""),
        _ => Reply::status(404),
    });
    let folder = Folder::new();
    let web = web(&folder, quick());
    let iri = server.url("/a");
    assert_eq!(web.get(&iri).expect("first").0.iri, server.url("/old"));
    let (entry, _) = web.refresh(&iri, &|| false).expect("refresh");
    assert_eq!(
        entry.iri, iri,
        "revalidated the old target after the redirect ended"
    );
    assert_eq!(
        std::fs::read_to_string(entry.content).expect("body"),
        TTL.replace("/o>", "/new>")
    );
}

#[test]
fn redirects_are_followed_wherever_they_lead_on_the_web() {
    let other = Server::start(|_| Reply::ok("text/turtle", TTL));
    let absolute = other.url("/absolute");
    let scheme_relative = other.url("/relative").replacen("http:", "", 1);
    let server = Server::start(move |request| {
        let to = match request.path.as_str() {
            "/folder/sibling" => "found?a=1",
            "/folder/fragment" => "/found#part",
            "/folder/absolute" => &absolute,
            "/folder/scheme-relative" => &scheme_relative,
            _ => return Reply::ok("text/turtle", TTL),
        };
        Reply::status(307).header("Location", to)
    });
    let folder = Folder::new();
    let web = web(&folder, quick());
    for (from, to) in [
        ("/folder/sibling", server.url("/folder/found?a=1")),
        ("/folder/fragment", server.url("/found")),
        ("/folder/absolute", other.url("/absolute")),
        ("/folder/scheme-relative", other.url("/relative")),
    ] {
        let (entry, _) = web.get(&server.url(from)).expect(from);
        assert_eq!(entry.iri, to);
    }
}

#[test]
fn redirects_and_answers_that_lead_nowhere_end_with_an_error() {
    let server = Server::start(|request| match request.path.as_str() {
        "/loop" => Reply::status(302).header("Location", "/loop"),
        "/mail" => Reply::status(302).header("Location", "mailto:a@example.org"),
        "/nowhere" => Reply::status(302),
        _ => Reply::status(304),
    });
    let folder = Folder::new();
    let web = web(&folder, quick());
    let failed = |path: &str| web.get(&server.url(path)).map(|_| ()).expect_err(path);
    assert_eq!(
        failed("/loop"),
        Attempt::Network {
            message: "too many redirects".to_owned()
        }
    );
    assert_eq!(server.requests().len(), 11, "ten redirects are followed");
    assert!(matches!(failed("/mail"), Attempt::Network { message } if message.contains("mailto:")));
    assert_eq!(failed("/nowhere"), Attempt::Http { status: 302 });
    assert_eq!(failed("/unasked"), Attempt::Http { status: 304 });
}

#[test]
fn the_timeout_covers_all_redirects_together() {
    let server = Server::start(|request| {
        let step: u32 = request.path.trim_start_matches('/').parse().unwrap_or(0);
        Reply {
            delay: Duration::from_millis(250),
            ..Reply::status(302).header("Location", &format!("/{}", step + 1))
        }
    });
    let folder = Folder::new();
    let options = WebOptions {
        timeout: Duration::from_millis(700),
        ..WebOptions::default()
    };
    let result = web(&folder, options).get(&server.url("/0"));
    assert!(matches!(result, Err(Attempt::Network { .. })), "{result:?}");
    assert!(
        server.requests().len() <= 4,
        "{:?}",
        server.requests().len()
    );
}

#[test]
fn a_web_page_does_not_replace_a_cached_ontology() {
    // 0: the ontology, 1: a page in its place, 2: a redirect to a page to log in, 3 to 5: pages without a doctype
    // whose first line looks like triples.
    let phase = Arc::new(AtomicUsize::new(0));
    let now = phase.clone();
    let page = || Reply::ok("text/html; charset=utf-8", "<html>Please log in</html>");
    let server =
        Server::start(
            move |request| match (request.path.as_str(), now.load(Ordering::SeqCst)) {
                ("/login", _) | (_, 1) => page(),
                (_, 2) => Reply::status(302).header("Location", "/login"),
                (_, 3) => Reply::ok(
                    "text/html",
                    "<html> <head><title>Login</title></head></html>",
                ),
                (_, 4) => Reply::ok(
                    "Application/XHTML+XML; charset=utf-8",
                    "\u{feff}<HTML lang=\"en\"> <body></body></HTML>",
                ),
                (_, 5) => Reply::ok("text/html", "<title>Login</title> <form></form>"),
                _ => Reply::ok("text/turtle", TTL),
            },
        );
    let folder = Folder::new();
    let iri = server.url("/o.ttl");
    let expired = || {
        web(
            &folder,
            WebOptions {
                max_age: Duration::ZERO,
                ..quick()
            },
        )
    };
    expired().get(&iri).expect("fetches");
    for answer in [1, 2, 3, 4, 5] {
        phase.store(answer, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(5));
        let (entry, source) = expired().get(&iri).expect("from the cache");
        assert_eq!(source.how, Obtained::Cached { stale: true }, "{answer}");
        assert_eq!(&entry.bytes[..], TTL.as_bytes(), "{answer}");
        // Asked for explicitly, the failure shows.
        assert!(
            matches!(
                expired().refresh(&iri, &|| false),
                Err(Attempt::Network { .. })
            ),
            "{answer}"
        );
        let offline = web(
            &folder,
            WebOptions {
                offline: true,
                ..quick()
            },
        );
        let (entry, _) = offline.get(&iri).expect("offline");
        assert_eq!(&entry.bytes[..], TTL.as_bytes(), "{answer}");
    }
    // The ontology is back.
    phase.store(0, Ordering::SeqCst);
    let (_, source) = expired().refresh(&iri, &|| false).expect("fetches again");
    assert_eq!(source.how, Obtained::Fetched);
}

/// The bytes offline access finds for `iri`.
fn offline(folder: &Folder, iri: &str) -> String {
    let options = WebOptions {
        offline: true,
        ..quick()
    };
    let (entry, _) = web(folder, options)
        .get(iri)
        .unwrap_or_else(|e| panic!("{iri} offline: {e:?}"));
    String::from_utf8_lossy(&entry.bytes).into_owned()
}

#[test]
fn an_ontology_served_as_a_web_page_replaces_the_cached_one() {
    let triples = "<http://e/o> <http://e/p> <http://e/new> .\n";
    let changed = Arc::new(AtomicBool::new(false));
    let now = changed.clone();
    let server = Server::start(move |_| {
        if now.load(Ordering::SeqCst) {
            Reply::ok("text/html", triples)
        } else {
            Reply::ok("text/turtle", TTL)
        }
    });
    let folder = Folder::new();
    let iri = server.url("/o");
    let web = web(&folder, quick());
    web.get(&iri).expect("fetches");
    changed.store(true, Ordering::SeqCst);
    let (_, source) = web.refresh(&iri, &|| false).expect("fetches again");
    assert_eq!(source.how, Obtained::Fetched);
    assert_eq!(offline(&folder, &iri), triples);
}

#[test]
fn a_web_page_behind_a_redirect_keeps_the_ontology_there() {
    let down = Arc::new(AtomicBool::new(false));
    let now = down.clone();
    let server =
        Server::start(
            move |request| match (request.path.as_str(), now.load(Ordering::SeqCst)) {
                ("/alt", _) => Reply::status(301).header("Location", "/o.ttl"),
                (_, true) => Reply::ok("text/html", "<html>Under maintenance</html>"),
                _ => Reply::ok("text/turtle", TTL),
            },
        );
    let folder = Folder::new();
    let iri = server.url("/o.ttl");
    let web = web(&folder, quick());
    web.get(&iri).expect("fetches");
    down.store(true, Ordering::SeqCst);
    let alt = web.get(&server.url("/alt"));
    assert!(matches!(alt, Err(Attempt::Network { .. })), "{alt:?}");
    assert_eq!(offline(&folder, &iri), TTL);
    // Another spelling of the same address.
    let spelled = web.refresh(&format!("{iri}#"), &|| false);
    assert!(
        matches!(spelled, Err(Attempt::Network { .. })),
        "{spelled:?}"
    );
    assert_eq!(offline(&folder, &iri), TTL);
}

#[test]
fn an_address_that_now_redirects_to_a_web_page_keeps_its_ontology() {
    let down = Arc::new(AtomicBool::new(false));
    let now = down.clone();
    let server =
        Server::start(
            move |request| match (request.path.as_str(), now.load(Ordering::SeqCst)) {
                ("/alt", _) => Reply::status(301).header("Location", "/o.ttl"),
                ("/o.ttl", false) => Reply::ok("text/turtle", TTL),
                ("/o.ttl", true) => Reply::status(302).header("Location", "/login"),
                _ => Reply::ok("text/html", "<html>Please log in</html>"),
            },
        );
    let folder = Folder::new();
    let iri = server.url("/o.ttl");
    let web = web(&folder, quick());
    web.get(&iri).expect("fetches");
    down.store(true, Ordering::SeqCst);
    let alt = web.get(&server.url("/alt"));
    assert!(matches!(alt, Err(Attempt::Network { .. })), "{alt:?}");
    assert_eq!(offline(&folder, &iri), TTL);
}

#[test]
fn a_confirmed_web_page_does_not_replace_a_cached_ontology() {
    let down = Arc::new(AtomicBool::new(false));
    let now = down.clone();
    let server =
        Server::start(
            move |request| match (request.path.as_str(), now.load(Ordering::SeqCst)) {
                ("/maintenance", _) if request.headers.contains_key("if-none-match") => {
                    Reply::status(304)
                }
                ("/maintenance", _) => {
                    Reply::ok("text/html", "<html>Under maintenance</html>").header("ETag", "\"m\"")
                }
                (_, true) => Reply::status(302).header("Location", "/maintenance"),
                _ => Reply::ok("text/turtle", TTL),
            },
        );
    let folder = Folder::new();
    let (a, b) = (server.url("/a"), server.url("/b"));
    let expired = web(
        &folder,
        WebOptions {
            max_age: Duration::ZERO,
            ..quick()
        },
    );
    expired.get(&a).expect("fetches");
    down.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(5));
    // Nothing is lost for an address that had no ontology: the page is kept and confirmed.
    expired.get(&b).expect("fetches the page");
    let (_, source) = expired.refresh(&b, &|| false).expect("confirms the page");
    assert_eq!(source.how, Obtained::Revalidated);
    let (entry, source) = expired.get(&a).expect("from the cache");
    assert_eq!(source.how, Obtained::Cached { stale: true });
    assert_eq!(&entry.bytes[..], TTL.as_bytes());
    assert!(matches!(
        expired.refresh(&a, &|| false),
        Err(Attempt::Network { .. })
    ));
    assert_eq!(offline(&folder, &a), TTL);
}

#[test]
fn a_slow_body_that_goes_on_is_read_to_its_end() {
    let server = Server::start(|_| Reply {
        pieces: Some((TTL.len().div_ceil(8), Duration::from_millis(300))),
        ..Reply::ok("text/turtle", TTL)
    });
    let folder = Folder::new();
    let options = WebOptions {
        timeout: Duration::from_millis(1200),
        ..WebOptions::default()
    };
    // The pauses take longer than the timeout; no single one does.
    let (entry, _) = web(&folder, options)
        .get(&server.url("/slow"))
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(&entry.bytes[..], TTL.as_bytes());
}

#[test]
fn a_probe_ends_with_the_timeout_while_the_body_still_comes_in() {
    // The body takes a minute; no single pause is near the timeout.
    let body = format!("{TTL}{}", "# \n".repeat(1200));
    let piece = body.len() / 1200;
    let server = Server::start(move |_| Reply {
        pieces: Some((piece, Duration::from_millis(50))),
        ..Reply::ok("text/turtle", &body)
    });
    let folder = Folder::new();
    let options = WebOptions {
        timeout: Duration::from_millis(1000),
        ..WebOptions::default()
    };
    let web = web(&folder, options);
    assert_eq!(web.probe(&server.url("/slow")), None);
    assert!(web.cache().lookup(&server.url("/slow")).is_none());
}

#[test]
fn a_body_that_stops_is_a_network_error() {
    let server = Server::start(|_| Reply {
        pieces: Some((TTL.len() / 2, Duration::from_secs(4))),
        ..Reply::ok("text/turtle", TTL)
    });
    let folder = Folder::new();
    let options = WebOptions {
        timeout: Duration::from_millis(400),
        ..WebOptions::default()
    };
    let web = web(&folder, options);
    let result = web.get(&server.url("/stops"));
    assert!(matches!(result, Err(Attempt::Network { .. })), "{result:?}");
    assert!(web.cache().lookup(&server.url("/stops")).is_none());
}

#[test]
fn a_server_that_cannot_answer_now_says_nothing_about_the_ontology() {
    let server = Server::start(|request| {
        Reply::status(request.path.trim_start_matches('/').parse().unwrap_or(500))
    });
    let folder = Folder::new();
    let web = web(&folder, quick());
    let probe = |status: u16| web.probe(&server.url(&format!("/{status}")));
    for status in [408, 429, 500, 503] {
        assert_eq!(probe(status), None, "{status}");
    }
    for status in [403, 404, 410] {
        assert_eq!(probe(status), Some(false), "{status}");
    }
}

#[test]
fn addresses_with_other_letters_go_to_the_server_as_a_uri() {
    let server = Server::start(|request| match request.path.as_str() {
        "/moved" => Reply::status(302).header("Location", "/é?a=%20ü"),
        "/%C3%A9?a=%20%C3%BC" => Reply::ok("text/turtle", TTL),
        _ => Reply::status(400),
    });
    let folder = Folder::new();
    let web = web(&folder, quick());
    let encoded = server.url("/%C3%A9?a=%20%C3%BC");
    // One resource, whichever way it is written, and the one the redirect leads to.
    for iri in [
        server.url("/é?a=%20ü"),
        encoded.clone(),
        server.url("/moved"),
    ] {
        let (entry, _) = web.get(&iri).unwrap_or_else(|e| panic!("{iri}: {e:?}"));
        assert_eq!(entry.iri, encoded, "{iri}");
        assert!(web.cache().lookup(&iri).is_some(), "{iri}");
    }
    // The name of the server would need another encoding.
    match web.get("http://é.example/o") {
        Err(Attempt::Network { message }) => assert!(message.contains("é.example"), "{message}"),
        other => panic!("{other:?}"),
    }
}
