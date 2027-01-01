//! Exercises the command catalog through the public API, including entity creation, moves, deletion and reparenting.

mod common;

use common::{Folder, folder};
use std::collections::BTreeSet;
use std::fs;

use api::dto::{AxiomIdDto, CommandDto, DocIdDto, RevisionDto, TransactionDto};
use api::edit::{FieldEditDto, FieldTarget, FieldValueDto, TextItemDto};
use api::refactor::{
    CheckCode, LabelCase, MovePreview, NewEntityDto, NewEntityPreview, ReparentDto, Separator,
    default_case, fragment, label,
};
use api::source::{InputDto, TextEditDto};
use api::view::{EntityKindDto, ValueTypeDto};
use api::{
    ApiError, Core, CoreOptions, DocId, Layer, OpenOptions, ProjectInfo, SettingValueDto,
    UserSettings,
};
use model::EntityKind;
use proptest::prelude::*;

const O: &str = "http://example.org/o#";

const O_TTL: &str = r#"@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix : <http://example.org/o#> .

<http://example.org/o> a owl:Ontology .

:A a owl:Class .
:B a owl:Class .
:C a owl:Class .
:p a owl:ObjectProperty .
:q a owl:DatatypeProperty .

:A rdfs:subClassOf :B .
:C rdfs:subClassOf :B .
"#;

/// Another ontology without a default prefix and without imports.
const O2_TTL: &str = r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://example.org/o2> a owl:Ontology .

<http://example.org/o2#X> a owl:Class .
"#;

struct Open {
    core: Core,
    info: ProjectInfo,
    _folders: (Folder, Folder),
}

/// A project of the files `files` (name, text), opened offline.
fn open(files: &[(&str, &str)]) -> Open {
    let project = folder();
    for (name, text) in files {
        let path = project.path.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
        }
        fs::write(&path, text).unwrap_or_else(|e| panic!("{e}"));
    }
    open_folder(project)
}

fn open_folder(project: Folder) -> Open {
    let cache = folder();
    let core = Core::with(CoreOptions {
        user_settings: UserSettings::at(cache.path.join("settings.toml")),
        ..CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let info = core
        .open_project(
            &project.path,
            &OpenOptions {
                offline: true,
                cache: Some(cache.path.join("cache")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("open: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    Open {
        core,
        info,
        _folders: (project, cache),
    }
}

fn doc(open: &Open, file: &str) -> DocId {
    open.info
        .documents
        .iter()
        .find(|d| d.path.path().file_name() == Some(file))
        .map(|d| d.id)
        .unwrap_or_else(|| panic!("{file} not loaded: {:?}", open.info.documents))
}

/// Makes the entity `request` as the dialog does: with the key of the preview of it now.
fn create(
    open: &Open,
    request: &NewEntityDto,
    expected: RevisionDto,
) -> Result<api::refactor::NewEntityApplied, api::ApiError> {
    let key = open
        .core
        .preview_new_entity(request)
        .unwrap_or_else(|e| panic!("{e}"))
        .key;
    open.core.new_entity(request, expected, &key)
}

fn revision(open: &Open) -> RevisionDto {
    open.core.snapshots().latest().revision().into()
}

fn execute(open: &Open, label: &'static str, commands: Vec<CommandDto>) {
    open.core
        .execute(TransactionDto {
            label: api::foreign(label),
            commands,
            expected: revision(open),
        })
        .unwrap_or_else(|e| panic!("{label}: {e}"));
}

fn set_current(open: &Open, doc: Option<DocId>) {
    execute(
        open,
        "Set Working Ontology",
        vec![CommandDto::SetCurrentOntology {
            doc: doc.map(DocIdDto::from),
        }],
    );
}

/// Everything the documents hold that a command changes: per document its path, ontology id, prefixes and
/// components with their annotations, sorted.
fn fingerprint(open: &Open) -> Vec<String> {
    let snapshot = open.core.snapshots().latest();
    let mut out = Vec::new();
    for document in snapshot.documents() {
        let mut lines: Vec<String> = document
            .store()
            .iter()
            .map(|(_, comp)| model::annotated_key(comp))
            .collect();
        lines.extend(
            document
                .prefixes()
                .iter()
                .map(|(name, ns)| format!("prefix {name}: {ns}")),
        );
        lines.sort();
        out.push(format!("{} {}", document.path(), lines.join(" | ")));
    }
    out.sort();
    out
}

/// The components of `doc` as text (their debug form, which names kinds and IRIs).
fn keys(open: &Open, doc: DocId) -> BTreeSet<String> {
    let snapshot = open.core.snapshots().latest();
    let Some(document) = snapshot.document(doc) else {
        return BTreeSet::new();
    };
    document
        .store()
        .iter()
        .map(|(_, comp)| format!("{comp:?}"))
        .collect()
}

/// The id of the component of `doc` whose key contains every one of `parts`.
fn find(open: &Open, doc: DocId, parts: &[&str]) -> AxiomIdDto {
    let snapshot = open.core.snapshots().latest();
    let document = snapshot
        .document(doc)
        .unwrap_or_else(|| panic!("document {doc:?}"));
    document
        .store()
        .iter()
        .find(|(_, comp)| {
            let key = format!("{comp:?}");
            parts.iter().all(|part| key.contains(part))
        })
        .map(|(key, _)| AxiomIdDto::from(model::AxiomId { doc, key }))
        .unwrap_or_else(|| panic!("no component with {parts:?} in {:?}", keys(open, doc)))
}

/// Runs `step`, then checks that undo restores the state before it and redo the state after it.
fn undoable(open: &Open, name: &str, step: impl FnOnce(&Open)) {
    let before = fingerprint(open);
    step(open);
    let after = fingerprint(open);
    assert_ne!(before, after, "{name} changed nothing");
    open.core
        .undo()
        .unwrap_or_else(|e| panic!("undo {name}: {e}"));
    assert_eq!(fingerprint(open), before, "undo of {name}");
    open.core
        .redo()
        .unwrap_or_else(|e| panic!("redo {name}: {e}"));
    assert_eq!(fingerprint(open), after, "redo of {name}");
}

fn edit(open: &Open, target: FieldTarget, value: FieldValueDto) -> api::dto::AppliedDto {
    open.core
        .edit_field(FieldEditDto {
            target,
            value,
            expected: revision(open),
        })
        .unwrap_or_else(|e| panic!("edit: {e}"))
}

fn text(text: &str) -> FieldValueDto {
    FieldValueDto::Text {
        text: text.to_owned(),
    }
}

#[test]
fn every_catalog_command_via_api_undoes_and_redoes() {
    let open = open(&[("o.ttl", O_TTL), ("o2.ttl", O2_TTL)]);
    let o = doc(&open, "o.ttl");
    let o2 = doc(&open, "o2.ttl");
    set_current(&open, Some(o));

    // AddComponent: the add row of an entity group.
    let mut added = None;
    undoable(&open, "AddComponent", |open| {
        let applied = edit(
            open,
            FieldTarget::AddToEntity {
                doc: Some(o.into()),
                iri: format!("{O}A"),
                group: "class.subClassOf".to_owned(),
            },
            text("p some C"),
        );
        added = applied.created.first().copied();
    });
    let added = added.unwrap_or_else(|| panic!("created"));
    // ReplaceComponent: editing the row; the id stays.
    undoable(&open, "ReplaceComponent", |open| {
        edit(
            open,
            FieldTarget::Row {
                id: added,
                annotation: None,
                subject: Some(format!("{O}A")),
            },
            text("p some B"),
        );
    });
    // SetAxiomAnnotations: an annotation on the row.
    undoable(&open, "SetAxiomAnnotations", |open| {
        edit(
            open,
            FieldTarget::AddAnnotation {
                id: added,
                annotation: None,
            },
            FieldValueDto::Annotation {
                property: Some("rdfs:comment".to_owned()),
                value: Some("why".to_owned()),
                value_type: Some(ValueTypeDto::Plain),
            },
        );
    });
    // RemoveComponent: Delete.
    undoable(&open, "RemoveComponent", |open| {
        execute(
            open,
            "Delete",
            vec![CommandDto::RemoveComponent { id: added }],
        );
    });
    // SetOntologyIri and SetVersionIri: the header.
    undoable(&open, "SetVersionIri", |open| {
        execute(
            open,
            "Version",
            vec![CommandDto::SetVersionIri {
                doc: o2.into(),
                iri: Some("http://example.org/o2/1.0".to_owned()),
            }],
        );
    });
    undoable(&open, "SetOntologyIri", |open| {
        execute(
            open,
            "IRI",
            vec![CommandDto::SetOntologyIri {
                doc: o2.into(),
                iri: Some("http://example.org/o3".to_owned()),
            }],
        );
    });
    // SetPrefix and RemovePrefix: the prefixes table.
    undoable(&open, "SetPrefix", |open| {
        execute(
            open,
            "Prefix",
            vec![CommandDto::SetPrefix {
                doc: o.into(),
                prefix: "ex".to_owned(),
                namespace: "http://example.org/ex#".to_owned(),
            }],
        );
    });
    undoable(&open, "RemovePrefix", |open| {
        execute(
            open,
            "Remove Prefix",
            vec![CommandDto::RemovePrefix {
                doc: o.into(),
                prefix: "ex".to_owned(),
            }],
        );
    });
    // MoveComponents: „Move to Ontology…“.
    undoable(&open, "MoveComponents", |open| {
        let id = find(open, o, &["SubClassOf", "o#C", "o#B"]);
        open.core
            .move_axioms(&[id], o2, false, revision(open))
            .unwrap_or_else(|e| panic!("move: {e}"));
    });
    // MoveInText changes the text only: `move_in_text_changes_the_text_only`.
    // ApplyTextEdits: typing in the source view.
    undoable(&open, "ApplyTextEdits", |open| {
        let opened = open
            .core
            .open_source(o, "main", None)
            .unwrap_or_else(|e| panic!("source: {e}"));
        let source = &opened.view;
        let at = source
            .text
            .find(":C a owl:Class")
            .unwrap_or_else(|| panic!(":C"))
            + ":C a owl:Class".len();
        let at = source.text[..at].encode_utf16().count();
        let result = open
            .core
            .input_text(
                InputDto {
                    editor: opened.editor,
                    seq: 1,
                    base: source.version,
                    edits: vec![TextEditDto {
                        from: at,
                        to: at,
                        text: " ;\n    rdfs:label \"C\"".to_owned(),
                    }],
                },
                "main",
            )
            .unwrap_or_else(|e| panic!("input: {e}"));
        assert!(result.applied, "{result:?}");
    });
    // AddComponent through „New Entity…“.
    undoable(&open, "New Entity", |open| {
        create(
            open,
            &NewEntityDto {
                kind: EntityKindDto::Class,
                name: "cutting tool".to_owned(),
                iri: None,
                parent: None,
                doc: None,
                created: None,
            },
            revision(open),
        )
        .unwrap_or_else(|e| panic!("new entity: {e}"));
    });
    // SetCurrentOntology: no undo step.
    let steps = open
        .core
        .undo_state()
        .unwrap_or_else(|e| panic!("{e}"))
        .undo_len;
    set_current(&open, Some(o2));
    assert_eq!(open.core.snapshots().latest().current_ontology(), Some(o2));
    let state = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(state.undo_len, steps);
}

#[test]
fn move_in_text_changes_the_text_only() {
    // MoveInText changes no component: the fingerprint above cannot see it, the source text can.
    let open = open(&[("o.ttl", O_TTL)]);
    let o = doc(&open, "o.ttl");
    let before = open.core.view_source(o).unwrap_or_else(|e| panic!("{e}"));
    open.core
        .set_setting(
            Layer::User,
            "editor.row_order",
            Some(SettingValueDto::Text("document".to_owned())),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    open.core
        .move_in_text(
            o,
            &TextItemDto::Prefix {
                name: String::new(),
            },
            Some(&TextItemDto::Prefix {
                name: "rdfs".to_owned(),
            }),
            revision(&open),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let after = open.core.view_source(o).unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(before.text, after.text);
    assert!(
        after
            .text
            .starts_with("@prefix : <http://example.org/o#> ."),
        "{}",
        after.text
    );
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    let undone = open.core.view_source(o).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(undone.text, before.text);
}

#[test]
fn name_scheme_camel_case_per_kind() {
    assert_eq!(
        fragment(
            default_case(EntityKind::Class),
            "cutting tool",
            Separator::Camel
        ),
        "CuttingTool"
    );
    assert_eq!(
        fragment(
            default_case(EntityKind::ObjectProperty),
            "has part",
            Separator::Camel
        ),
        "hasPart"
    );
    assert_eq!(
        fragment(
            default_case(EntityKind::DataProperty),
            "Serial Number",
            Separator::Camel
        ),
        "serialNumber"
    );
    assert_eq!(
        fragment(
            default_case(EntityKind::AnnotationProperty),
            "editor note",
            Separator::Camel
        ),
        "editorNote"
    );
    // Individuals and datatypes use lowerCamelCase too.
    assert_eq!(
        fragment(
            default_case(EntityKind::NamedIndividual),
            "press 7",
            Separator::Camel
        ),
        "press7"
    );
    assert_eq!(
        fragment(
            default_case(EntityKind::Datatype),
            "positive Int",
            Separator::Camel
        ),
        "positiveInt"
    );
    // The rest of each word stays as typed; white space of any kind joins.
    assert_eq!(
        fragment(
            default_case(EntityKind::Class),
            "  CNC   machineX\tunit ",
            Separator::Camel
        ),
        "CNCMachineXUnit"
    );
    assert_eq!(
        fragment(default_case(EntityKind::Class), "Machine", Separator::Camel),
        "Machine"
    );
}

#[test]
fn fragment_follows_camel_case_acronyms_and_full_stops() {
    // camelCase in the name gives the same fragment as words.
    assert_eq!(
        fragment(
            default_case(EntityKind::Class),
            "cuttingTool",
            Separator::Camel
        ),
        "CuttingTool"
    );
    assert_eq!(
        fragment(
            default_case(EntityKind::ObjectProperty),
            "HasPart",
            Separator::Camel
        ),
        "hasPart"
    );
    assert_eq!(
        fragment(
            default_case(EntityKind::ObjectProperty),
            "HTTP server",
            Separator::Camel
        ),
        "httpServer"
    );
    assert_eq!(
        fragment(
            default_case(EntityKind::Class),
            "Dr. Smith",
            Separator::Camel
        ),
        "DrSmith"
    );
}

#[test]
fn fragment_underscore_separator() {
    assert_eq!(
        fragment(
            default_case(EntityKind::Class),
            "cutting tool",
            Separator::Underscore
        ),
        "Cutting_Tool"
    );
    assert_eq!(
        fragment(
            default_case(EntityKind::ObjectProperty),
            "hasPart",
            Separator::Underscore
        ),
        "has_Part"
    );
    assert_eq!(
        fragment(
            default_case(EntityKind::Class),
            "Machine",
            Separator::Underscore
        ),
        "Machine"
    );
}

#[test]
fn label_case_title_lower_as_typed() {
    assert_eq!(label("CuttingTool", LabelCase::Title), "Cutting Tool");
    assert_eq!(label("cutting tool", LabelCase::Title), "Cutting Tool");
    assert_eq!(label("hasPart", LabelCase::Lower), "has part");
    assert_eq!(label("HTTPServer", LabelCase::Lower), "HTTP server");
    assert_eq!(label("  my  Tool ", LabelCase::AsTyped), "my  Tool");
}

#[test]
fn new_entities_settings_apply() {
    let open = open(&[
        ("o.ttl", O_TTL),
        (
            ".noesis/settings.toml",
            "[new_entities]\nseparator = \"underscore\"\nlabel_case = \"lower\"\niri_display = \"full\"\n",
        ),
    ]);
    set_current(&open, Some(doc(&open, "o.ttl")));
    let p = preview(&open, EntityKindDto::Class, "CuttingTool", None);
    assert_eq!(p.iri.as_deref(), Some("http://example.org/o#Cutting_Tool"));
    assert_eq!(p.generated_shown, p.generated);
    let texts: Vec<String> = p.axioms.iter().map(|t| tokens_text(t)).collect();
    assert!(
        texts.iter().any(|t| t.contains("\"cutting tool\"")),
        "{texts:?}"
    );
    // The defaults: prefixed names, Title Case.
    let plain = self::open(&[("o.ttl", O_TTL)]);
    set_current(&plain, Some(doc(&plain, "o.ttl")));
    let p = preview(&plain, EntityKindDto::Class, "cutting tool", None);
    assert_eq!(p.generated_shown.as_deref(), Some(":CuttingTool"));
}

#[test]
fn prefixed_iri_is_expanded() {
    let open = open(&[("o.ttl", O_TTL)]);
    set_current(&open, Some(doc(&open, "o.ttl")));
    let p = open
        .core
        .preview_new_entity(&NewEntityDto {
            kind: EntityKindDto::Class,
            name: "cutting tool".to_owned(),
            iri: Some(":Tool".to_owned()),
            parent: None,
            doc: None,
            created: None,
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(p.iri.as_deref(), Some("http://example.org/o#Tool"));
    assert!(blockers(&p).is_empty(), "{p:?}");
}

/// A typed IRI means what it means in a field: brackets go, a built-in prefix and the default one are known.
#[test]
fn a_typed_iri_is_read_as_a_field_reads_it() {
    let open = open(&[("o.ttl", O_TTL)]);
    set_current(&open, Some(doc(&open, "o.ttl")));
    for (typed, meant) in [
        (
            "<http://example.org/other/Tool>",
            "http://example.org/other/Tool",
        ),
        ("xsd:Tool", "http://www.w3.org/2001/XMLSchema#Tool"),
        ("Tool", "http://example.org/o#Tool"),
        (" :Tool ", "http://example.org/o#Tool"),
    ] {
        let p = preview_typed(&open, typed);
        assert_eq!(p.iri.as_deref(), Some(meant), "{typed}");
        assert!(blockers(&p).is_empty(), "{typed}: {p:?}");
    }
    // A prefix nobody declares is no IRI of its own scheme.
    let p = preview_typed(&open, "nope:Tool");
    assert!(!blockers(&p).is_empty(), "{p:?}");
}

fn preview(open: &Open, kind: EntityKindDto, name: &str, parent: Option<&str>) -> NewEntityPreview {
    open.core
        .preview_new_entity(&NewEntityDto {
            kind,
            name: name.to_owned(),
            iri: None,
            parent: parent.map(str::to_owned),
            doc: None,
            created: None,
        })
        .unwrap_or_else(|e| panic!("preview: {e}"))
}

fn blockers(preview: &NewEntityPreview) -> Vec<String> {
    preview
        .checks
        .iter()
        .filter(|c| c.blocker)
        .map(|c| c.message.english())
        .collect()
}

#[test]
fn namespace_from_default_prefix_or_ontology_iri() {
    let open = open(&[("o.ttl", O_TTL), ("o2.ttl", O2_TTL)]);
    // With a default prefix: its namespace.
    set_current(&open, Some(doc(&open, "o.ttl")));
    let p = preview(&open, EntityKindDto::Class, "cutting tool", None);
    assert_eq!(p.iri.as_deref(), Some("http://example.org/o#CuttingTool"));
    assert_eq!(p.generated, p.iri);
    assert!(blockers(&p).is_empty(), "{p:?}");
    // Without: the ontology IRI with `#`.
    set_current(&open, Some(doc(&open, "o2.ttl")));
    let p = preview(&open, EntityKindDto::ObjectProperty, "has part", None);
    assert_eq!(p.iri.as_deref(), Some("http://example.org/o2#hasPart"));
}

#[test]
fn edited_iri_wins() {
    let open = open(&[("o.ttl", O_TTL)]);
    let o = doc(&open, "o.ttl");
    set_current(&open, Some(o));
    let request = NewEntityDto {
        kind: EntityKindDto::Class,
        name: "cutting tool".to_owned(),
        iri: Some("http://example.org/other/Tool".to_owned()),
        parent: None,
        doc: None,
        created: None,
    };
    let p = open
        .core
        .preview_new_entity(&request)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        p.generated.as_deref(),
        Some("http://example.org/o#CuttingTool")
    );
    assert_eq!(p.iri.as_deref(), Some("http://example.org/other/Tool"));
    let made = create(&open, &request, revision(&open)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(made.iri, "http://example.org/other/Tool");
    assert!(
        keys(&open, o)
            .iter()
            .any(|k| k.contains("http://example.org/other/Tool")),
        "{:?}",
        keys(&open, o)
    );
    // An IRI that is not absolute blocks.
    let p = open
        .core
        .preview_new_entity(&NewEntityDto {
            iri: Some("no iri".to_owned()),
            ..request
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!blockers(&p).is_empty(), "{p:?}");
}

/// The preview blocks what applying would reject, whether the IRI is generated or typed.
#[test]
fn generated_iri_with_invalid_namespace_is_blocked() {
    let open = open(&[
        ("o.ttl", O_TTL),
        (
            ".noesis/settings.toml",
            "[new_entities]\nnamespace = \"http://bad host/#\"\n",
        ),
    ]);
    let o = doc(&open, "o.ttl");
    set_current(&open, Some(o));
    let p = preview(&open, EntityKindDto::Class, "Tool", None);
    assert_eq!(p.iri.as_deref(), Some("http://bad host/#Tool"));
    assert!(!blockers(&p).is_empty(), "{p:?}");
    let before = revision(&open);
    let request = NewEntityDto {
        kind: EntityKindDto::Class,
        name: "Tool".to_owned(),
        iri: None,
        parent: None,
        doc: None,
        created: None,
    };
    assert!(create(&open, &request, before).is_err());
    assert_eq!(revision(&open), before);
    // The same IRI typed in blocks alike; a valid one passes both steps.
    let typed = preview_typed(&open, "http://bad host/#Tool");
    assert!(!blockers(&typed).is_empty(), "{typed:?}");
    let valid = preview_typed(&open, "http://example.org/o#Tool");
    assert!(blockers(&valid).is_empty(), "{valid:?}");
    // With a valid namespace, a name an IRI does not take blocks as the name.
    let plain = self::open(&[("o.ttl", O_TTL)]);
    set_current(&plain, Some(doc(&plain, "o.ttl")));
    let p = preview(&plain, EntityKindDto::Class, "Tool\"Box", None);
    assert_eq!(
        blockers(&p),
        ["The name has characters an IRI does not take"],
        "{p:?}"
    );
    // No name: asked for, and the namespace still told.
    let p = preview(&open, EntityKindDto::Class, "", None);
    let found = blockers(&p);
    assert!(found.contains(&"Enter a name".to_owned()), "{p:?}");
    assert!(
        p.checks
            .iter()
            .any(|c| c.blocker && c.code == CheckCode::NameMissing),
        "{p:?}"
    );
    assert!(
        found.iter().any(|m| m.starts_with("The namespace")),
        "{p:?}"
    );
}

fn preview_typed(open: &Open, iri: &str) -> NewEntityPreview {
    open.core
        .preview_new_entity(&NewEntityDto {
            kind: EntityKindDto::Class,
            name: "Tool".to_owned(),
            iri: Some(iri.to_owned()),
            parent: None,
            doc: None,
            created: None,
        })
        .unwrap_or_else(|e| panic!("preview: {e}"))
}

#[test]
fn label_in_first_content_language() {
    // Without content languages: a label without a tag.
    let plain = open(&[("o.ttl", O_TTL)]);
    set_current(&plain, Some(doc(&plain, "o.ttl")));
    let p = preview(&plain, EntityKindDto::Class, "cutting tool", None);
    let label = p
        .axioms
        .iter()
        .map(|tokens| tokens_text(tokens))
        .find(|t| t.contains("rdfs:label"))
        .unwrap_or_else(|| panic!("label: {p:?}"));
    assert!(
        label.contains("\"Cutting Tool\"") && !label.contains('@'),
        "{label}"
    );
    // With: the first one.
    let open = open(&[
        ("o.ttl", O_TTL),
        (
            ".noesis/settings.toml",
            "[project]\nlanguages = [\"de\", \"en\"]\n",
        ),
    ]);
    let o = doc(&open, "o.ttl");
    set_current(&open, Some(o));
    create(
        &open,
        &NewEntityDto {
            kind: EntityKindDto::Class,
            name: "cutting tool".to_owned(),
            iri: None,
            parent: None,
            doc: None,
            created: None,
        },
        revision(&open),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        keys(&open, o)
            .iter()
            .any(|k| k.contains("Cutting Tool") && k.contains("lang: \"de\"")),
        "{:?}",
        keys(&open, o)
    );
}

fn tokens_text(tokens: &[api::view::TokenDto]) -> String {
    serde_json::to_string(tokens).unwrap_or_default()
}

#[test]
fn creating_an_entity_respects_the_preview_after_a_namespace_change() {
    let open = open(&[("o.ttl", O_TTL)]);
    set_current(&open, Some(doc(&open, "o.ttl")));
    let request = NewEntityDto {
        kind: EntityKindDto::Class,
        name: "Drill".to_owned(),
        iri: None,
        parent: None,
        doc: None,
        created: None,
    };
    let shown = open
        .core
        .preview_new_entity(&request)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(shown.iri.as_deref(), Some("http://example.org/o#Drill"));
    open.core
        .set_setting(
            api::Layer::Project,
            "new_entities.namespace",
            Some(api::SettingValueDto::Text(
                "http://other.org/ns#".to_owned(),
            )),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let fresh = open
        .core
        .preview_new_entity(&request)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(fresh.iri.as_deref(), Some("http://other.org/ns#Drill"));
    let before = revision(&open);
    let result = open.core.new_entity(&request, shown.revision, &shown.key);
    assert!(
        matches!(result, Err(api::ApiError::PreviewChanged)),
        "created an unpreviewed IRI: {result:?}"
    );
    assert_eq!(revision(&open), before, "the model stays");
    // With the fresh preview it is made as shown.
    let made = open
        .core
        .new_entity(&request, fresh.revision, &fresh.key)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(Some(made.iri), fresh.iri);
}

#[test]
fn creating_an_entity_asks_again_once_the_label_rules_change() {
    let open = open(&[("o.ttl", O_TTL)]);
    set_current(&open, Some(doc(&open, "o.ttl")));
    let request = NewEntityDto {
        kind: EntityKindDto::Class,
        name: "cutting tool".to_owned(),
        iri: Some("http://example.org/o#Typed".to_owned()),
        parent: None,
        doc: None,
        created: None,
    };
    let (shown, fresh) = made_only_as_previewed_after(
        &open,
        &request,
        "new_entities.label_case",
        api::SettingValueDto::Text("lower".to_owned()),
    );
    // A typed IRI stays; the label it adds changes all the same.
    assert_eq!(fresh, shown);
}

/// Previews `request`, sets the setting `key` to `value`, and checks that the entity is not made with the key of that
/// preview but with the one of a fresh preview, and as that one shows it. The IRIs before and after.
fn made_only_as_previewed_after(
    open: &Open,
    request: &NewEntityDto,
    key: &str,
    value: api::SettingValueDto,
) -> (Option<String>, Option<String>) {
    let preview = || {
        open.core
            .preview_new_entity(request)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let shown = preview();
    open.core
        .set_setting(api::Layer::Project, key, Some(value))
        .unwrap_or_else(|e| panic!("{key}: {e}"));
    let before = revision(open);
    let result = open.core.new_entity(request, shown.revision, &shown.key);
    assert!(
        matches!(result, Err(api::ApiError::PreviewChanged)),
        "{key}: {result:?}"
    );
    assert_eq!(revision(open), before, "{key}: the model stays");
    let fresh = preview();
    let made = open
        .core
        .new_entity(request, fresh.revision, &fresh.key)
        .unwrap_or_else(|e| panic!("{key}: {e}"));
    assert_eq!(Some(&made.iri), fresh.iri.as_ref(), "{key}");
    (shown.iri, fresh.iri)
}

#[test]
fn creating_an_entity_asks_again_once_the_separator_changes() {
    let open = open(&[("o.ttl", O_TTL)]);
    set_current(&open, Some(doc(&open, "o.ttl")));
    let request = NewEntityDto {
        kind: EntityKindDto::Class,
        name: "cutting tool".to_owned(),
        iri: None,
        parent: None,
        doc: None,
        created: None,
    };
    let (shown, fresh) = made_only_as_previewed_after(
        &open,
        &request,
        "new_entities.separator",
        api::SettingValueDto::Text("underscore".to_owned()),
    );
    assert_eq!(shown.as_deref(), Some("http://example.org/o#CuttingTool"));
    assert_eq!(fresh.as_deref(), Some("http://example.org/o#Cutting_Tool"));
}

#[test]
fn creating_an_entity_asks_again_only_once_the_namespace_of_its_own_ontology_changes() {
    let open = open(&[("o.ttl", O_TTL), ("o2.ttl", O2_TTL)]);
    set_current(&open, Some(doc(&open, "o.ttl")));
    let into = |file: &str| NewEntityDto {
        kind: EntityKindDto::Class,
        name: "Drill".to_owned(),
        iri: None,
        parent: None,
        doc: Some(doc(&open, file).into()),
        created: None,
    };
    let other = open
        .core
        .preview_new_entity(&into("o.ttl"))
        .unwrap_or_else(|e| panic!("{e}"));
    let (shown, fresh) = made_only_as_previewed_after(
        &open,
        &into("o2.ttl"),
        "new_entities.namespaces",
        api::SettingValueDto::Map(vec![(
            "http://example.org/o2".to_owned(),
            "http://other.org/two#".to_owned(),
        )]),
    );
    assert_eq!(shown.as_deref(), Some("http://example.org/o2#Drill"));
    assert_eq!(fresh.as_deref(), Some("http://other.org/two#Drill"));
    // The rule of the one ontology leaves the preview of the other as it was.
    let made = open
        .core
        .new_entity(&into("o.ttl"), other.revision, &other.key)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(made.iri, "http://example.org/o#Drill");
}

#[test]
fn new_entity_goes_to_current_ontology() {
    let open = open(&[("o.ttl", O_TTL), ("o2.ttl", O2_TTL)]);
    let o2 = doc(&open, "o2.ttl");
    set_current(&open, Some(o2));
    let p = preview(&open, EntityKindDto::NamedIndividual, "press 7", None);
    assert_eq!(p.doc, Some(o2.into()));
    let made = create(
        &open,
        &NewEntityDto {
            kind: EntityKindDto::NamedIndividual,
            name: "press 7".to_owned(),
            iri: None,
            parent: None,
            doc: None,
            created: None,
        },
        revision(&open),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(made.iri, "http://example.org/o2#press7");
    assert_eq!(made.applied.created.len(), 2, "declaration and label");
    assert!(made.applied.created.iter().all(|id| id.doc == o2.into()));
}

#[test]
fn no_current_ontology_blocks() {
    let open = open(&[("o.ttl", O_TTL)]);
    set_current(&open, None);
    let p = preview(&open, EntityKindDto::Class, "x", None);
    assert_eq!(p.doc, None);
    assert!(!blockers(&p).is_empty());
    let result = create(
        &open,
        &NewEntityDto {
            kind: EntityKindDto::Class,
            name: "x".to_owned(),
            iri: None,
            parent: None,
            doc: None,
            created: None,
        },
        revision(&open),
    );
    assert!(matches!(result, Err(ApiError::Invalid(_))), "{result:?}");
}

#[test]
fn new_entity_collision_blocks() {
    let open = open(&[("o.ttl", O_TTL)]);
    set_current(&open, Some(doc(&open, "o.ttl")));
    let p = preview(&open, EntityKindDto::Class, "a", None);
    assert_eq!(p.iri.as_deref(), Some("http://example.org/o#A"));
    assert!(
        blockers(&p).iter().any(|m| m.contains("already exists")),
        "{p:?}"
    );
    // An empty name blocks, and a name an IRI does not take.
    assert!(!blockers(&preview(&open, EntityKindDto::Class, "  ", None)).is_empty());
    assert!(!blockers(&preview(&open, EntityKindDto::Class, "a<b", None)).is_empty());
}

#[test]
fn new_entity_punning_warns() {
    let open = open(&[("o.ttl", O_TTL)]);
    set_current(&open, Some(doc(&open, "o.ttl")));
    // `p` is an object property; a class `P`? No: the fragment of a class is `P`. An individual `p` puns.
    let p = preview(&open, EntityKindDto::NamedIndividual, "p", None);
    assert_eq!(p.iri.as_deref(), Some("http://example.org/o#p"));
    assert!(blockers(&p).is_empty(), "{p:?}");
    assert!(
        p.checks
            .iter()
            .any(|c| !c.blocker && c.message.english().contains("punning")),
        "{p:?}"
    );
}

#[test]
fn new_entity_is_one_undo_step() {
    let open = open(&[("o.ttl", O_TTL)]);
    let o = doc(&open, "o.ttl");
    set_current(&open, Some(o));
    let before = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    let made = create(
        &open,
        &NewEntityDto {
            kind: EntityKindDto::Class,
            name: "drill".to_owned(),
            iri: None,
            parent: Some(format!("{O}B")),
            doc: None,
            created: None,
        },
        revision(&open),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        made.applied.created.len(),
        3,
        "declaration, label, SubClassOf"
    );
    assert_eq!(
        made.applied.label.map(|l| l.english()).as_deref(),
        Some("New Class <http://example.org/o#Drill>")
    );
    let after = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(after.undo_len, before.undo_len + 1);
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!keys(&open, o).iter().any(|k| k.contains("Drill")));
}

/// What the target states about an undeclared entity already is not added again when the entity is made.
#[test]
fn a_new_entity_keeps_what_its_ontology_says_about_it_already() {
    let stated = format!("{O_TTL}:Drill rdfs:subClassOf :B .\n");
    let open = open(&[("o.ttl", &stated)]);
    let o = doc(&open, "o.ttl");
    set_current(&open, Some(o));
    let request = NewEntityDto {
        kind: EntityKindDto::Class,
        name: "drill".to_owned(),
        iri: Some(format!("{O}Drill")),
        parent: Some(format!("{O}B")),
        doc: None,
        created: None,
    };
    let shown = preview(&open, EntityKindDto::Class, "drill", Some(&format!("{O}B")));
    assert_eq!(blockers(&shown), Vec::<&str>::new());
    assert_eq!(shown.axioms.len(), 2, "declaration and label: {shown:?}");
    undoable(&open, "new entity", |open| {
        create(open, &request, revision(open)).unwrap_or_else(|e| panic!("{e}"));
        let below = keys(open, o)
            .iter()
            .filter(|k| k.contains("SubClassOf") && k.contains("Drill"))
            .count();
        assert_eq!(below, 1);
    });
}

#[test]
fn new_entity_parent_per_kind() {
    let open = open(&[("o.ttl", O_TTL)]);
    set_current(&open, Some(doc(&open, "o.ttl")));
    let text = |p: &NewEntityPreview| {
        p.axioms
            .iter()
            .map(|t| tokens_text(t))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let class = preview(&open, EntityKindDto::Class, "drill", Some(&format!("{O}B")));
    assert!(text(&class).contains("SubClassOf"), "{}", text(&class));
    let property = preview(
        &open,
        EntityKindDto::ObjectProperty,
        "has drill",
        Some(&format!("{O}p")),
    );
    assert!(
        text(&property).contains("SubPropertyOf"),
        "{}",
        text(&property)
    );
    let data = preview(
        &open,
        EntityKindDto::DataProperty,
        "depth",
        Some(&format!("{O}q")),
    );
    assert!(text(&data).contains("SubPropertyOf"), "{}", text(&data));
    // A parent of another kind is a wrong request.
    let wrong = open.core.preview_new_entity(&NewEntityDto {
        kind: EntityKindDto::Class,
        name: "x".to_owned(),
        iri: None,
        parent: Some(format!("{O}p")),
        doc: None,
        created: None,
    });
    assert!(matches!(wrong, Err(ApiError::Invalid(_))), "{wrong:?}");
}

fn move_preview(open: &Open, ids: &[AxiomIdDto], to: DocId) -> MovePreview {
    open.core
        .preview_move(ids, to)
        .unwrap_or_else(|e| panic!("preview move: {e}"))
}

#[test]
fn move_suggests_import_when_needed() {
    let open = open(&[("o.ttl", O_TTL), ("o2.ttl", O2_TTL)]);
    let o = doc(&open, "o.ttl");
    let o2 = doc(&open, "o2.ttl");
    let id = find(&open, o, &["SubClassOf", "o#A", "o#B"]);
    let p = move_preview(&open, &[id], o2);
    assert_eq!(p.moved, vec![id]);
    assert_eq!(p.imports.len(), 1, "{p:?}");
    assert_eq!(p.imports[0].iri, "http://example.org/o");
    assert!(!p.imports[0].cycle);
    assert!(p.checks.iter().all(|c| !c.blocker), "{p:?}");
    open.core
        .move_axioms(&[id], o2, true, revision(&open))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        keys(&open, o2)
            .iter()
            .any(|k| k.contains("SubClassOf") && k.contains("o#A"))
    );
    assert!(
        keys(&open, o2)
            .iter()
            .any(|k| k.contains("Import") && k.contains("http://example.org/o"))
    );
    assert!(
        !keys(&open, o)
            .iter()
            .any(|k| k.contains("SubClassOf") && k.contains("o#A"))
    );
    // One undo step for move and import.
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!keys(&open, o2).iter().any(|k| k.contains("Import")));
    assert!(
        keys(&open, o)
            .iter()
            .any(|k| k.contains("SubClassOf") && k.contains("o#A"))
    );
}

#[test]
fn move_without_import() {
    let open = open(&[("o.ttl", O_TTL), ("o2.ttl", O2_TTL)]);
    let o = doc(&open, "o.ttl");
    let o2 = doc(&open, "o2.ttl");
    let id = find(&open, o, &["SubClassOf", "o#A", "o#B"]);
    let applied = open
        .core
        .move_axioms(&[id], o2, false, revision(&open))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        applied.label.map(|l| l.english()).as_deref(),
        Some("Move Axiom to o2")
    );
    assert!(keys(&open, o2).iter().any(|k| k.contains("SubClassOf")));
    assert!(!keys(&open, o2).iter().any(|k| k.contains("Import")));
}

#[test]
fn move_duplicate_becomes_remove() {
    // o2 has `A SubClassOf B` already.
    let o2 = r#"@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix : <http://example.org/o#> .

<http://example.org/o2> a owl:Ontology ;
    owl:imports <http://example.org/o> .

:A rdfs:subClassOf :B .
"#;
    let open = open(&[("o.ttl", O_TTL), ("o2.ttl", o2)]);
    let o = doc(&open, "o.ttl");
    let o2 = doc(&open, "o2.ttl");
    let a = find(&open, o, &["SubClassOf", "o#A", "o#B"]);
    let c = find(&open, o, &["SubClassOf", "o#C", "o#B"]);
    let p = move_preview(&open, &[a, c], o2);
    assert_eq!(p.removed, vec![a]);
    assert_eq!(p.moved, vec![c]);
    assert!(p.imports.is_empty(), "o2 imports o: {p:?}");
    let applied = open
        .core
        .move_axioms(&[a, c], o2, true, revision(&open))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        applied.label.map(|l| l.english()).as_deref(),
        Some("Move 2 Axioms to o2")
    );
    assert!(!keys(&open, o).iter().any(|k| k.contains("SubClassOf")));
    let in_o2 = keys(&open, o2);
    assert_eq!(
        in_o2.iter().filter(|k| k.contains("SubClassOf")).count(),
        2,
        "{in_o2:?}"
    );
    // Axioms in the target already stay and count as unchanged.
    let a2 = find(&open, o2, &["SubClassOf", "o#A"]);
    let p = move_preview(&open, &[a2], o2);
    assert_eq!(p.unchanged, vec![a2]);
    assert!(p.checks.iter().any(|c| c.blocker));
}

/// The same axiom in two of the documents it moves from arrives once and leaves both.
#[test]
fn moving_an_axiom_of_two_documents_adds_it_once() {
    let open = open(&[
        ("o.ttl", O_TTL),
        (
            "same.ttl",
            &O_TTL.replace("example.org/o>", "example.org/same>"),
        ),
        ("o2.ttl", O2_TTL),
    ]);
    let [o, same, o2] = ["o.ttl", "same.ttl", "o2.ttl"].map(|file| doc(&open, file));
    let ids = [o, same].map(|doc| find(&open, doc, &["SubClassOf", "o#A", "o#B"]));
    let p = move_preview(&open, &ids, o2);
    assert_eq!((p.moved, p.removed), (vec![ids[0]], vec![ids[1]]));
    undoable(&open, "move", |open| {
        open.core
            .move_axioms(&ids, o2, false, revision(open))
            .unwrap_or_else(|e| panic!("{e}"));
        let holds = [o, same, o2].map(|doc| {
            let of_a = |k: &&String| k.contains("SubClassOf") && k.contains("o#A");
            keys(open, doc).iter().filter(of_a).count()
        });
        assert_eq!(holds, [0, 0, 1]);
    });
}

/// An anonymous individual is one only within its document: axioms that differ in nothing but whose `_:x` they name
/// all arrive, also where the target has a `_:x` of its own.
#[test]
fn moving_axioms_about_anonymous_individuals_keeps_each() {
    let about = |text: &str, iri: &str| {
        format!(
            "{}<http://example.org/o#A> <http://www.w3.org/2000/01/rdf-schema#seeAlso> _:x .\n",
            text.replace("example.org/o>", iri)
        )
    };
    let open = open(&[
        ("o.ttl", &about(O_TTL, "example.org/o>")),
        ("same.ttl", &about(O_TTL, "example.org/same>")),
        ("o2.ttl", &about(O2_TTL, "example.org/o2>")),
    ]);
    let [o, same, o2] = ["o.ttl", "same.ttl", "o2.ttl"].map(|file| doc(&open, file));
    let ids = [o, same].map(|doc| find(&open, doc, &["seeAlso"]));
    let p = move_preview(&open, &ids, o2);
    assert_eq!((p.moved, p.removed), (ids.to_vec(), Vec::new()));
    undoable(&open, "move", |open| {
        open.core
            .move_axioms(&ids, o2, false, revision(open))
            .unwrap_or_else(|e| panic!("{e}"));
        let holds = [o, same, o2].map(|doc| {
            let about = |k: &&String| k.contains("seeAlso");
            keys(open, doc).iter().filter(about).count()
        });
        assert_eq!(holds, [0, 0, 3]);
    });
}

/// An anonymous individual is one only within its document: a copy brings its own along, whatever label the target
/// uses for another, and axioms copied together stay about one individual.
#[test]
fn copying_axioms_about_an_anonymous_individual_brings_another_one() {
    const SEE: &str = "<http://www.w3.org/2000/01/rdf-schema#seeAlso>";
    let about = |text: &str| format!("{text}<{O}A> {SEE} _:x .\n<{O}B> {SEE} _:x .\n");
    let same = about(O_TTL).replace("example.org/o>", "example.org/same>");
    let open = open(&[
        ("o.ttl", &about(O_TTL)),
        ("same.ttl", &same),
        ("o2.ttl", &about(O2_TTL)),
    ]);
    let [o, same, o2] = ["o.ttl", "same.ttl", "o2.ttl"].map(|file| doc(&open, file));
    set_current(&open, Some(o2));
    let see = |doc, class: &str| find(&open, doc, &["seeAlso", class]);
    let ids = [
        see(o, "o#A"),
        see(o, "o#B"),
        see(same, "o#A"),
        find(&open, o, &["SubClassOf", "o#A", "o#B"]),
    ];
    // The classes that name each individual of the target, by individual.
    let individuals = |open: &Open| {
        let snapshot = open.core.snapshots().latest();
        let mut out: std::collections::BTreeMap<String, Vec<&str>> = Default::default();
        for (_, comp) in snapshot
            .document(o2)
            .into_iter()
            .flat_map(|d| d.store().iter())
        {
            for name in model::rdf::anonymous_names(comp) {
                let text = format!("{comp:?}");
                let class = if text.contains("o#A") { "A" } else { "B" };
                out.entry(name.to_string()).or_default().push(class);
            }
        }
        let mut out: Vec<Vec<&str>> = out.into_values().collect();
        out.iter_mut().for_each(|classes| classes.sort_unstable());
        out.sort();
        out
    };
    undoable(&open, "copy", |open| {
        let copied = open
            .core
            .copy_to_current(&ids, revision(open))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(copied.created.len(), 4);
        assert_eq!(
            individuals(open),
            [vec!["A"], vec!["A", "B"], vec!["A", "B"]]
        );
        find(open, o2, &["SubClassOf", "o#A", "o#B"]);
    });
}

/// Two files of one ontology need one import of it.
#[test]
fn moving_from_two_files_of_one_ontology_adds_one_import() {
    let open = open(&[("a.ttl", O_TTL), ("b.ttl", O_TTL), ("o2.ttl", O2_TTL)]);
    let [a, b, o2] = ["a.ttl", "b.ttl", "o2.ttl"].map(|file| doc(&open, file));
    let ids = [
        find(&open, a, &["SubClassOf", "o#A", "o#B"]),
        find(&open, b, &["SubClassOf", "o#C", "o#B"]),
    ];
    assert_eq!(move_preview(&open, &ids, o2).imports.len(), 1);
    open.core
        .move_axioms(&ids, o2, true, revision(&open))
        .unwrap_or_else(|e| panic!("{e}"));
}

/// An import the target states already is not suggested again while it does not lead to the document yet.
#[test]
fn moving_twice_adds_the_import_once() {
    let open = open(&[("o.ttl", O_TTL), ("o2.ttl", O2_TTL)]);
    let [o, o2] = ["o.ttl", "o2.ttl"].map(|file| doc(&open, file));
    for child in ["o#A", "o#C"] {
        let id = find(&open, o, &["SubClassOf", child, "o#B"]);
        open.core
            .move_axioms(&[id], o2, true, revision(&open))
            .unwrap_or_else(|e| panic!("{child}: {e}"));
    }
    let imports = keys(&open, o2)
        .iter()
        .filter(|k| k.contains("Import"))
        .count();
    assert_eq!(imports, 1);
}

#[test]
fn move_cycle_warns() {
    // o imports o2: importing o into o2 closes a cycle.
    let o = O_TTL.replace(
        "<http://example.org/o> a owl:Ontology .",
        "<http://example.org/o> a owl:Ontology ;\n    owl:imports <http://example.org/o2> .",
    );
    let open = open(&[("o.ttl", &o), ("o2.ttl", O2_TTL)]);
    let o = doc(&open, "o.ttl");
    let o2 = doc(&open, "o2.ttl");
    let id = find(&open, o, &["SubClassOf", "o#A", "o#B"]);
    let p = move_preview(&open, &[id], o2);
    assert_eq!(p.imports.len(), 1, "{p:?}");
    assert!(p.imports[0].cycle);
    assert!(
        p.checks
            .iter()
            .any(|c| !c.blocker && c.message.english().contains("cycle")),
        "{p:?}"
    );
    assert!(p.checks.iter().all(|c| !c.blocker));
}

#[test]
fn move_read_only_blocks() {
    let project = folder();
    fs::write(project.path.join("o.ttl"), O_TTL).unwrap_or_else(|e| panic!("{e}"));
    fs::write(project.path.join("o2.ttl"), O2_TTL).unwrap_or_else(|e| panic!("{e}"));
    let path = project.path.join("o2.ttl");
    let mut permissions = fs::metadata(&path)
        .unwrap_or_else(|e| panic!("{e}"))
        .permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap_or_else(|e| panic!("{e}"));
    let open = open_folder(project);
    let o = doc(&open, "o.ttl");
    let o2 = doc(&open, "o2.ttl");
    // Into a read-only document.
    let id = find(&open, o, &["SubClassOf", "o#A", "o#B"]);
    let p = move_preview(&open, &[id], o2);
    assert!(
        p.checks
            .iter()
            .any(|c| c.blocker && c.message.english().contains("read-only")),
        "{p:?}"
    );
    // Out of one.
    let x = find(&open, o2, &["DeclareClass", "o2#X"]);
    let p = move_preview(&open, &[x], o);
    assert!(
        p.checks
            .iter()
            .any(|c| c.blocker && c.message.english().contains("read-only")),
        "{p:?}"
    );
    let result = open.core.move_axioms(&[x], o, false, revision(&open));
    assert!(matches!(result, Err(ApiError::Invalid(_))), "{result:?}");
}

#[test]
fn entity_filter_by_kind() {
    let open = open(&[("o.ttl", O_TTL)]);
    let all = open
        .core
        .entity_filter_in(&api::view::EntityScope::default(), "", 100, None)
        .unwrap_or_else(|e| panic!("{e}"));
    let classes = open
        .core
        .entity_filter_in(
            &api::view::EntityScope::default(),
            "",
            100,
            Some(EntityKindDto::Class),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(all.total > classes.total, "{all:?} {classes:?}");
    assert_eq!(classes.total, 3);
    assert!(classes.nodes.iter().all(|n| n.kind == EntityKindDto::Class));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// Moving any subset of o's components to o2 and undoing it gives the state before.
    #[test]
    fn move_then_undo_restores(mask in 1u32..64, add_imports: bool) {
        let open = open(&[("o.ttl", O_TTL), ("o2.ttl", O2_TTL)]);
        let o = doc(&open, "o.ttl");
        let o2 = doc(&open, "o2.ttl");
        let snapshot = open.core.snapshots().latest();
        let ids: Vec<AxiomIdDto> = snapshot
            .document(o)
            .map(|d| {
                d.store()
                    .iter()
                    .filter(|(_, comp)| !format!("{comp:?}").contains("OntologyID"))
                    .map(|(key, _)| AxiomIdDto::from(model::AxiomId { doc: o, key }))
                    .collect()
            })
            .unwrap_or_default();
        let chosen: Vec<AxiomIdDto> = ids
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << (i % 6)) != 0)
            .map(|(_, id)| *id)
            .collect();
        prop_assume!(!chosen.is_empty());
        let before = fingerprint(&open);
        open.core
            .move_axioms(&chosen, o2, add_imports, revision(&open))
            .unwrap_or_else(|e| panic!("{e}"));
        prop_assert_ne!(&fingerprint(&open), &before);
        open.core.undo().unwrap_or_else(|e| panic!("{e}"));
        prop_assert_eq!(fingerprint(&open), before);
    }
}

fn reparent(
    open: &Open,
    child: &str,
    from: Option<&str>,
    to: Option<&str>,
    copy: bool,
) -> Result<api::dto::AppliedDto, ApiError> {
    open.core.reparent(
        &[ReparentDto {
            kind: EntityKindDto::Class,
            child: format!("{O}{child}"),
            from: from.map(|f| format!("{O}{f}")),
        }],
        to.map(|t| format!("{O}{t}")).as_deref(),
        copy,
        revision(open),
    )
}

#[test]
fn reparent_replaces_in_place() {
    let open = open(&[("o.ttl", O_TTL)]);
    let o = doc(&open, "o.ttl");
    let before = find(&open, o, &["SubClassOf", "o#A", "o#B"]);
    undoable(&open, "reparent", |open| {
        let applied =
            reparent(open, "A", Some("B"), Some("C"), false).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            applied.label.map(|l| l.english()).as_deref(),
            Some("Move <http://example.org/o#A> under <http://example.org/o#C>")
        );
        // The same component, now to C: it keeps its id and place.
        let after = find(open, o, &["SubClassOf", "o#A", "o#C"]);
        assert_eq!(after, before);
        assert!(
            !keys(open, o)
                .iter()
                .any(|k| k.contains("o#A") && k.contains("o#B") && k.contains("SubClassOf"))
        );
    });
}

/// A class selected at both of its places in the tree goes below the new parent once and leaves both old ones; at two
/// places below one parent it moves once.
#[test]
fn reparent_of_a_class_with_two_parents_adds_one_axiom() {
    let two = format!("{O_TTL}:D a owl:Class .\n:A rdfs:subClassOf :C .\n");
    let open = open(&[("o.ttl", &two)]);
    let o = doc(&open, "o.ttl");
    set_current(&open, Some(o));
    let places = |from: [&str; 2]| {
        from.map(|from| ReparentDto {
            kind: EntityKindDto::Class,
            child: format!("{O}A"),
            from: Some(format!("{O}{from}")),
        })
    };
    let above = |open: &Open| {
        keys(open, o)
            .iter()
            .filter(|k| k.contains("SubClassOf") && k.contains("o#A"))
            .count()
    };
    let to = format!("{O}D");
    for copy in [true, false] {
        undoable(&open, "reparent both", |open| {
            let applied = open
                .core
                .reparent(&places(["B", "C"]), Some(&to), copy, revision(open))
                .unwrap_or_else(|e| panic!("copy {copy}: {e}"));
            let done = if copy {
                "Add <http://example.org/o#A> under <http://example.org/o#D>"
            } else {
                "Move <http://example.org/o#A> under <http://example.org/o#D>"
            };
            assert_eq!(applied.label.map(|l| l.english()).as_deref(), Some(done));
            find(open, o, &["SubClassOf", "o#A", "o#D"]);
            assert_eq!(above(open), if copy { 3 } else { 1 });
        });
        open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    }
    undoable(&open, "one place shown twice", |open| {
        open.core
            .reparent(&places(["B", "B"]), Some(&to), false, revision(open))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(above(open), 2);
    });
}

/// Moved from two places, an entity keeps the annotations of both axioms, and each ontology keeps its axiom.
#[test]
fn reparent_of_a_class_with_two_parents_keeps_what_the_axioms_say() {
    let noted = |parent: &str, note: &str| {
        format!(
            "[] a owl:Axiom ; owl:annotatedSource :A ; owl:annotatedProperty rdfs:subClassOf ; \
             owl:annotatedTarget :{parent} ; rdfs:comment \"{note}\" .\n"
        )
    };
    let one = format!(
        "{O_TTL}:D a owl:Class .\n:A rdfs:subClassOf :C .\n{}{}",
        noted("B", "first"),
        noted("C", "second")
    );
    let other = format!(
        "{}:A rdfs:subClassOf :Z .\n:Z a owl:Class .\n",
        O_TTL
            .replace("example.org/o>", "example.org/other>")
            .replace(":A rdfs:subClassOf :B .\n", "")
    );
    let open = open(&[("o.ttl", &one), ("other.ttl", &other)]);
    let [o, other] = ["o.ttl", "other.ttl"].map(|file| doc(&open, file));
    set_current(&open, Some(o));
    let places = ["B", "C", "Z"].map(|from| ReparentDto {
        kind: EntityKindDto::Class,
        child: format!("{O}A"),
        from: Some(format!("{O}{from}")),
    });
    undoable(&open, "reparent", |open| {
        open.core
            .reparent(&places, Some(&format!("{O}D")), false, revision(open))
            .unwrap_or_else(|e| panic!("{e}"));
        for (doc, note) in [(o, "first"), (o, "second"), (other, "SubClassOf")] {
            find(open, doc, &["SubClassOf", "o#A", "o#D", note]);
        }
    });
}

/// Moving a class whose old axiom stands in two ontologies, or with other annotations, moves each: none loses what it
/// says, also where the class is below the new parent already.
#[test]
fn reparent_keeps_what_each_axiom_to_the_old_parent_says() {
    let noted = |parent: &str, notes: &[&str]| {
        notes
            .iter()
            .map(|note| {
                format!(
                    "[] a owl:Axiom ; owl:annotatedSource :A ; owl:annotatedProperty rdfs:subClassOf ; \
                     owl:annotatedTarget :{parent} ; rdfs:comment \"{note}\" .\n"
                )
            })
            .collect::<String>()
    };
    let one = format!("{O_TTL}{}", noted("B", &["first"]));
    let other = format!(
        "{}{}",
        O_TTL.replace("example.org/o>", "example.org/other>"),
        noted("B", &["second", "third"])
    );
    for below_already in ["", ":A rdfs:subClassOf :C .\n"] {
        let open = open(&[
            ("o.ttl", &format!("{one}{below_already}")),
            ("other.ttl", &other),
        ]);
        let [o, other] = ["o.ttl", "other.ttl"].map(|file| doc(&open, file));
        undoable(&open, "reparent", |open| {
            reparent(open, "A", Some("B"), Some("C"), false).unwrap_or_else(|e| panic!("{e}"));
            for (doc, note) in [(o, "first"), (other, "second"), (other, "third")] {
                find(open, doc, &["SubClassOf", "o#A", "o#C", note]);
            }
            for doc in [o, other] {
                let old = |k: &&String| {
                    k.contains("SubClassOf") && k.contains("o#A") && k.contains("o#B")
                };
                assert_eq!(keys(open, doc).iter().filter(old).count(), 0);
            }
        });
    }
}

/// Moved from two places, one axiom with annotations and one without, the one that says more stays, whichever place
/// comes first.
#[test]
fn reparent_of_a_class_with_two_parents_keeps_the_axiom_that_says_more() {
    for order in [["B", "C"], ["C", "B"]] {
        let open = open(&[(
            "o.ttl",
            &format!(
                "{O_TTL}:D a owl:Class .\n:A rdfs:subClassOf :C .\n[] a owl:Axiom ; owl:annotatedSource :A ; \
             owl:annotatedProperty rdfs:subClassOf ; owl:annotatedTarget :C ; rdfs:comment \"noted\" .\n"
            ),
        )]);
        let o = doc(&open, "o.ttl");
        undoable(&open, "reparent", |open| {
            let places = order.map(|from| ReparentDto {
                kind: EntityKindDto::Class,
                child: format!("{O}A"),
                from: Some(format!("{O}{from}")),
            });
            open.core
                .reparent(&places, Some(&format!("{O}D")), false, revision(open))
                .unwrap_or_else(|e| panic!("{e}"));
            find(open, o, &["SubClassOf", "o#A", "o#D", "noted"]);
            let above = |k: &&String| k.contains("SubClassOf") && k.contains("o#A");
            assert_eq!(keys(open, o).iter().filter(above).count(), 1);
        });
    }
}

/// An ontology that has the class below the old parent has it below the new one then, also where another ontology says
/// so already: the two may be used apart.
#[test]
fn reparent_keeps_the_class_below_a_parent_in_each_ontology() {
    let there = O_TTL.replace(":A rdfs:subClassOf :B .\n", ":A rdfs:subClassOf :C .\n");
    let other = O_TTL.replace("example.org/o>", "example.org/other>");
    let open = open(&[("o.ttl", &there), ("other.ttl", &other)]);
    let other = doc(&open, "other.ttl");
    reparent(&open, "A", Some("B"), Some("C"), false).unwrap_or_else(|e| panic!("{e}"));
    find(&open, other, &["SubClassOf", "o#A", "o#C"]);
}

/// An axiom without annotations says nothing more where the class is below the new parent already: it goes.
#[test]
fn reparent_below_a_parent_it_has_already_only_removes() {
    let open = open(&[("o.ttl", &format!("{O_TTL}:A rdfs:subClassOf :C .\n"))]);
    let o = doc(&open, "o.ttl");
    reparent(&open, "A", Some("B"), Some("C"), false).unwrap_or_else(|e| panic!("{e}"));
    let above = |k: &&String| k.contains("SubClassOf") && k.contains("o#A");
    assert_eq!(keys(&open, o).iter().filter(above).count(), 1);
}

#[test]
fn reparent_copy_adds() {
    let open = open(&[("o.ttl", O_TTL)]);
    let o = doc(&open, "o.ttl");
    set_current(&open, Some(o));
    undoable(&open, "copy", |open| {
        reparent(open, "A", Some("B"), Some("C"), true).unwrap_or_else(|e| panic!("{e}"));
        find(open, o, &["SubClassOf", "o#A", "o#B"]);
        find(open, o, &["SubClassOf", "o#A", "o#C"]);
    });
    // Twice is refused (redo left it there).
    let again = reparent(&open, "A", Some("B"), Some("C"), true);
    assert!(matches!(again, Err(ApiError::Invalid(_))), "{again:?}");
}

#[test]
fn reparent_to_root_removes() {
    let open = open(&[("o.ttl", O_TTL)]);
    let o = doc(&open, "o.ttl");
    undoable(&open, "to root", |open| {
        let applied = reparent(open, "A", Some("B"), None, false).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            applied.label.map(|l| l.english()).as_deref(),
            Some("Move <http://example.org/o#A> to the Top Level")
        );
        assert!(
            !keys(open, o)
                .iter()
                .any(|k| k.contains("SubClassOf") && k.contains("o#A"))
        );
    });
    // From the top level: added to the current ontology.
    set_current(&open, Some(o));
    undoable(&open, "from root", |open| {
        // A is on the top level now (redo above); C is below B and would make a cycle.
        reparent(open, "B", None, Some("A"), false).unwrap_or_else(|e| panic!("{e}"));
        find(open, o, &["SubClassOf", "o#B", "o#A"]);
    });
}

#[test]
fn reparent_cycle_is_refused() {
    let open = open(&[("o.ttl", O_TTL)]);
    // B under its child A.
    let result = reparent(&open, "B", None, Some("A"), false);
    assert!(matches!(result, Err(ApiError::Invalid(_))), "{result:?}");
    let result = reparent(&open, "A", Some("B"), Some("A"), false);
    assert!(matches!(result, Err(ApiError::Invalid(_))), "{result:?}");
    // Below a parent it has only through an equivalence: no axiom to replace.
    let result = reparent(&open, "A", Some("C"), Some("B"), false);
    assert!(matches!(result, Err(ApiError::Invalid(_))), "{result:?}");
}

#[test]
fn delete_entities_removes_every_mention() {
    let open = open(&[("o.ttl", O_TTL)]);
    let o = doc(&open, "o.ttl");
    let iris = vec![format!("{O}B")];
    let p = open
        .core
        .preview_delete_entities(&iris)
        .unwrap_or_else(|e| panic!("{e}"));
    // The declaration and both SubClassOf axioms.
    assert_eq!(p.removed.len(), 3, "{p:?}");
    assert_eq!(p.per_document.len(), 1);
    undoable(&open, "delete", |open| {
        let applied = open
            .core
            .delete_entities(&iris, revision(open))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            applied.label.map(|l| l.english()).as_deref(),
            Some("Delete Class <http://example.org/o#B>")
        );
        assert!(!keys(open, o).iter().any(|k| k.contains("o#B")));
        find(open, o, &["DeclareClass", "o#A"]);
    });
    let two = vec![format!("{O}A"), format!("{O}C")];
    let applied = open
        .core
        .delete_entities(&two, revision(&open))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        applied.label.map(|l| l.english()).as_deref(),
        Some("Delete 2 Entities")
    );
}

#[test]
fn delete_entities_read_only_warns() {
    let project = folder();
    fs::write(project.path.join("o.ttl"), O_TTL).unwrap_or_else(|e| panic!("{e}"));
    let o2 = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n<http://example.org/o2> a owl:Ontology .\n<http://example.org/o#A> rdfs:subClassOf <http://example.org/o#B> .\n";
    fs::write(project.path.join("o2.ttl"), o2).unwrap_or_else(|e| panic!("{e}"));
    let path = project.path.join("o2.ttl");
    let mut permissions = fs::metadata(&path)
        .unwrap_or_else(|e| panic!("{e}"))
        .permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap_or_else(|e| panic!("{e}"));
    let open = open_folder(project);
    let p = open
        .core
        .preview_delete_entities(&[format!("{O}B")])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(p.removed.len(), 3, "{p:?}");
    assert!(
        p.checks
            .iter()
            .any(|c| !c.blocker && c.message.english().contains("read-only")),
        "{p:?}"
    );
}

#[test]
fn new_entity_into_a_chosen_ontology() {
    let open = open(&[("o.ttl", O_TTL), ("o2.ttl", O2_TTL)]);
    let o = doc(&open, "o.ttl");
    let o2 = doc(&open, "o2.ttl");
    set_current(&open, Some(o));
    let request = NewEntityDto {
        kind: EntityKindDto::Class,
        name: "drill".to_owned(),
        iri: None,
        parent: None,
        doc: Some(o2.into()),
        created: None,
    };
    let p = open
        .core
        .preview_new_entity(&request)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(p.doc, Some(o2.into()));
    // The namespace of the chosen ontology.
    assert_eq!(p.iri.as_deref(), Some("http://example.org/o2#Drill"));
    create(&open, &request, revision(&open)).unwrap_or_else(|e| panic!("{e}"));
    assert!(keys(&open, o2).iter().any(|k| k.contains("o2#Drill")));
    assert!(!keys(&open, o).iter().any(|k| k.contains("Drill")));
}

#[test]
fn namespace_default_and_per_ontology() {
    // A default for all (a prefix of o), o2 keeps its own, a fixed IRI for o3.
    let o3 = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://example.org/o3> a owl:Ontology .\n";
    let open = open(&[
        ("o.ttl", O_TTL),
        ("o2.ttl", O2_TTL),
        ("o3.ttl", o3),
        (
            ".noesis/settings.toml",
            "[new_entities]\nnamespace = \":\"\n\n[new_entities.namespaces]\no2 = \"ontology\"\n\"http://example.org/o3\" = \"http://fixed.org/ns#\"\n",
        ),
    ]);
    let ask = |file: &str| {
        let p = open
            .core
            .preview_new_entity(&NewEntityDto {
                kind: EntityKindDto::Class,
                name: "drill".to_owned(),
                iri: None,
                parent: None,
                doc: Some(doc(&open, file).into()),
                created: None,
            })
            .unwrap_or_else(|e| panic!("{e}"));
        p.iri.unwrap_or_default()
    };
    // `:` is the default prefix of o; o3 has none and takes it from o.
    assert_eq!(ask("o.ttl"), "http://example.org/o#Drill");
    assert_eq!(ask("o2.ttl"), "http://example.org/o2#Drill");
    assert_eq!(ask("o3.ttl"), "http://fixed.org/ns#Drill");
}

#[test]
fn refactor_on_closed_document_reports_not_loaded() {
    let open = open(&[("o.ttl", O_TTL)]);
    let gone = DocId::from_raw(u32::MAX);
    let not_loaded = |error: ApiError| {
        assert!(
            matches!(error, ApiError::UnknownDocument(doc) if doc == gone),
            "{error:?}"
        );
        assert_eq!(
            api::dto::ErrorDto::from(&error).code,
            api::dto::ErrorCode::NotLoaded
        );
    };
    let new_entity = NewEntityDto {
        kind: EntityKindDto::Class,
        name: "Gone".to_owned(),
        iri: None,
        parent: None,
        doc: Some(gone.into()),
        created: None,
    };
    not_loaded(
        open.core
            .preview_new_entity(&new_entity)
            .expect_err("new entity"),
    );
    not_loaded(
        open.core
            .declare_entity("http://example.org/o#A", gone, revision(&open))
            .expect_err("declare"),
    );
    not_loaded(open.core.preview_move(&[], gone).expect_err("move"));
    not_loaded(open.core.make_local_copy(gone).expect_err("local copy"));
}
