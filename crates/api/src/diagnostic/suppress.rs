//! Suppressing problems: the user hides a problem or all problems of a
//! rule in a file in `.noesis/suppressions.toml`, never in the ontology. The findings of `analysis` stay untouched;
//! the problems are filtered out after the rules have run, so `noesis check`, the pills and the Problems window
//! never see them.

use camino::Utf8Path;
use model::Snapshot;
use serde::{Deserialize, Serialize};
use settings::{FileKey, Suppression};
use specta::Type;

use crate::diagnostic::{Anchor, Diagnostic, Location};
use crate::error::ApiError;
use crate::message::msg;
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
fn axiom_of(at: &str) -> Option<(&str, Option<&str>)> {
    let key = at.strip_prefix("axiom:")?;
    let (key, iri) = match key.rsplit_once(" <") {
        Some((key, iri)) if iri.ends_with('>') => (key, Some(iri)),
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
