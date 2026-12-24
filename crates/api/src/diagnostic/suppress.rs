//! Suppressing problems: the user hides a problem or all problems of a
//! rule in a file in `.noesis/suppressions.toml`, never in the ontology. The findings of `analysis` stay untouched;
//! the problems are filtered out after the rules have run, so `noesis check`, the pills and the Problems window
//! never see them.

use camino::Utf8Path;
use model::{Comp, Document, Snapshot};
use serde::{Deserialize, Serialize};
use settings::{FileKey, Suppression};
use specta::Type;

use crate::diagnostic::{Anchor, Diagnostic, Location};
use crate::error::ApiError;
use crate::message::{Message, msg};
use crate::project::ProjectState;

/// How much a suppression hides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Type)]
pub enum SuppressScope {
    /// This problem at its place.
    Here,
    /// Every problem of the rule in the file.
    File,
}

/// One entry of `suppressions.toml`, for the settings page;
/// [`Core::change_settings`](crate::Core::change_settings) takes it back as it was given to remove it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize, Type)]
pub struct SuppressionDto {
    /// Its place among the entries when it was read; the entry itself counts, should they have moved since.
    pub index: usize,
    /// The rule.
    pub rule: String,
    /// The file, relative to the project folder.
    pub file: String,
    /// The place; `None`: the whole file.
    pub at: Option<String>,
    /// The place in words.
    pub place: Message,
    /// Why it hides nothing whatever the settings say, as its rule, its file or its place is gone; `None` while they
    /// are there or nothing can be said, as the file is not loaded or could not be read as a whole.
    pub stale: Option<Message>,
}

impl SuppressionDto {
    /// The entry of the project in `root` it shows.
    pub(crate) fn entry(&self, root: &Utf8Path) -> Suppression {
        Suppression {
            rule: self.rule.clone(),
            file: FileKey::of(root, Utf8Path::new(&self.file)),
            at: self.at.clone(),
        }
    }
}

/// The entry `entry`, the one at `index`, in words. `document` is its file as it is loaded, if it is, and `whole` whether
/// all of the file could be read; `axiom` is the axiom its place names there, if that is one and still there.
pub(crate) fn shown(
    index: usize,
    entry: Suppression,
    root: &Utf8Path,
    document: Option<&Document>,
    whole: bool,
    axiom: Option<&Comp>,
) -> SuppressionDto {
    // What is not found may be in the part left out.
    let there = |at: &str| !whole || document.is_none_or(|document| is_there(document, axiom, at));
    // A file that cannot be looked at may be there.
    let gone = |file: &FileKey| {
        document.is_none() && file.path(root).try_exists().is_ok_and(|there| !there)
    };
    let stale = if analysis::rule_info(&entry.rule).is_none() {
        Some(msg!("suppression-stale-rule"))
    } else if gone(&entry.file) {
        Some(msg!("suppression-stale-file"))
    } else if entry.at.as_deref().is_some_and(|at| !there(at)) {
        Some(msg!("suppression-stale-place"))
    } else {
        None
    };
    SuppressionDto {
        index,
        place: place(entry.at.as_deref(), document, axiom),
        stale,
        rule: entry.rule,
        file: entry.file.to_string(),
        at: entry.at,
    }
}

/// Whether `document` has what the place `at` names; `axiom` is the axiom it names there. A kind of place Noesis does
/// not know is taken to be there.
fn is_there(document: &Document, axiom: Option<&Comp>, at: &str) -> bool {
    let store = document.store();
    match at.split_once(':') {
        Some(("axiom", _)) => axiom.is_some(),
        Some(("prefix", name)) => document.prefixes().get(name).is_some(),
        Some(("import", iri)) => store.import_of(iri).is_some(),
        Some(("entity", iri)) => store.mentions(&model::iri(iri)),
        Some(("header", "ontology-iri")) => store.ontology_ids().any(|(_, id)| id.iri.is_some()),
        Some(("header", "version-iri")) => store.ontology_ids().any(|(_, id)| id.viri.is_some()),
        _ => true,
    }
}

/// The place `at` in words: `None` is the whole file.
fn place(at: Option<&str>, document: Option<&Document>, axiom: Option<&Comp>) -> Message {
    let Some(at) = at else {
        return msg!("suppression-place-file");
    };
    match at.split_once(':') {
        Some(("axiom", _)) => {
            let (Some(document), Some(axiom)) = (document, axiom) else {
                return msg!("suppression-place-axiom");
            };
            let tokens = model::tokens::component(axiom, document.prefixes());
            let axiom = model::tokens::plain(&tokens);
            match axiom_of(at) {
                Some((_, Some(iri))) => msg!(
                    "suppression-place-in-axiom",
                    entity = entity(iri.to_owned()),
                    axiom = code(axiom)
                ),
                _ => msg!("suppression-place-this-axiom", axiom = code(axiom)),
            }
        }
        Some(("prefix", "")) => msg!("suppression-place-default-prefix"),
        Some(("prefix", name)) => msg!("suppression-place-prefix", prefix = code(name.to_owned())),
        Some(("import", iri)) => msg!(
            "suppression-place-import",
            ontology = ontology(iri.to_owned())
        ),
        Some(("entity", iri)) => msg!("suppression-place-entity", entity = entity(iri.to_owned())),
        Some(("header", "ontology-iri")) => msg!("suppression-place-ontology-iri"),
        Some(("header", "version-iri")) => msg!("suppression-place-version-iri"),
        None if at == "document" => msg!("suppression-place-ontology"),
        _ => msg!("suppression-place-other", place = code(at.to_owned())),
    }
}

/// The name of the place of `location` in the file (`prefix:prov`, `axiom:…`), stable over sessions; `None` for a
/// place without a model target. At an axiom, a problem about one of its IRIs names it too (`axiom:… <iri>`): another
/// IRI of the axiom can have the same problem.
pub(crate) fn at_key(
    state: &ProjectState,
    snapshot: &Snapshot,
    location: &Location,
) -> Option<String> {
    Some(match location.anchor.as_ref()? {
        Anchor::Row { axiom, iri, .. } => {
            let id = (*axiom).into();
            let comp = snapshot.component(id)?;
            match model::annotation::imported(&comp.component) {
                Some(iri) => format!("import:{iri}"),
                None => {
                    let key = crate::keys::key_of(state, snapshot, id)?;
                    match iri {
                        Some(iri) => format!("axiom:{key} <{iri}>"),
                        None => format!("axiom:{key}"),
                    }
                }
            }
        }
        Anchor::Prefix { name, .. } => format!("prefix:{name}"),
        Anchor::Header { field, .. } => match field {
            crate::edit::HeaderField::OntologyIri => "header:ontology-iri".to_owned(),
            crate::edit::HeaderField::VersionIri => "header:version-iri".to_owned(),
        },
        Anchor::Entity { iri, .. } => format!("entity:{iri}"),
        Anchor::Document { .. } => "document".to_owned(),
    })
}

/// The axiom the place `at` names in its file (its hash, and `~n` among equal ones), and the IRI it names at it;
/// `None` for another place. The path in the key does not count: the entry names its file beside the place.
pub(crate) fn axiom_of(at: &str) -> Option<(&str, Option<&str>)> {
    let key = at.strip_prefix("axiom:")?;
    let (key, iri) = match key.rsplit_once(" <") {
        Some((of, iri)) if iri.ends_with('>') => (of, iri.strip_suffix('>')),
        _ => (key, None),
    };
    Some((key.rsplit_once('#')?.1, iri))
}

/// Whether the entry for the place `entry` hides a problem at the place `at` of the same file: an entry that names
/// an axiom and no IRI hides the problems of its rule at every IRI of the axiom.
fn covers(entry: &str, at: &str) -> bool {
    match (axiom_of(entry), axiom_of(at)) {
        (Some((entry, iri)), Some((axiom, of))) => entry == axiom && (iri.is_none() || iri == of),
        _ => entry == at,
    }
}

/// The entry that hides `diagnostic` as far as `scope` says.
pub(crate) fn entry_for(
    state: &ProjectState,
    snapshot: &Snapshot,
    diagnostic: &Diagnostic,
    scope: SuppressScope,
) -> Result<Suppression, ApiError> {
    let location = diagnostic
        .location()
        .ok_or_else(|| ApiError::Invalid(msg!("error-problem-no-place")))?;
    let at = match scope {
        SuppressScope::File => None,
        SuppressScope::Here => Some(
            at_key(state, snapshot, location)
                .filter(|_| diagnostic.suppressible)
                .ok_or_else(|| ApiError::Invalid(msg!("error-problem-unnamed-place")))?,
        ),
    };
    Ok(Suppression {
        rule: diagnostic.rule.to_owned(),
        file: FileKey::of(&state.root, &location.file),
        at,
    })
}

/// Takes the problems out of `all` that `entries` hide.
pub(crate) fn retain_unsuppressed(
    state: &ProjectState,
    snapshot: &Snapshot,
    all: &mut Vec<Diagnostic>,
    entries: &[Suppression],
) {
    if entries.is_empty() {
        return;
    }
    all.retain(|d| {
        let Some(location) = d.location() else {
            return true;
        };
        let mut file = None;
        !entries.iter().any(|entry| {
            if entry.rule != d.rule {
                return false;
            }
            let file = file.get_or_insert_with(|| FileKey::of(&state.root, &location.file));
            if *file != entry.file {
                return false;
            }
            match &entry.at {
                None => true,
                Some(at) => {
                    !cheap_mismatch(snapshot, location, at)
                        && at_key(state, snapshot, location).is_some_and(|place| covers(at, &place))
                }
            }
        })
    });
}

/// Whether an `axiom:` entry cannot name the axiom of `location`: its component hash differs. Saves the full key
/// of the other axioms of the rule (go-base: 109 436 of one rule).
fn cheap_mismatch(snapshot: &Snapshot, location: &Location, at: &str) -> bool {
    let Some((of, _)) = axiom_of(at) else {
        return false;
    };
    let Some(Anchor::Row { axiom, .. }) = &location.anchor else {
        return false;
    };
    let Some(comp) = snapshot.component((*axiom).into()) else {
        return true;
    };
    let hash = of.split_once('~').map_or(of, |(hash, _)| hash);
    model::component_key(&comp.component) != hash
}
