//! What the core checks in settings values beyond their kind, because only it knows the rules, their groups and the
//! grammar of name sources. Every settings file is read with [`CHECKS`], and a value is checked by them before it is set.

use settings::{At, Checks, Choice, Form, NameCase, Value, Wrong};

use crate::new_entity::{FirstId, NumberRange};

/// The checks of every value, read or to be set.
pub(crate) const CHECKS: Checks = Checks(&[
    ("project.languages", languages),
    ("rendering.names", names),
    ("editor.annotation_order", properties),
    ("new_entities.namespace", namespaces),
    ("new_entities.namespaces", namespaces),
    ("new_entities.first_id", first_ids),
    ("new_entities.first_ids", first_ids),
    ("new_entities.id_range", id_range),
    ("new_entities.name_case", name_cases),
    ("new_entities.label_language", language),
    ("new_entities.creator_iri", creator),
    ("new_entities.targets", targets),
    ("diagnostics.rules", rules),
    ("diagnostics.groups", groups),
    ("cache.folder", absolute_folder),
]);

/// The folder that `cache.folder` set to `text` names: only an absolute one, as a relative one would depend on where
/// Noesis was started.
pub(crate) fn cache_folder(text: &str) -> Option<camino::Utf8PathBuf> {
    let folder = camino::Utf8Path::new(text.trim());
    folder.is_absolute().then(|| folder.to_owned())
}

/// A `cache.folder` that names no folder by [`cache_folder`]; an empty one leaves the user's.
fn absolute_folder(value: &Value) -> Vec<(At, Wrong)> {
    match value {
        Value::Text(folder) if !folder.trim().is_empty() && cache_folder(folder).is_none() => {
            vec![(At::Whole, Wrong::RelativeCacheFolder)]
        }
        _ => Vec::new(),
    }
}

/// Entries of `project.languages` that are no language tag.
fn languages(value: &Value) -> Vec<(At, Wrong)> {
    let Value::List(tags) = value else {
        return Vec::new();
    };
    tags.iter()
        .enumerate()
        .filter(|(_, tag)| !model::annotation::is_language_tag(tag.trim()))
        .map(|(at, tag)| {
            let key = settings::options::PROJECT_LANGUAGES.key().to_owned();
            let tag = tag.clone();
            (At::Index(at), Wrong::NoLanguage { key, tag })
        })
        .collect()
}

/// A `new_entities.label_language` that is no language tag.
fn language(value: &Value) -> Vec<(At, Wrong)> {
    match value {
        Value::Text(tag) if !tag.is_empty() && !model::annotation::is_language_tag(tag) => {
            let key = settings::options::NEW_ENTITIES_LABEL_LANGUAGE
                .key()
                .to_owned();
            let tag = tag.clone();
            vec![(At::Whole, Wrong::NoLanguage { key, tag })]
        }
        _ => Vec::new(),
    }
}

/// A `new_entities.creator_iri` that is no absolute IRI.
fn creator(value: &Value) -> Vec<(At, Wrong)> {
    match value {
        Value::Text(iri) if !iri.is_empty() && !model::wellformed::is_absolute_iri(iri) => {
            let key = settings::options::NEW_ENTITIES_CREATOR_IRI.key().to_owned();
            let iri = iri.clone();
            vec![(At::Whole, Wrong::NoIri { key, iri })]
        }
        _ => Vec::new(),
    }
}

/// Entries of `rendering.names` that name no source.
fn names(value: &Value) -> Vec<(At, Wrong)> {
    let Value::List(entries) = value else {
        return Vec::new();
    };
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| crate::view::NameSource::parse(entry).is_none())
        .map(|(at, entry)| (At::Index(at), Wrong::NoNameSource(entry.clone())))
        .collect()
}

/// Entries of `editor.annotation_order` that name no property.
fn properties(value: &Value) -> Vec<(At, Wrong)> {
    let Value::List(entries) = value else {
        return Vec::new();
    };
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| crate::view::ordered_property(entry).is_none())
        .map(|(at, entry)| {
            let key = settings::options::EDITOR_ANNOTATION_ORDER.key().to_owned();
            let property = entry.clone();
            (At::Index(at), Wrong::NoProperty { key, property })
        })
        .collect()
}

/// Namespaces of new entities, one for all or one for each ontology, that can be none.
fn namespaces(value: &Value) -> Vec<(At, Wrong)> {
    let found = |at: At, key: &str, text: &str| {
        let (key, namespace) = (key.to_owned(), text.to_owned());
        let wrong = Wrong::NoNamespace { key, namespace };
        (!crate::refactor::is_namespace_text(text)).then_some((at, wrong))
    };
    let (all, of) = (
        settings::options::NEW_ENTITIES_NAMESPACE.key(),
        settings::options::NEW_ENTITIES_NAMESPACES.key(),
    );
    match value {
        Value::Text(text) if !text.is_empty() => found(At::Whole, all, text).into_iter().collect(),
        Value::Map(map) => map
            .iter()
            .filter_map(|(name, text)| found(At::Key(name.clone()), of, text))
            .collect(),
        _ => Vec::new(),
    }
}

/// First IDs, one for all or one for each ontology, that are none.
fn first_ids(value: &Value) -> Vec<(At, Wrong)> {
    let found = |at: At, key: &str, id: &str| {
        let wrong = Wrong::NoFirstId {
            key: key.to_owned(),
            id: id.to_owned(),
        };
        FirstId::parse(id).is_none().then_some((at, wrong))
    };
    let (all, of) = (
        settings::options::NEW_ENTITIES_FIRST_ID.key(),
        settings::options::NEW_ENTITIES_FIRST_IDS.key(),
    );
    match value {
        Value::Text(id) if !id.is_empty() => found(At::Whole, all, id).into_iter().collect(),
        Value::Map(map) => map
            .iter()
            .filter_map(|(name, id)| found(At::Key(name.clone()), of, id))
            .collect(),
        _ => Vec::new(),
    }
}

/// A `new_entities.id_range` that is no range.
fn id_range(value: &Value) -> Vec<(At, Wrong)> {
    match value {
        Value::Text(range) if !range.is_empty() && NumberRange::parse(range).is_none() => {
            let key = settings::options::NEW_ENTITIES_ID_RANGE.key().to_owned();
            let range = range.clone();
            vec![(At::Whole, Wrong::NoRange { key, range })]
        }
        _ => Vec::new(),
    }
}

/// The entries of the table `value` for a kind of entity, the option `key`, that are for none.
fn no_kinds(key: &str, value: &Value) -> Vec<(At, Wrong)> {
    let Value::Map(map) = value else {
        return Vec::new();
    };
    map.iter()
        .filter(|(name, _)| crate::new_entity::kind_named(name).is_none())
        .map(|(name, _)| {
            let (key, name) = (key.to_owned(), name.clone());
            (At::Key(name.clone()), Wrong::NoKind { key, name })
        })
        .collect()
}

/// Entries of `new_entities.name_case` for no kind, or with no way to write a name.
fn name_cases(value: &Value) -> Vec<(At, Wrong)> {
    let key = settings::options::NEW_ENTITIES_NAME_CASE.key();
    let mut found = no_kinds(key, value);
    if let Value::Map(map) = value {
        found.extend(
            map.iter()
                .filter(|(name, case)| {
                    crate::new_entity::kind_named(name).is_some()
                        && NameCase::of_name(case).is_none()
                })
                .map(|(name, _)| {
                    let wrong = Wrong::Entry {
                        key: key.to_owned(),
                        name: name.clone(),
                        form: Form::Choice(NameCase::NAMES),
                    };
                    (At::Key(name.clone()), wrong)
                }),
        );
    }
    found
}

/// Entries of `new_entities.targets` for no kind.
fn targets(value: &Value) -> Vec<(At, Wrong)> {
    no_kinds(settings::options::NEW_ENTITIES_TARGETS.key(), value)
}

/// Rules of `diagnostics.rules` that Noesis does not have.
fn rules(value: &Value) -> Vec<(At, Wrong)> {
    let Value::Rules(rules) = value else {
        return Vec::new();
    };
    rules
        .keys()
        .filter(|rule| analysis::rule_info(rule).is_none())
        .map(|rule| (At::Key(rule.clone()), Wrong::NoRule(rule.clone())))
        .collect()
}

/// Groups of `diagnostics.groups` that Noesis does not have.
fn groups(value: &Value) -> Vec<(At, Wrong)> {
    let Value::Flags(groups) = value else {
        return Vec::new();
    };
    groups
        .keys()
        .filter(|group| !crate::diagnostic::settings::is_group(group))
        .map(|group| (At::Key(group.clone()), Wrong::NoGroup(group.clone())))
        .collect()
}
