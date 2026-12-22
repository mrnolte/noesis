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
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::Folder;
use resolver::{Attempt, Cache, Obtained, Web, WebOptions};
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

#[test]
#[should_panic(expected = "offline lookup followed the obsolete redirect")]
fn a_redirect_target_loses_its_own_obsolete_alias() {
    let calls = AtomicUsize::new(0);
    let server = Server::start(move |request| match request.path.as_str() {
        "/b" if calls.fetch_add(1, Ordering::SeqCst) == 0 => {
            Reply::status(302).header("Location", "/c")
        }
        "/c" => Reply::ok("text/turtle", "<http://e/c> <http://e/p> 1 ."),
        "/a" => Reply::status(302).header("Location", "/b"),
        "/b" => Reply::ok("text/turtle", TTL),
        _ => Reply::status(404),
    });
    let folder = Folder::new();
    let online = web(&folder, quick());
    let b = server.url("/b");
    let (old, _) = online.get(&b).expect("first redirect");
    assert_eq!(old.iri, server.url("/c"));
    let (current, _) = online.get(&server.url("/a")).expect("new target");
    assert_eq!(current.iri, b);
    assert_ne!(current.hash, old.hash);
    let offline = web(
        &folder,
        WebOptions {
            offline: true,
            ..quick()
        },
    );
    let (found, _) = offline.get(&b).expect("cached target");
    assert_ne!(found, old, "offline lookup followed the obsolete redirect");
    assert_eq!(found, current);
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

/// Replace the cache entry after the conditional request left but before its answer arrives.
fn change_during_request(folder: &Folder, status: u16) -> Server {
    let cache = Cache::new(folder.path.join("cache"));
    Server::start(move |request| {
        if request.headers.get("if-none-match").map(String::as_str) != Some("\"v1\"") {
            return Reply::ok("text/turtle", TTL).header("ETag", "\"v1\"");
        }
        let iri = format!("http://{}{}", request.headers["host"], request.path);
        cache
            .store(
                &resolver::Response {
                    requested: &iri,
                    iri: &iri,
                    bytes: b"<http://e/new> <http://e/p> 1 .",
                    etag: Some("\"v2\"".to_owned()),
                    content_type: Some("text/turtle".to_owned()),
                    ..resolver::Response::default()
                },
                std::time::UNIX_EPOCH + Duration::from_secs(10),
            )
            .unwrap_or_else(|e| panic!("second writer: {e}"));
        Reply::status(status)
    })
}

#[test]
#[should_panic(expected = "confirmed a different representation")]
fn a_late_confirmation_only_applies_to_the_requested_version() {
    let folder = Folder::new();
    let server = change_during_request(&folder, 304);
    let iri = server.url("/o");
    let web = web(&folder, quick());
    let (old, _) = web.get(&iri).expect("fetch");
    let (entry, source) = web.refresh(&iri).expect("refresh");
    assert_ne!(old.hash, entry.hash);
    assert_eq!(entry.etag.as_deref(), Some("\"v2\""));
    assert_eq!(
        entry.checked,
        std::time::UNIX_EPOCH + Duration::from_secs(10)
    );
    assert_eq!(web.cache().lookup(&iri), Some(entry));
    assert_ne!(
        source.how,
        Obtained::Revalidated,
        "confirmed a different representation"
    );
}

#[test]
#[should_panic(expected = "fallback returned old metadata for new bytes")]
fn a_failed_request_uses_the_current_cached_version() {
    let folder = Folder::new();
    let server = change_during_request(&folder, 503);
    let iri = server.url("/o");
    let web = web(&folder, quick());
    let old = web
        .cache()
        .store(
            &resolver::Response {
                requested: &iri,
                iri: &iri,
                bytes: TTL.as_bytes(),
                etag: Some("\"v1\"".to_owned()),
                content_type: Some("text/turtle".to_owned()),
                ..resolver::Response::default()
            },
            std::time::UNIX_EPOCH,
        )
        .expect("expired entry");
    let (fallback, _) = web.get(&iri).expect("fallback");
    let current = web.cache().lookup(&iri).expect("new entry");
    assert_ne!(old.hash, current.hash);
    assert_eq!(fallback.content, current.content);
    assert_ne!(
        fallback.hash, old.hash,
        "fallback returned old metadata for new bytes"
    );
    assert_eq!(fallback, current);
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
    web.get(&server.url("/o")).expect("fetches");
    std::thread::sleep(Duration::from_millis(1100));
    let (_, source) = web.get(&server.url("/o")).expect("from the cache");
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
    let body = b"<http://e/o> a <http://www.w3.org/2002/07/owl#Ontology> .";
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
                    bytes: body,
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
    let (entry, _) = web.refresh(&iri).expect("refresh");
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
