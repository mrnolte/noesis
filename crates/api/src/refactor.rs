//! Plans entity creation, declaration, deletion, hierarchy changes and moves between ontologies.
//! Previews report blockers and warnings; execution replans against the current snapshot and produces one transaction.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use commands::{Command, Transaction, ViolationKind};
use model::annotation::{self as ann, ValueType};
use model::hierarchy::{declaration, sub_entity_of};
use model::names::{is_acronym, words};
use model::vocab::{DCTERMS_CREATED, DCTERMS_CREATOR, RDFS_LABEL};
use model::wellformed::{Malformed, is_absolute_iri, is_full_iri};
use model::{AxiomId, Comp, DocId, Document, EntityKind, Snapshot, component_iris, tokens};
use serde::{Deserialize, Serialize};
use settings::{Choice, Collision};
use specta::Type;
use syntax::Sources;

use crate::dto::{AxiomIdDto, DocIdDto, RevisionDto};
use crate::error::ApiError;
use crate::message::{Message, kind_case, msg};
use crate::new_entity::{NoNumber, Numbering};
use crate::project::ProjectState;
use crate::view::{EntityKindDto, Imports, TokenDto, document_name, token_dtos};

/// A preview finding: blockers prevent execution; warnings do not. The UI tells findings apart by `code`; `message`
/// is only for the user to read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Check {
    /// What kind of finding it is.
    pub code: CheckCode,
    /// Whether it blocks.
    pub blocker: bool,
    /// What is wrong, in one sentence.
    pub message: Message,
}

/// What kind of finding a [`Check`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum CheckCode {
    /// No name was entered yet.
    NameMissing,
    /// The name cannot be a file name.
    NameInvalid,
    /// The place is not in the project.
    OutsideProject,
    /// It exists already.
    Exists,
    /// It is gone.
    Gone,
    /// An IRI is not absolute.
    IriInvalid,
    /// No IRI can be made: the ontology has no IRI and no default prefix.
    NoNamespace,
    /// There is no current ontology to put it in.
    NoCurrentOntology,
    /// The ontology or document is read-only.
    ReadOnly,
    /// The ontology IRI belongs to its document.
    OntologyIri,
    /// The change does nothing.
    NothingToDo,
    /// Too large to keep for undo.
    TooLarge,
    /// Holds what cannot be kept for undo as it is: a link, or a name that is not UTF-8.
    CannotKeep,
    /// The settings for new entities do not apply.
    Settings,
    /// The IRI names an entity of another kind (punning).
    Punning,
    /// An import it adds closes a cycle.
    ImportCycle,
    /// An ontology it needs cannot be imported.
    NotImportable,
    /// The change breaks a rule of the model.
    Violation,
}

impl Check {
    pub(crate) fn blocker(code: CheckCode, message: Message) -> Check {
        Check {
            code,
            blocker: true,
            message,
        }
    }

    pub(crate) fn warning(code: CheckCode, message: Message) -> Check {
        Check {
            code,
            blocker: false,
            message,
        }
    }
}

/// Input to the New Entity preview and transaction planner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct NewEntityDto {
    /// Its kind.
    pub kind: EntityKindDto,
    /// The name as typed: the IRI fragment comes from it, and the label.
    pub name: String,
    /// The IRI the user wrote in place of the generated one, if any: absolute, or a prefixed name with a prefix of
    /// the target ontology.
    pub iri: Option<String>,
    /// The entity it goes below, from the context the dialog was opened in (same kind).
    pub parent: Option<String>,
    /// The ontology it goes to; `None` for the one the settings name for the kind, else the current one.
    #[serde(default)]
    pub doc: Option<DocIdDto>,
    /// When it is made, as the preview gave it; `None` for now.
    #[serde(default)]
    pub created: Option<String>,
}

/// What a new entity would be.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct NewEntityPreview {
    /// The revision it was planned on.
    pub revision: RevisionDto,
    /// The ontology it goes to: the chosen one, else that of the settings for the kind, else the current one.
    pub doc: Option<DocIdDto>,
    /// The IRI the settings make of the name, if they make one.
    pub generated: Option<String>,
    /// The generated IRI as the dialog shows it: a prefixed name where the settings want one and a prefix fits,
    /// else in full.
    pub generated_shown: Option<String>,
    /// The IRI it gets: the edited one, else the generated one.
    pub iri: Option<String>,
    /// The components it would add, as the rows show them.
    pub axioms: Vec<Vec<TokenDto>>,
    /// When it is made, if that is added: goes along with the request to make it, so that what was shown is written.
    pub created: Option<String>,
    /// What blocks it or should be known.
    pub checks: Vec<Check>,
    /// What the preview shows, as a key: [`Core::new_entity`](crate::Core::new_entity) makes the entity only while
    /// the request still means this, whatever changed it (the model, the project's or the user's settings).
    pub key: String,
}

/// A new entity that was made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct NewEntityApplied {
    /// The transaction.
    pub applied: crate::dto::AppliedDto,
    /// Its IRI.
    pub iri: String,
}

pub use settings::{LabelCase, NameCase, Separator};

/// Naming and display rules from the project settings `[new_entities]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewEntityRules {
    /// Whether the name becomes an `rdfs:label`.
    pub label: bool,
    /// The language of the label; `None` for the first content language of the project.
    pub label_language: Option<String>,
    /// Whether `dcterms:creator` is added.
    pub creator: bool,
    /// The IRI of the user, who is the creator.
    pub creator_iri: Option<String>,
    /// Whether `dcterms:created` is added.
    pub created: bool,
    /// How the words join in the fragment.
    pub separator: Separator,
    /// How new entities are numbered; `None` if their IRIs come from their names.
    pub numbering: Option<Numbering>,
    /// How names begin in the fragment, by the name of the kind.
    pub name_case: Vec<(String, String)>,
    /// The ontologies entities go to, by the name of the kind; the ontology by a key as in `namespaces`.
    pub targets: Vec<(String, String)>,
    /// What to do when the IRI is taken.
    pub collision: Collision,
    /// How the label is written.
    pub label_case: LabelCase,
    /// Whether the dialog shows IRIs as prefixed names where it can.
    pub prefixed: bool,
    /// Where IRIs begin unless `namespaces` says otherwise: `ontology` (the target's own namespace), an IRI, or a
    /// prefixed name like `SOMA:`.
    pub namespace: String,
    /// The namespace per ontology: key ontology IRI, file name or name without extension.
    pub namespaces: Vec<(String, String)>,
}

impl Default for NewEntityRules {
    /// The rules without settings.
    fn default() -> NewEntityRules {
        NewEntityRules::from_settings(&settings::Settings::default())
    }
}

impl NewEntityRules {
    /// The rules `settings` give.
    pub(crate) fn from_settings(settings: &settings::Settings) -> NewEntityRules {
        use settings::options::{
            NEW_ENTITIES_COLLISION, NEW_ENTITIES_CREATED, NEW_ENTITIES_CREATOR,
            NEW_ENTITIES_CREATOR_IRI, NEW_ENTITIES_IRI_DISPLAY, NEW_ENTITIES_LABEL,
            NEW_ENTITIES_LABEL_CASE, NEW_ENTITIES_LABEL_LANGUAGE, NEW_ENTITIES_NAME_CASE,
            NEW_ENTITIES_NAMESPACE, NEW_ENTITIES_NAMESPACES, NEW_ENTITIES_SEPARATOR,
            NEW_ENTITIES_TARGETS,
        };
        NewEntityRules {
            separator: settings.get(&NEW_ENTITIES_SEPARATOR),
            numbering: Numbering::from_settings(settings),
            name_case: settings.get(&NEW_ENTITIES_NAME_CASE),
            targets: settings.get(&NEW_ENTITIES_TARGETS),
            collision: settings.get(&NEW_ENTITIES_COLLISION),
            label_case: settings.get(&NEW_ENTITIES_LABEL_CASE),
            prefixed: settings.get(&NEW_ENTITIES_IRI_DISPLAY) == settings::IriDisplay::Prefixed,
            namespace: settings.get(&NEW_ENTITIES_NAMESPACE),
            namespaces: settings.get(&NEW_ENTITIES_NAMESPACES),
            label: settings.get(&NEW_ENTITIES_LABEL),
            // What does not fit counts in the files all the same; the settings report it, no entity gets it.
            label_language: settings
                .get(&NEW_ENTITIES_LABEL_LANGUAGE)
                .filter(|tag| ann::is_language_tag(tag)),
            creator: settings.get(&NEW_ENTITIES_CREATOR),
            creator_iri: settings
                .get(&NEW_ENTITIES_CREATOR_IRI)
                .filter(|iri| is_absolute_iri(iri)),
            created: settings.get(&NEW_ENTITIES_CREATED),
        }
    }

    /// How the name of an entity of `kind` begins in its fragment.
    fn case_of(&self, kind: EntityKind) -> NameCase {
        crate::new_entity::for_kind(&self.name_case, kind)
            .and_then(NameCase::of_name)
            .unwrap_or_else(|| default_case(kind))
    }
}

/// How the name of an entity of `kind` begins in its fragment without a setting.
pub fn default_case(kind: EntityKind) -> NameCase {
    match kind {
        EntityKind::Class => NameCase::Upper,
        _ => NameCase::Lower,
    }
}

/// `word` with its first letter as `upper` says, the rest as it is.
fn with_first(word: &str, upper: bool) -> String {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out: String = if upper {
        first.to_uppercase().collect()
    } else {
        first.to_lowercase().collect()
    };
    out.push_str(chars.as_str());
    out
}

/// The IRI fragment of the name `name`: the first word begins as `case` says (small, an acronym is all small), every
/// further word with a capital; the rest of each word as typed. Joined as `separator` says.
pub fn fragment(case: NameCase, name: &str, separator: Separator) -> String {
    let parts: Vec<String> = words(name)
        .into_iter()
        .enumerate()
        .map(|(index, word)| {
            let case = if index > 0 { NameCase::Upper } else { case };
            match case {
                NameCase::Upper => with_first(word, true),
                NameCase::Lower if is_acronym(word) => word.to_lowercase(),
                NameCase::Lower => with_first(word, false),
                NameCase::AsTyped => word.to_owned(),
            }
        })
        .collect();
    match separator {
        Separator::Camel => parts.concat(),
        Separator::Underscore => parts.join("_"),
    }
}

/// The label of the name `name`.
pub fn label(name: &str, case: LabelCase) -> String {
    let words = words(name);
    match case {
        LabelCase::AsTyped => name.trim().to_owned(),
        LabelCase::Title => words
            .iter()
            .map(|w| with_first(w, true))
            .collect::<Vec<_>>()
            .join(" "),
        LabelCase::Lower => words
            .iter()
            .map(|w| {
                if is_acronym(w) {
                    (*w).to_owned()
                } else {
                    w.to_lowercase()
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// `iri` as a prefixed name with a prefix of `document` (the default one as `:Name`), else in full.
fn shown_iri(iri: &str, document: &Document) -> String {
    let short = tokens::short_name(iri, document.prefixes());
    if short.starts_with('<') {
        iri.to_owned()
    } else if short.contains(':') {
        short
    } else {
        format!(":{short}")
    }
}

/// What a namespace in the settings means.
enum NamespaceText<'a> {
    /// `ontology`: the target ontology's own.
    Ontology,
    /// This one.
    Iri(&'a str),
    /// That of this prefix, given with or without `:`.
    Prefix(&'a str),
}

impl NamespaceText<'_> {
    fn of(text: &str) -> NamespaceText<'_> {
        if text == "ontology" {
            NamespaceText::Ontology
        } else if is_full_iri(text) {
            NamespaceText::Iri(text)
        } else {
            NamespaceText::Prefix(text.strip_suffix(':').unwrap_or(text))
        }
    }
}

/// Whether `text` can say in the settings where the IRIs of new entities begin, as far as its form goes: whether
/// anybody declares its prefix shows with the documents.
pub(crate) fn is_namespace_text(text: &str) -> bool {
    match NamespaceText::of(text) {
        NamespaceText::Ontology => true,
        NamespaceText::Iri(iri) => is_absolute_iri(&format!("{iri}a")),
        NamespaceText::Prefix(prefix) => model::prefixes::is_prefix_name(prefix),
    }
}

/// Whether the settings mean `document` by `key`: its ontology IRI, file name or name without extension.
fn is_named(document: &Document, key: &str) -> bool {
    let file = document.path().file_name().unwrap_or_default();
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let mut ids = document.store().ontology_ids();
    key == file || key == stem || ids.any(|(_, id)| id.iri.as_deref() == Some(key))
}

/// Where the IRIs of new entities in `target` begin by the settings: the entry of `namespaces` for `target` if there
/// is one, else `namespace`. `ontology` is the target's own namespace ([`namespace`]); a prefix (`SOMA:`) is that of
/// the target, else of any loaded document. `Err` names a prefix nobody declares.
fn namespace_for(
    rules: &NewEntityRules,
    snapshot: &Snapshot,
    target: &Document,
) -> Result<Option<String>, Message> {
    let value = rules
        .namespaces
        .iter()
        .find(|(key, _)| is_named(target, key))
        .map_or(rules.namespace.as_str(), |(_, value)| value.as_str());
    let prefix = match NamespaceText::of(value) {
        NamespaceText::Ontology => return Ok(namespace(target)),
        NamespaceText::Iri(iri) => return Ok(Some(iri.to_owned())),
        NamespaceText::Prefix(prefix) => prefix,
    };
    std::iter::once(target)
        .chain(snapshot.documents().map(|d| &**d))
        .find_map(|d| d.prefixes().get(prefix).map(str::to_owned))
        .map(Some)
        .ok_or_else(|| {
            msg!(
                "check-settings-namespace",
                namespace = text(value.to_owned())
            )
        })
}

/// Where the IRIs of new entities of `document` begin: its default prefix, else its ontology IRI with `#`.
pub(crate) fn namespace(document: &Document) -> Option<String> {
    if let Some(ns) = document.prefixes().get("").filter(|ns| !ns.is_empty()) {
        return Some(ns.to_owned());
    }
    let iri = document
        .store()
        .ontology_ids()
        .find_map(|(_, id)| id.iri.as_ref().map(ToString::to_string))?;
    Some(if iri.ends_with('#') || iri.ends_with('/') {
        iri
    } else {
        format!("{iri}#")
    })
}

/// The kinds `iri` is declared as in the loaded documents, with the name of one document for each.
fn declared_kinds(snapshot: &Snapshot, iri: &str) -> BTreeMap<String, (EntityKind, String)> {
    let iri = model::iri(iri);
    let mut found = BTreeMap::new();
    for document in snapshot.documents() {
        for (kind, _) in document.store().declarations(&iri) {
            found
                .entry(format!("{kind:?}"))
                .or_insert_with(|| (kind, document_name(document)));
        }
    }
    found
}

/// `iri`, which is taken, with the smallest number from 2 that no loaded document mentions; after a digit it is set
/// apart.
fn with_free_number(snapshot: &Snapshot, iri: &str) -> String {
    let apart = if iri.ends_with(char::is_numeric) {
        "_"
    } else {
        ""
    };
    let mut number = 2_u64;
    loop {
        let numbered = format!("{iri}{apart}{number}");
        let as_iri = model::iri(&numbered);
        if !snapshot.documents().any(|d| d.store().mentions(&as_iri)) {
            return numbered;
        }
        number += 1;
    }
}

/// The components and checks of a new entity: the plan of [`preview_new_entity`] and [`plan_new_entity`].
struct Planned {
    preview: NewEntityPreview,
    components: Vec<model::Component>,
}

/// Adds the declarations of the annotation properties `used` that neither `target` nor its imports closure declares
/// to `components`: without them, some formats read the annotations back as something else. Tells where one is a
/// property of another kind there.
fn declare_used(
    imports: &Imports<'_>,
    snapshot: &Snapshot,
    target: &Document,
    used: &[&str],
    components: &mut Vec<model::Component>,
    checks: &mut Vec<Check>,
) {
    if used.is_empty() {
        return;
    }
    let closure = imports.closure(target.id());
    for property in used {
        let iri = model::iri(property);
        let mut kinds = BTreeMap::new();
        for document in closure.iter().filter_map(|doc| snapshot.document(*doc)) {
            for (kind, _) in document.store().declarations(&iri) {
                kinds.entry(kind).or_insert_with(|| document_name(document));
            }
        }
        let declares = declaration(EntityKind::AnnotationProperty, property);
        if kinds.contains_key(&EntityKind::AnnotationProperty) || components.contains(&declares) {
            continue;
        }
        components.push(declares);
        for kind in [EntityKind::ObjectProperty, EntityKind::DataProperty] {
            checks.extend(kinds.remove(&kind).map(|file| {
                Check::warning(
                    CheckCode::Punning,
                    msg!(
                        "check-punning",
                        entity = text(tokens::short_name(property, target.prefixes())),
                        file = text(file),
                        kind = case(kind_case(kind))
                    ),
                )
            }));
        }
    }
}

/// `named`: the label as it is, if it is not made from the name `request` gives the IRI.
fn plan(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    request: &NewEntityDto,
    named: Option<&str>,
    rules: &NewEntityRules,
) -> Result<Planned, ApiError> {
    let kind = EntityKind::from(request.kind);
    let created = match &request.created {
        Some(time) if !crate::new_entity::is_time(time) => {
            return Err(ApiError::Invalid(msg!(
                "error-no-time",
                time = text(time.clone())
            )));
        }
        Some(time) => time.clone(),
        None => crate::new_entity::now(),
    };
    let mut checks = Vec::new();
    let target = match request.doc {
        Some(doc) => Some(
            snapshot
                .document(doc.into())
                .ok_or(ApiError::UnknownDocument(doc.into()))?,
        ),
        None => match crate::new_entity::for_kind(&rules.targets, kind) {
            Some(name) => {
                let mut found = snapshot.documents().filter(|d| is_named(d, name));
                let only = found.next().filter(|_| found.next().is_none());
                if only.is_none() {
                    checks.push(Check::blocker(
                        CheckCode::Settings,
                        msg!("check-target-unclear", name = text(name.to_owned())),
                    ));
                }
                only
            }
            None => {
                let current = snapshot
                    .current_ontology()
                    .and_then(|doc| snapshot.document(doc));
                if current.is_none() {
                    checks.push(Check::blocker(
                        CheckCode::NoCurrentOntology,
                        msg!("check-no-current-ontology"),
                    ));
                }
                current
            }
        },
    };
    let mut preview = NewEntityPreview {
        revision: snapshot.revision().into(),
        doc: target.map(|d| d.id().into()),
        generated: None,
        generated_shown: None,
        iri: None,
        axioms: Vec::new(),
        created: rules.created.then(|| created.clone()),
        checks: Vec::new(),
        key: String::new(),
    };
    let Some(target) = target else {
        preview.checks = checks;
        return Ok(Planned {
            preview,
            components: Vec::new(),
        });
    };
    if target.check_editable().is_err() {
        checks.push(Check::blocker(
            CheckCode::ReadOnly,
            msg!("check-read-only", file = text(document_name(target))),
        ));
    }
    let typed_text = request
        .iri
        .as_deref()
        .map(str::trim)
        .filter(|iri| !iri.is_empty());
    let typed = typed_text.is_some();
    let name = request.name.trim();
    let fragment = fragment(rules.case_of(kind), name, rules.separator);
    let namespace = match namespace_for(rules, snapshot, target) {
        Ok(ns) => ns,
        Err(message) => {
            checks.push(Check::warning(CheckCode::Settings, message));
            namespace(target)
        }
    };
    let mut unnumbered = false;
    let mut generated = match (&rules.numbering, &namespace) {
        (Some(numbering), Some(ns)) => {
            let iris = snapshot.documents().flat_map(|d| d.store().iris());
            match numbering.next_id(|key| is_named(target, key), ns, iris.map(AsRef::as_ref)) {
                Ok(id) => Some(format!("{ns}{id}")),
                Err(why) => {
                    unnumbered = true;
                    if !typed {
                        checks.push(Check::blocker(
                            CheckCode::Settings,
                            no_number(why, document_name(target)),
                        ));
                    }
                    None
                }
            }
        }
        (None, Some(ns)) => Some(format!("{ns}{fragment}")),
        (_, None) => None,
    };
    if rules.numbering.is_none()
        && rules.collision == Collision::Number
        && !name.is_empty()
        && let Some(taken) = &generated
        && let Some((_, document)) = declared_kinds(snapshot, taken)
            .into_values()
            .find(|(other, _)| *other == kind)
    {
        let free = with_free_number(snapshot, taken);
        if !typed {
            checks.push(Check::warning(
                CheckCode::Exists,
                msg!(
                    "check-entity-numbered",
                    entity = text(tokens::short_name(taken, target.prefixes())),
                    file = text(document),
                    new = text(tokens::short_name(&free, target.prefixes()))
                ),
            ));
        }
        generated = Some(free);
    }
    if generated.is_none() && request.iri.is_none() && !unnumbered {
        checks.push(Check::blocker(
            CheckCode::NoNamespace,
            msg!("check-no-namespace", file = text(document_name(target))),
        ));
    }
    if name.is_empty() {
        checks.push(Check::blocker(
            CheckCode::NameMissing,
            msg!("check-name-missing"),
        ));
    }
    // A typed IRI is read as a field reads one, so that the same text means the same entity in both; one that does
    // not read gives no IRI, not the generated one.
    let iri = match typed_text {
        Some(text) => {
            let read = crate::edit::iri_text(text, target.prefixes());
            if read.is_none() {
                checks.push(Check::blocker(
                    CheckCode::IriInvalid,
                    iri_blocker(true, None),
                ));
            }
            read
        }
        None => generated.clone(),
    };
    preview.generated_shown = generated.as_deref().map(|g| {
        if rules.prefixed {
            shown_iri(g, target)
        } else {
            g.to_owned()
        }
    });
    preview.generated = generated;
    preview.iri = iri.clone();
    let Some(iri) = iri else {
        preview.checks = checks;
        return Ok(Planned {
            preview,
            components: Vec::new(),
        });
    };
    for (other, document) in declared_kinds(snapshot, &iri).into_values() {
        if other == kind {
            checks.push(Check::blocker(
                CheckCode::Exists,
                msg!(
                    "check-entity-exists",
                    entity = text(tokens::short_name(&iri, target.prefixes())),
                    file = text(document)
                ),
            ));
        } else {
            checks.push(Check::warning(
                CheckCode::Punning,
                msg!(
                    "check-punning",
                    entity = text(tokens::short_name(&iri, target.prefixes())),
                    file = text(document),
                    kind = case(kind_case(other))
                ),
            ));
        }
    }
    // The target can state something about the IRI before it is declared: that is not added again.
    let stated = |component: &model::Component| {
        let mut equal = target.store().logically_equal(component);
        equal.next().is_some()
    };
    let mut components = vec![declaration(kind, &iri)];
    if rules.label && !name.is_empty() {
        let value_type = match label_language(state, rules) {
            Some(lang) => ValueType::Language(lang.to_owned()),
            None => ValueType::Plain,
        };
        let named = ann::build(
            RDFS_LABEL,
            &named.map_or_else(|| label(name, rules.label_case), str::to_owned),
            &value_type,
        );
        let named = read_in(target, ann::assertion(&iri, named));
        components.extend(Some(named).filter(|c| !stated(c)));
    }
    if !rules.label && rules.numbering.is_some() && !name.is_empty() {
        checks.push(Check::warning(CheckCode::Settings, msg!("check-name-lost")));
    }
    if rules.creator && rules.creator_iri.is_none() {
        checks.push(Check::warning(
            CheckCode::Settings,
            msg!("check-no-creator"),
        ));
    }
    let creator = rules.creator_iri.as_ref().filter(|_| rules.creator);
    let date = ValueType::Datatype(model::xsd!("dateTime").to_owned());
    let mut used = Vec::new();
    for (property, value, value_type) in [
        (DCTERMS_CREATOR, creator, &ValueType::Iri),
        (DCTERMS_CREATED, rules.created.then_some(&created), &date),
    ] {
        let Some(value) = value else {
            continue;
        };
        let said = ann::assertion(&iri, ann::build(property, value, value_type));
        if !stated(&said) {
            components.push(said);
            used.push(property);
        }
    }
    if let Some(parent) = request.parent.as_deref() {
        let parent_kinds = declared_kinds(snapshot, parent);
        if !parent_kinds.values().any(|(k, _)| *k == kind) {
            return Err(ApiError::Invalid(msg!(
                "error-parent-kind",
                parent = text(parent.to_owned()),
                kind = case(kind_case(kind))
            )));
        }
        components.extend(sub_entity_of(kind, &iri, parent).filter(|c| !stated(c)));
    }
    let imports = Imports::new(state, snapshot, sources);
    declare_used(
        &imports,
        snapshot,
        target,
        &used,
        &mut components,
        &mut checks,
    );
    // What applying checks before anything changes blocks here too.
    let draft = Transaction {
        label: commands::Label::default(),
        commands: add_commands(target.id(), &components),
        expected: snapshot.revision(),
    };
    for violation in commands::static_violations(&draft, snapshot, &BTreeSet::new()) {
        let (code, message) = match &violation.kind {
            ViolationKind::Malformed(Malformed::NotAbsoluteIri(bad)) if &**bad == iri.as_str() => (
                CheckCode::IriInvalid,
                iri_blocker(typed, namespace.as_deref()),
            ),
            other => (CheckCode::Violation, crate::refusal::violation(other)),
        };
        if !checks.iter().any(|c| c.blocker && c.message == message) {
            checks.push(Check::blocker(code, message));
        }
    }
    preview.axioms = components
        .iter()
        .map(|component| {
            let comp = ann::annotated(component.clone(), model::Annotations::new());
            token_dtos(tokens::component(&comp, target.prefixes()))
        })
        .collect();
    preview.checks = checks;
    Ok(Planned {
        preview,
        components,
    })
}

/// Why a new entity of the ontology in the file `file` gets no number.
fn no_number(why: NoNumber, file: String) -> Message {
    match why {
        NoNumber::NoFirstId => msg!("check-no-first-id", file = text(file)),
        NoNumber::UnreadRange => msg!("check-range-unread"),
        NoNumber::FullRange(range) => msg!("check-range-full", range = text(range)),
        NoNumber::UsedUp(last) => msg!("check-digits-used-up", last = text(last)),
    }
}

/// Why the IRI of a new entity is not an absolute IRI: the typed IRI, else the namespace (when any name would
/// fail with it) or the name.
fn iri_blocker(typed: bool, namespace: Option<&str>) -> Message {
    match namespace {
        _ if typed => msg!("check-iri-not-absolute"),
        Some(ns) if !is_absolute_iri(&format!("{ns}a")) => {
            msg!(
                "check-namespace-not-absolute",
                namespace = text(ns.to_owned())
            )
        }
        _ => msg!("check-name-characters"),
    }
}

/// `component` as `document` holds it once it is added.
fn read_in(document: &Document, component: model::Component) -> model::Component {
    let comp = ann::annotated(component, model::Annotations::new());
    model::reading::as_read(document.format(), &comp)
        .unwrap_or(comp)
        .component
}

/// The commands adding `components` to `doc`.
fn add_commands(doc: DocId, components: &[model::Component]) -> Vec<Command> {
    components
        .iter()
        .map(|component| Command::AddComponent {
            doc,
            component: ann::annotated(component.clone(), model::Annotations::new()).into(),
        })
        .collect()
}

/// What a new entity `request` would be on `snapshot`.
pub(crate) fn preview_new_entity(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    request: &NewEntityDto,
) -> Result<NewEntityPreview, ApiError> {
    let rules = state.new_entities();
    let mut preview = plan(state, snapshot, sources, request, None, &rules)?.preview;
    preview.key = new_entity_key(&preview);
    Ok(preview)
}

/// The key of a preview of a new entity: where it goes, its IRI, what it adds and what blocks it.
fn new_entity_key(preview: &NewEntityPreview) -> String {
    preview_key(&format!(
        "{:?}\n{:?}\n{:?}\n{:?}",
        preview.doc, preview.iri, preview.axioms, preview.checks
    ))
}

/// The key of a preview that means `shown`, all that carrying it out depends on: with another key, it would do
/// something else than the user saw.
pub(crate) fn preview_key(shown: &str) -> String {
    model::ContentHash::of(shown.as_bytes()).to_string()
}

/// What makes a new entity.
pub(crate) struct Made {
    pub(crate) doc: DocId,
    pub(crate) iri: String,
    pub(crate) commands: Vec<Command>,
    /// When it says it was made, if the settings have it say so.
    pub(crate) created: Option<String>,
    /// What the checks warn of.
    pub(crate) warnings: Vec<Message>,
}

impl Planned {
    /// What makes the entity; the message of the first check that blocks it as an error.
    fn made(self) -> Result<Made, ApiError> {
        let preview = self.preview;
        let mut warnings = Vec::new();
        for check in preview.checks {
            if check.blocker {
                return Err(ApiError::Invalid(check.message));
            }
            warnings.push(check.message);
        }
        let (Some(doc), Some(iri)) = (preview.doc, preview.iri) else {
            return Err(ApiError::Invalid(msg!("error-nothing-to-make")));
        };
        let doc = DocId::from(doc);
        Ok(Made {
            doc,
            iri,
            commands: add_commands(doc, &self.components),
            created: preview.created,
            warnings,
        })
    }
}

/// What makes the new entity `request` on `snapshot` as the settings say, as part of a larger step; an error if a check
/// blocks it. `named` is its label as it is, given the language that is written in, if it is not made from the name
/// `request` gives the IRI.
pub(crate) fn make(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    request: &NewEntityDto,
    named: impl FnOnce(Option<&str>) -> Option<String>,
) -> Result<Made, ApiError> {
    let rules = state.new_entities();
    let named = named(label_language(state, &rules));
    plan(state, snapshot, sources, request, named.as_deref(), &rules)?.made()
}

/// The language the label of a new entity is written in; `None`: without one.
fn label_language<'a>(state: &'a ProjectState, rules: &'a NewEntityRules) -> Option<&'a str> {
    let language = rules.label_language.as_ref();
    language
        .or(state.project_languages.first())
        .map(String::as_str)
}

/// The transaction of a new entity and its IRI; an error if a check blocks it, and [`ApiError::PreviewChanged`] if
/// the request no longer means the preview `key` the user saw.
pub(crate) fn plan_new_entity(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    request: &NewEntityDto,
    expected: RevisionDto,
    key: &str,
) -> Result<(Transaction, String), ApiError> {
    let rules = state.new_entities();
    let planned = plan(state, snapshot, sources, request, None, &rules)?;
    if new_entity_key(&planned.preview) != key {
        return Err(ApiError::PreviewChanged);
    }
    let Made {
        doc, iri, commands, ..
    } = planned.made()?;
    let short = snapshot
        .document(doc)
        .map(|d| tokens::short_name(&iri, d.prefixes()))
        .unwrap_or_else(|| iri.clone());
    let kind = EntityKind::from(request.kind);
    Ok((
        Transaction {
            label: msg!(
                "undo-new-entity",
                entity = text(short),
                kind = case(kind_case(kind))
            )
            .into(),
            commands,
            expected: expected.into(),
        },
        iri,
    ))
}

/// The transaction that declares the entity `iri` in the editable document `doc`: one
/// declaration for each kind it is declared as anywhere that `doc` lacks.
pub(crate) fn plan_declare(
    snapshot: &Snapshot,
    iri: &str,
    doc: DocId,
    expected: RevisionDto,
) -> Result<Transaction, ApiError> {
    let target = snapshot
        .document(doc)
        .ok_or(ApiError::UnknownDocument(doc))?;
    if !target.editable().is_editable() {
        return Err(ApiError::Invalid(msg!("error-ontology-not-editable")));
    }
    let entity = model::iri(iri);
    let mut kinds: Vec<EntityKind> = snapshot
        .documents()
        .flat_map(|d| d.store().declarations(&entity).map(|(kind, _)| kind))
        .collect();
    kinds.sort();
    kinds.dedup();
    if kinds.is_empty() {
        return Err(ApiError::UnknownEntity(iri.to_owned()));
    }
    let present: Vec<EntityKind> = target
        .store()
        .declarations(&entity)
        .map(|(kind, _)| kind)
        .collect();
    let commands: Vec<Command> = kinds
        .into_iter()
        .filter(|kind| !present.contains(kind))
        .map(|kind| Command::AddComponent {
            doc,
            component: ann::annotated(declaration(kind, iri), model::Annotations::new()).into(),
        })
        .collect();
    if commands.is_empty() {
        return Err(ApiError::Invalid(msg!("error-declared-already")));
    }
    Ok(Transaction {
        label: msg!(
            "undo-declare",
            entity = text(tokens::short_name(iri, target.prefixes())),
            file = text(document_name(target))
        )
        .into(),
        commands,
        expected: expected.into(),
    })
}

/// An import suggested for a move: the target imports the source ontology.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ImportSuggestion {
    /// The document the moved axioms come from.
    pub from: DocIdDto,
    /// Its ontology IRI, which the target would import.
    pub iri: String,
    /// Its name.
    pub name: String,
    /// Whether the import closes a cycle: `from` already imports the target.
    pub cycle: bool,
}

/// What moving axioms would do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct MovePreview {
    /// The revision it was planned on.
    pub revision: RevisionDto,
    /// The axioms that move.
    pub moved: Vec<AxiomIdDto>,
    /// The axioms the target has already, or gets from another of the documents: removed from their document instead.
    pub removed: Vec<AxiomIdDto>,
    /// The axioms that are in the target already and stay as they are.
    pub unchanged: Vec<AxiomIdDto>,
    /// The axioms as the rows show them, moved first, then removed.
    pub axioms: Vec<Vec<TokenDto>>,
    /// The imports the target would need for the entities the axioms use.
    pub imports: Vec<ImportSuggestion>,
    /// What blocks it or should be known.
    pub checks: Vec<Check>,
}

struct MovePlan {
    preview: MovePreview,
    target: DocId,
}

fn plan_move_of(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    ids: &[AxiomIdDto],
    to: DocId,
) -> Result<MovePlan, ApiError> {
    let target = snapshot.document(to).ok_or(ApiError::UnknownDocument(to))?;
    let mut checks = Vec::new();
    if target.check_editable().is_err() {
        checks.push(Check::blocker(
            CheckCode::ReadOnly,
            msg!("check-read-only", file = text(document_name(target))),
        ));
    }
    let mut moved = Vec::new();
    let mut removed = Vec::new();
    let mut unchanged = Vec::new();
    let mut axioms = Vec::new();
    let mut read_only = BTreeSet::new();
    // The entities each source document's axioms use.
    let mut used: BTreeMap<DocId, BTreeSet<model::Iri>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    // What the target has after the move, of the axioms moved so far.
    let mut coming: BTreeSet<Cow<'_, Comp>> = BTreeSet::new();
    for id in ids {
        let id = AxiomId::from(*id);
        if !seen.insert(id) {
            continue;
        }
        let comp = snapshot
            .component(id)
            .ok_or_else(|| ApiError::Invalid(msg!("error-axiom-gone")))?;
        if id.doc == to {
            unchanged.push(id.into());
            continue;
        }
        if matches!(comp.component, model::Component::OntologyID(_)) {
            checks.push(Check::blocker(
                CheckCode::OntologyIri,
                msg!("check-ontology-iri-stays"),
            ));
            continue;
        }
        let Some(source) = snapshot.document(id.doc) else {
            continue;
        };
        if source.check_editable().is_err() {
            read_only.insert(document_name(source));
        }
        let anonymous = !model::rdf::anonymous_names(comp).is_empty();
        // An anonymous individual is one only within its document: an axiom about one is no other document's.
        let becomes = model::reading::read_as(target.format(), comp);
        let has = !anonymous && target.store().find(&becomes).is_some();
        if !has {
            used.entry(id.doc).or_default().extend(component_iris(comp));
        }
        let there = has || (!anonymous && !coming.insert(becomes.clone()));
        if there {
            removed.push(id.into());
        } else {
            moved.push(id.into());
        }
        axioms.push((
            there,
            token_dtos(tokens::component(&becomes, source.prefixes())),
        ));
    }
    for name in read_only {
        checks.push(Check::blocker(
            CheckCode::ReadOnly,
            msg!("check-read-only-move", name = text(name)),
        ));
    }
    // The imports the target needs: entities declared in the closure of a source, not in the target's.
    let imports = Imports::new(state, snapshot, sources);
    let target_closure: BTreeSet<DocId> = imports.closure(to).into_iter().collect();
    let declared_in = |docs: &BTreeSet<DocId>, iri: &model::Iri| {
        docs.iter().any(|doc| {
            snapshot
                .document(*doc)
                .is_some_and(|d| d.store().declarations(iri).next().is_some())
        })
    };
    let mut suggestions = Vec::new();
    for (source, iris) in &used {
        if target_closure.contains(source) {
            continue;
        }
        let source_closure: BTreeSet<DocId> = imports.closure(*source).into_iter().collect();
        let needed = iris
            .iter()
            .any(|iri| declared_in(&source_closure, iri) && !declared_in(&target_closure, iri));
        if !needed {
            continue;
        }
        let Some(document) = snapshot.document(*source) else {
            continue;
        };
        let name = document_name(document);
        match document
            .store()
            .ontology_ids()
            .find_map(|(_, id)| id.iri.as_ref().map(ToString::to_string))
        {
            // Another file of the same ontology suggested it.
            Some(iri) if suggestions.iter().any(|s: &ImportSuggestion| s.iri == iri) => {}
            // It imports it already, which does not lead to this document (yet).
            Some(iri)
                if target
                    .store()
                    .logically_equal(&ann::import(&iri))
                    .next()
                    .is_some() => {}
            Some(iri) => {
                let cycle = source_closure.contains(&to);
                if cycle {
                    checks.push(Check::warning(
                        CheckCode::ImportCycle,
                        msg!(
                            "check-import-cycle",
                            name = text(name.clone()),
                            file = text(document_name(target))
                        ),
                    ));
                }
                suggestions.push(ImportSuggestion {
                    from: (*source).into(),
                    iri,
                    name,
                    cycle,
                });
            }
            None => checks.push(Check::warning(
                CheckCode::NotImportable,
                msg!(
                    "check-not-importable",
                    name = text(name),
                    file = text(document_name(target))
                ),
            )),
        }
    }
    if moved.is_empty() && removed.is_empty() {
        checks.push(Check::blocker(
            CheckCode::NothingToDo,
            msg!("check-nothing-to-move", file = text(document_name(target))),
        ));
    }
    // Moved first, then removed, each in the order given.
    axioms.sort_by_key(|(removed, _)| *removed);
    Ok(MovePlan {
        preview: MovePreview {
            revision: snapshot.revision().into(),
            moved,
            removed,
            unchanged,
            axioms: axioms.into_iter().map(|(_, tokens)| tokens).collect(),
            imports: suggestions,
            checks,
        },
        target: to,
    })
}

/// What moving `ids` to `to` would do.
pub(crate) fn preview_move(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    ids: &[AxiomIdDto],
    to: DocId,
) -> Result<MovePreview, ApiError> {
    Ok(plan_move_of(state, snapshot, sources, ids, to)?.preview)
}

/// The transaction that moves `ids` to `to`, with the suggested imports if `add_imports`; an error if a check
/// blocks it.
pub(crate) fn plan_move(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    ids: &[AxiomIdDto],
    to: DocId,
    add_imports: bool,
    expected: RevisionDto,
) -> Result<Transaction, ApiError> {
    let MovePlan { preview, target } = plan_move_of(state, snapshot, sources, ids, to)?;
    if let Some(blocker) = preview.checks.iter().find(|c| c.blocker) {
        return Err(ApiError::Invalid(blocker.message.clone()));
    }
    let mut commands = Vec::new();
    if !preview.moved.is_empty() {
        commands.push(Command::MoveComponents {
            ids: preview.moved.iter().map(|id| AxiomId::from(*id)).collect(),
            to: target,
        });
    }
    for id in &preview.removed {
        commands.push(Command::RemoveComponent {
            id: AxiomId::from(*id),
        });
    }
    if add_imports {
        for suggestion in &preview.imports {
            commands.push(Command::AddComponent {
                doc: target,
                component: ann::annotated(ann::import(&suggestion.iri), model::Annotations::new())
                    .into(),
            });
        }
    }
    let count = preview.moved.len() + preview.removed.len();
    let name = snapshot
        .document(target)
        .map(|d| document_name(d))
        .unwrap_or_default();
    Ok(Transaction {
        label: msg!("undo-move-axioms", count = number(count), file = text(name)).into(),
        commands,
        expected: expected.into(),
    })
}

/// What deleting entities would do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct DeletePreview {
    /// The revision it was planned on.
    pub revision: RevisionDto,
    /// The components that go: every one of an editable document that names one of the entities.
    pub removed: Vec<AxiomIdDto>,
    /// How many go from each document, with its name, in the order of the documents.
    pub per_document: Vec<(DocIdDto, String, u32)>,
    /// What blocks it or should be known.
    pub checks: Vec<Check>,
}

/// What deleting the entities `iris` would do: every component of an editable document that names one of them goes
/// (like Protégé); mentions in read-only documents stay, with a warning.
pub(crate) fn preview_delete_entities(
    snapshot: &Snapshot,
    iris: &[String],
) -> Result<DeletePreview, ApiError> {
    let mut removed = Vec::new();
    let mut per_document = Vec::new();
    let mut checks = Vec::new();
    let iris: Vec<model::Iri> = iris.iter().map(|iri| model::iri(iri)).collect();
    for document in snapshot.documents() {
        let keys: BTreeSet<model::AxiomKey> = iris
            .iter()
            .flat_map(|iri| document.store().by_iri(iri))
            .collect();
        if keys.is_empty() {
            continue;
        }
        if document.check_editable().is_err() {
            checks.push(Check::warning(
                CheckCode::ReadOnly,
                msg!(
                    "check-read-only-stays",
                    file = text(document_name(document)),
                    count = number(keys.len())
                ),
            ));
            continue;
        }
        per_document.push((
            document.id().into(),
            document_name(document),
            u32::try_from(keys.len()).unwrap_or(u32::MAX),
        ));
        removed.extend(keys.into_iter().map(|key| {
            AxiomIdDto::from(AxiomId {
                doc: document.id(),
                key,
            })
        }));
    }
    if removed.is_empty() {
        checks.push(Check::blocker(
            CheckCode::NothingToDo,
            msg!("check-nothing-to-delete-entities"),
        ));
    }
    Ok(DeletePreview {
        revision: snapshot.revision().into(),
        removed,
        per_document,
        checks,
    })
}

/// The transaction that deletes the entities `iris`.
pub(crate) fn plan_delete_entities(
    snapshot: &Snapshot,
    iris: &[String],
    expected: RevisionDto,
) -> Result<Transaction, ApiError> {
    let preview = preview_delete_entities(snapshot, iris)?;
    if let Some(blocker) = preview.checks.iter().find(|c| c.blocker) {
        return Err(ApiError::Invalid(blocker.message.clone()));
    }
    let label = match iris {
        [one] => {
            let iri = model::iri(one);
            let kind = snapshot
                .documents()
                .find_map(|d| d.store().declarations(&iri).next().map(|(kind, _)| kind));
            let short = snapshot
                .current_ontology()
                .and_then(|doc| snapshot.document(doc))
                .or_else(|| snapshot.documents().next())
                .map(|d| tokens::short_name(one, d.prefixes()))
                .unwrap_or_else(|| one.clone());
            match kind {
                Some(kind) => msg!(
                    "undo-delete-entity",
                    entity = text(short),
                    kind = case(kind_case(kind))
                ),
                None => msg!("undo-delete", name = text(short)),
            }
        }
        many => msg!("undo-delete-entities", count = number(many.len())),
    };
    Ok(Transaction {
        label: label.into(),
        commands: preview
            .removed
            .iter()
            .map(|id| Command::RemoveComponent {
                id: AxiomId::from(*id),
            })
            .collect(),
        expected: expected.into(),
    })
}

/// An entity to move in the hierarchy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ReparentDto {
    /// Its kind: a class or a property.
    pub kind: EntityKindDto,
    /// The entity.
    pub child: String,
    /// The parent it is dragged from; `None` from the top level.
    pub from: Option<String>,
}

/// The descendants of `iri` of `kind` in the asserted hierarchy of all loaded documents, `iri` included.
fn descendants(snapshot: &Snapshot, kind: EntityKind, iri: &str) -> BTreeSet<String> {
    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for document in snapshot.documents() {
        for (k, child, parent) in model::hierarchy::sub_relations(document.store()) {
            if k == kind {
                children
                    .entry(parent.to_string())
                    .or_default()
                    .push(child.to_string());
            }
        }
    }
    let mut seen = BTreeSet::from([iri.to_owned()]);
    let mut todo = vec![iri.to_owned()];
    while let Some(next) = todo.pop() {
        for child in children.get(&next).into_iter().flatten() {
            if seen.insert(child.clone()) {
                todo.push(child.clone());
            }
        }
    }
    seen
}

/// The transaction that puts `moves` below `to` (`None`: the top level), replacing every axiom to their old parent
/// unless `copy`.
pub(crate) fn plan_reparent(
    snapshot: &Snapshot,
    moves: &[ReparentDto],
    to: Option<&str>,
    copy: bool,
    expected: RevisionDto,
) -> Result<Transaction, ApiError> {
    let current = snapshot
        .current_ontology()
        .and_then(|doc| snapshot.document(doc));
    let prefixes = current
        .or_else(|| snapshot.documents().next())
        .map(|d| d.prefixes().clone())
        .unwrap_or_default();
    let short = |iri: &str| tokens::short_name(iri, &prefixes);
    let mut commands = Vec::new();
    // A selection can hold an entity at several of its places: what one of them adds to a document is there for the
    // next. Axioms with other annotations are others.
    let mut added: BTreeSet<(DocId, Comp)> = BTreeSet::new();
    let mut replacing: Vec<(AxiomId, Comp)> = Vec::new();
    let mut seen = BTreeSet::new();
    for m in moves {
        if !seen.insert((EntityKind::from(m.kind), &m.child, &m.from)) {
            continue;
        }
        let kind = EntityKind::from(m.kind);
        if sub_entity_of(kind, &m.child, &m.child).is_none() {
            return Err(ApiError::Invalid(msg!(
                "error-no-hierarchy",
                kind = case(kind_case(kind))
            )));
        }
        if m.from.as_deref() == to {
            continue;
        }
        if let Some(to) = to {
            if descendants(snapshot, kind, &m.child).contains(to) {
                return Err(ApiError::Invalid(msg!(
                    "error-below-itself",
                    entity = text(short(&m.child))
                )));
            }
            let declared = model::iri(to);
            if !snapshot
                .documents()
                .any(|d| d.store().declarations(&declared).any(|(k, _)| k == kind))
            {
                return Err(ApiError::Invalid(msg!(
                    "error-other-kind",
                    entity = text(short(to)),
                    kind = case(kind_case(kind))
                )));
            }
        }
        let new = to.and_then(|to| sub_entity_of(kind, &m.child, to));
        // The axioms to the old parent, in every document that has one.
        let mut old = Vec::new();
        if let (false, Some(from)) = (copy, m.from.as_deref())
            && let Some(component) = sub_entity_of(kind, &m.child, from)
        {
            for document in snapshot.documents() {
                for key in document.store().logically_equal(&component) {
                    if document.check_editable().is_err() {
                        return Err(ApiError::Invalid(msg!(
                            "error-below-in-read-only",
                            entity = text(short(&m.child)),
                            parent = text(short(from)),
                            file = text(document_name(document))
                        )));
                    }
                    old.push(AxiomId {
                        doc: document.id(),
                        key,
                    });
                }
            }
            if old.is_empty() {
                return Err(ApiError::Invalid(msg!(
                    "error-below-by-other-axiom",
                    entity = text(short(&m.child)),
                    parent = text(short(from))
                )));
            }
        }
        // Whether it is below `to` already.
        let present = new.as_ref().is_some_and(|component| {
            snapshot
                .documents()
                .any(|d| d.store().logically_equal(component).next().is_some())
        });
        let Some(component) = new else {
            commands.extend(old.into_iter().map(|id| Command::RemoveComponent { id }));
            continue;
        };
        for &id in &old {
            let mut comp = snapshot
                .component(id)
                .cloned()
                .ok_or_else(|| ApiError::Invalid(msg!("error-axiom-gone")))?;
            comp.component = component.clone();
            replacing.push((id, comp));
        }
        if !old.is_empty() {
            continue;
        }
        if present {
            if copy {
                return Err(ApiError::Invalid(msg!(
                    "error-below-already",
                    entity = text(short(&m.child)),
                    parent = text(to.map(short).unwrap_or_default())
                )));
            }
            continue;
        }
        let Some(target) = current else {
            return Err(ApiError::Invalid(msg!("check-no-current-ontology")));
        };
        target.check_editable().map_err(|_| {
            ApiError::Invalid(msg!(
                "error-current-read-only",
                file = text(document_name(target))
            ))
        })?;
        let comp = ann::annotated(component, model::Annotations::new());
        if added.insert((target.id(), comp.clone())) {
            commands.push(Command::AddComponent {
                doc: target.id(),
                component: comp.into(),
            });
        }
    }
    // Each axiom to an old parent goes below the new one in its own ontology, with what it says. One without
    // annotations says nothing more where another says the same, and RDF cannot hold both: those come last, and one
    // there before gives way.
    replacing.sort_by_key(|(_, comp)| comp.ann.is_empty());
    let mut plain_gone: BTreeSet<AxiomId> = BTreeSet::new();
    for (id, comp) in replacing {
        let store = snapshot.document(id.doc).map(|d| d.store());
        let there = if comp.ann.is_empty() {
            store.is_some_and(|s| s.logically_equal(&comp.component).next().is_some())
                // The one without annotations comes first of those that say the same.
                || added
                    .range((id.doc, comp.clone())..)
                    .next()
                    .is_some_and(|(doc, new)| *doc == id.doc && new.component == comp.component)
        } else {
            store.is_some_and(|s| s.find(&comp).is_some())
        };
        if there || !added.insert((id.doc, comp.clone())) {
            commands.push(Command::RemoveComponent { id });
            continue;
        }
        let plain = ann::annotated(comp.component.clone(), model::Annotations::new());
        if let Some(key) = store.and_then(|s| s.find(&plain)) {
            let plain = AxiomId { doc: id.doc, key };
            if plain_gone.insert(plain) {
                commands.push(Command::RemoveComponent { id: plain });
            }
        }
        commands.push(Command::ReplaceComponent {
            id,
            component: comp.into(),
        });
    }
    if commands.is_empty() {
        return Err(ApiError::Invalid(msg!("error-nothing-changes")));
    }
    let children: BTreeSet<&String> = moves.iter().map(|m| &m.child).collect();
    let what = match children.first() {
        Some(one) if children.len() == 1 => msg!("undo-one", name = text(short(one))),
        _ => msg!("undo-entities", count = number(children.len())),
    };
    let label = match (to, copy) {
        (Some(to), true) => msg!(
            "undo-add-under",
            what = message(what),
            parent = text(short(to))
        ),
        (Some(to), false) => msg!(
            "undo-move-under",
            what = message(what),
            parent = text(short(to))
        ),
        (None, _) => msg!("undo-move-to-top", what = message(what)),
    };
    Ok(Transaction {
        label: label.into(),
        commands,
        expected: expected.into(),
    })
}
