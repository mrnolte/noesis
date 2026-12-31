//! The problems of the small corpus as the UI receives them: every rule, place, message and quick fix, as JSON.
//! A change in how diagnostics are held must not change a byte of it.

mod common;

use api::{Core, OpenOptions};
use camino::Utf8PathBuf;
use serde_json::Value;

/// The projects checked, folders below the corpus: our own files, so that the snapshots hold no third-party text
/// beyond the BFO names acme-mfg imports.
const PROJECTS: &[&str] = &["acme-mfg", "edge-cases"];

/// The problems of `name` as JSON, with the corpus folder written `<corpus>` and `/` between path segments; ids
/// (hashes over the absolute path) and axiom keys (given per document in loading order, which varies) become their number in
/// order of first appearance, so equal ones stay equal.
fn problems(name: &str) -> String {
    let corpus = Utf8PathBuf::from_path_buf(testkit::corpus_dir())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let corpus = api::absolute_path(&corpus).unwrap_or_else(|e| panic!("{e}"));
    let path = corpus.join(name);
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    core.open_project(
        &path,
        &OpenOptions {
            offline: true,
            cache: Some(
                Utf8PathBuf::from_path_buf(cache.path().to_owned())
                    .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
            ),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{path}: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let checked = core.check().unwrap_or_else(|e| panic!("{e}"));
    assert!(!checked.partial, "{name}: source texts not mapped");
    common::assert_own_names(&checked.diagnostics);
    let mut json = serde_json::to_value(&checked.diagnostics).unwrap_or_else(|e| panic!("{e}"));
    let mut ids = Vec::new();
    collect_ids(&json, &mut ids);
    redact(&mut json, corpus.as_str(), &ids);
    renumber_keys(&mut json, &mut Vec::new());
    serde_json::to_string_pretty(&json).unwrap_or_else(|e| panic!("{e}"))
}

fn collect_ids(json: &Value, ids: &mut Vec<String>) {
    if let Some(list) = json.as_array() {
        for d in list {
            if let Some(id) = d.get("id").and_then(Value::as_str)
                && !ids.iter().any(|i| i == id)
            {
                ids.push(id.to_owned());
            }
        }
    }
}

fn redact(json: &mut Value, corpus: &str, ids: &[String]) {
    match json {
        Value::String(s) => {
            if let Some(n) = ids.iter().position(|i| i == s) {
                *s = format!("id#{n}");
            } else if let Some(rest) = s.strip_prefix(corpus) {
                *s = format!("<corpus>{}", rest.replace('\\', "/"));
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|v| redact(v, corpus, ids)),
        Value::Object(map) => map.values_mut().for_each(|v| redact(v, corpus, ids)),
        _ => {}
    }
}

fn renumber_keys(json: &mut Value, keys: &mut Vec<(Value, u64)>) {
    match json {
        Value::Array(list) => list.iter_mut().for_each(|v| renumber_keys(v, keys)),
        Value::Object(map) => {
            let doc = map.get("doc").cloned().unwrap_or(Value::Null);
            for (field, value) in map.iter_mut() {
                if field == "key"
                    && let Some(key) = value.as_u64()
                {
                    let pair = (doc.clone(), key);
                    let n = keys.iter().position(|k| *k == pair).unwrap_or_else(|| {
                        keys.push(pair);
                        keys.len() - 1
                    });
                    *value = Value::String(format!("key#{n}"));
                } else if field == "key" && value.is_string() {
                    // A fix's key hashes what it does, absolute paths included.
                    *value = Value::String("<fix key>".to_owned());
                } else if field == "name"
                    && value.as_str().is_some_and(|name| {
                        name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                {
                    // A fix's name hashes its title, which may name a path.
                    *value = Value::String("<fix name>".to_owned());
                } else {
                    renumber_keys(value, keys);
                }
            }
        }
        _ => {}
    }
}

#[test]
fn diagnostics_json_of_the_corpus_is_unchanged() {
    for name in PROJECTS {
        let entry = testkit::ontologies(testkit::Group::Small)
            .into_iter()
            .filter(|e| e.path.starts_with(name))
            .collect::<Vec<_>>();
        testkit::require_present(&entry);
        insta::assert_snapshot!(*name, problems(name));
    }
}
