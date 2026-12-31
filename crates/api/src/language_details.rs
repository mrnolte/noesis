//! Cached constructs and profile violations for the Language window, grouped by ontology and scope.
//! Background tasks compute the details; callers filter and page the cached items.

use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use model::language::{
    Construct, Expressivity, Language, Profile, Scope, Violation, constructs_of, is_undeclared,
    violation_axiom, violation_iri,
};
use model::{AxiomId, Comp, DocId, Snapshot};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::diagnostic::Location;
use crate::dto::{AxiomIdDto, DocIdDto, RevisionDto};
use crate::language::key::{ModelKey, Place};
use crate::language::{ProfileDto, TargetDto, TargetSide};
use crate::message::{Language as Speech, Message, msg};
use crate::view::{EntityScope, Row, ViewRef};
use crate::violation::{Told, construct_title, told};

/// A group of the Language window.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum LanguageGroupKey {
    /// A construct (letter) of the description logic name, e.g. `C`, `+`, `(D)`.
    Construct {
        /// The letter as the name writes it.
        letter: String,
    },
    /// An OWL 2 profile.
    Profile {
        /// The profile.
        profile: ProfileDto,
    },
}

/// One group with its counts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct LanguageGroup {
    /// What it is.
    pub key: LanguageGroupKey,
    /// The title: „Complex Concept Negation“, „OWL 2 EL“.
    pub title: Message,
    /// What it says: for a construct the letter it is shown under in the name, if another
    /// („Shown as C in the name“); for a profile whether it is met.
    pub detail: Option<Message>,
    /// For a profile, whether the axioms conform to it; `None` for a construct.
    pub met: Option<bool>,
    /// The axioms (or violations) under the filter.
    pub count: usize,
    /// All of them.
    pub total: usize,
}

/// Filters for group counts and pages; language figures and group totals remain unfiltered.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Type)]
pub struct LanguageFilter {
    /// Only the axioms the views in the foreground show; `None`: all.
    #[serde(default)]
    pub views: Option<Vec<ViewRef>>,
    /// Only the axioms of these ontologies, as the trees filter; `None`: all.
    #[serde(default)]
    pub scope: Option<EntityScope>,
    /// Only the items whose axiom, IRI or sentence contains this text, case aside (the search field); `None` or
    /// empty: all.
    #[serde(default)]
    pub text: Option<String>,
    /// The language the window words the sentences in, which `text` is looked for in.
    #[serde(default)]
    pub language: Speech,
}

/// The groups of the Language window for one ontology and side.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct LanguageDetails {
    /// Why the project cannot store targets for this file, if it cannot.
    pub target_unavailable: Option<Message>,
    /// The revision they are of.
    pub revision: RevisionDto,
    /// Whether they are of an older model, or missing, and being computed; `LanguageChanged` follows.
    pub pending: bool,
    /// The ontology.
    pub doc: DocIdDto,
    /// The ontology itself or its imports closure.
    pub side: TargetSide,
    /// The description logic name; `None` until computed.
    pub expressivity: Option<String>,
    /// The targets, and whether the value keeps within each.
    pub targets: Vec<TargetDto>,
    /// The constructs in the order of the name, then the profiles DL, EL, QL, RL.
    pub groups: Vec<LanguageGroup>,
    /// Whether a filter leaves out items.
    pub filtered: bool,
}

/// One item of a group: an axiom (with its row) or an IRI, and what it says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct LanguageItem {
    /// For a violation, what it says; `None` for a construct.
    pub message: Option<Message>,
    /// The axiom's row; `None` for a violation about an IRI.
    pub row: Option<Row>,
    /// Where to go (the axiom, or the IRI in its document).
    pub location: Option<Location>,
    /// For a violation, what kind it is („Inverse Property“); `None` for a construct.
    pub category: Option<Message>,
    /// What its axiom states, as a mark; `None` without one. The same mark at the same axiom later means that it still
    /// states this, whatever its names look like now ([`AxiomMark`]).
    pub mark: Option<String>,
}

/// An axiom as an item of an earlier page shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AxiomMark {
    /// The axiom.
    pub id: AxiomIdDto,
    /// [`LanguageItem::mark`].
    pub mark: String,
}

/// How an axiom reads now, and where it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct AxiomNow {
    /// Its row.
    pub row: Row,
    /// Where to go.
    pub location: Location,
}

/// The axioms asked about as they read in the latest model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct AxiomsNow {
    /// The revision they are read in.
    pub revision: RevisionDto,
    /// One for each asked about, in their order; `None` if it is gone or states something else.
    pub axioms: Vec<Option<AxiomNow>>,
}

/// The mark of what `comp` states, its annotations too.
pub(crate) fn axiom_mark(comp: &Comp) -> String {
    let mut hasher = DefaultHasher::new();
    comp.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// A page of items.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct LanguagePage {
    /// The revision it is of, as [`LanguageDetails::revision`]: a page older than the details shown is asked again.
    pub revision: RevisionDto,
    /// Whether the items are still being computed for that revision; there are none then. `LanguageChanged` follows.
    pub pending: bool,
    /// How many there are under the filter.
    pub total: usize,
    /// The items from the offset.
    pub items: Vec<LanguageItem>,
}

/// A violation with where it is.
pub(crate) type Item = (Place, Told);

/// What was computed for one ontology and side.
pub(crate) struct Details {
    /// The model it is of.
    pub(crate) model: ModelKey,
    pub(crate) expressivity: Expressivity,
    /// The axioms of each construct.
    pub(crate) constructs: BTreeMap<Construct, Vec<AxiomId>>,
    /// Each profile: met, and its violations with where they are.
    pub(crate) profiles: Vec<(Profile, bool, Vec<Item>)>,
}

/// Computes details from `language`; `snapshot` must contain the same document versions for localization.
pub(crate) fn compute(language: &mut Language, snapshot: &Snapshot) -> Details {
    let mut constructs: BTreeMap<Construct, Vec<AxiomId>> = BTreeMap::new();
    let mut local: Vec<Vec<Item>> = vec![Vec::new(); 4];
    let order = [Profile::OWL2DL, Profile::EL, Profile::QL, Profile::RL];
    let docs: Vec<DocId> = language.documents().collect();
    let mut find: std::collections::HashMap<*const model::Comp, AxiomId> =
        std::collections::HashMap::new();
    for (id, comp) in language.components() {
        find.insert(std::ptr::from_ref(comp), id);
        for construct in constructs_of(Expressivity::of_component(&comp.component)) {
            if construct != Construct::AL {
                constructs.entry(construct).or_default().push(id);
            }
        }
        for (i, profile) in order.iter().enumerate() {
            for violation in model::language::local_violations(*profile, comp) {
                local[i].push((Place::Axiom(id), told(&violation)));
            }
        }
    }
    let expressivity = language.expressivity();
    let met = language.profiles();
    let profiles = order
        .iter()
        .zip(local)
        .map(|(profile, mut items)| {
            for violation in language
                .global_violations(*profile)
                .into_iter()
                .filter(|v| !is_undeclared(v))
            {
                if let Some(place) =
                    place_in(snapshot, language.scope(), &docs, &violation, Some(&find))
                {
                    items.push((place, told(&violation)));
                }
            }
            (*profile, met.contains(profile), items)
        })
        .collect();
    Details {
        model: ModelKey::of(snapshot),
        expressivity,
        constructs,
        profiles,
    }
}

/// Where a global `violation` of a language in `scope` is. `docs` are the documents of that language in its order, the
/// ontology asked about first; only those of the scope count: the ontology alone ([`Scope::Document`], its imports
/// only declare) or all of them ([`Scope::Closure`]). Its axiom: by address among the components the language counted
/// (`counted`), else the first of them with an equal one (a violation may own a copy). Its IRI: the first that declares
/// it, else the first that uses it, else the ontology asked about. So a violation never points into a document outside
/// its scope. The details and the problems place violations alike.
pub(crate) fn place_in(
    snapshot: &Snapshot,
    scope: Scope,
    docs: &[DocId],
    violation: &Violation,
    counted: Option<&std::collections::HashMap<*const model::Comp, AxiomId>>,
) -> Option<Place> {
    let docs = match scope {
        Scope::Document => &docs[..docs.len().min(1)],
        Scope::Closure => docs,
    };
    if let Some(comp) = violation_axiom(violation) {
        return counted
            .and_then(|counted| counted.get(&std::ptr::from_ref(comp)).copied())
            .or_else(|| {
                docs.iter().find_map(|d| {
                    let key = snapshot.document(*d)?.store().find(comp)?;
                    Some(AxiomId { doc: *d, key })
                })
            })
            .map(Place::Axiom);
    }
    let iri = violation_iri(violation)?;
    let declares = |d: &DocId| {
        snapshot
            .document(*d)
            .is_some_and(|document| document.store().declarations(iri).next().is_some())
    };
    let uses = |d: &DocId| {
        snapshot
            .document(*d)
            .is_some_and(|document| document.store().by_iri(iri).next().is_some())
    };
    let doc = docs
        .iter()
        .copied()
        .find(declares)
        .or_else(|| docs.iter().copied().find(uses))
        .or_else(|| docs.first().copied())?;
    Some(Place::Iri(doc, iri.clone()))
}

/// The groups of the Language window from `details`: one for each construct of the name and one for each profile,
/// counted under `pass`; and whether `pass` left any item out.
pub(crate) fn groups(
    details: &Details,
    pass: &dyn Fn(&Place, Option<&Told>) -> bool,
) -> (Vec<LanguageGroup>, bool) {
    let mut groups = Vec::new();
    let mut filtered = false;
    for (construct, ids) in &details.constructs {
        let count = ids
            .iter()
            .filter(|id| pass(&Place::Axiom(**id), None))
            .count();
        filtered |= count < ids.len();
        groups.push(LanguageGroup {
            key: LanguageGroupKey::Construct {
                letter: construct.as_str().to_owned(),
            },
            title: construct_title(*construct),
            detail: shown_as(*construct, details.expressivity)
                .map(|c| msg!("construct-shown-as", letter = text(c.as_str()))),
            met: None,
            count,
            total: ids.len(),
        });
    }
    for (profile, met, items) in &details.profiles {
        let count = items
            .iter()
            .filter(|(place, described)| pass(place, Some(described)))
            .count();
        filtered |= count < items.len();
        groups.push(LanguageGroup {
            key: LanguageGroupKey::Profile {
                profile: (*profile).into(),
            },
            title: msg!(
                "profile-group",
                profile = text(model::language::profile_name(*profile))
            ),
            detail: Some(if *met {
                msg!("profile-met")
            } else {
                msg!("profile-not-met")
            }),
            met: Some(*met),
            count,
            total: items.len(),
        });
    }
    (groups, filtered)
}

/// The letter a construct is shown under in `name` (the name absorbs some), if not its own.
fn shown_as(construct: Construct, name: Expressivity) -> Option<Construct> {
    let shown: Vec<Construct> = name.constructs().collect();
    if shown.contains(&construct) {
        return None;
    }
    let s = shown.contains(&Construct::S);
    match construct {
        Construct::C | Construct::Transitive if s => Some(Construct::S),
        Construct::E | Construct::U if s => Some(Construct::S),
        Construct::E | Construct::U => Some(Construct::C),
        Construct::N | Construct::F if shown.contains(&Construct::Q) => Some(Construct::Q),
        Construct::F => Some(Construct::N),
        Construct::H => Some(Construct::R),
        _ => None,
    }
}

/// The details kept, one per ontology and scope, and which builds are reserved, each under its own ticket.
#[derive(Default)]
pub(crate) struct DetailsCache {
    entries: Mutex<BTreeMap<(DocId, ScopeKey), Arc<Details>>>,
    busy: Mutex<HashMap<(DocId, ScopeKey), u64>>,
    /// The ticket of the next reservation.
    next: AtomicU64,
}

/// `Scope` as a key.
pub(crate) type ScopeKey = u8;

/// The key of a scope.
pub(crate) fn scope_key(scope: Scope) -> ScopeKey {
    match scope {
        Scope::Document => 0,
        Scope::Closure => 1,
    }
}

impl DetailsCache {
    pub(crate) fn get(&self, doc: DocId, scope: Scope) -> Option<Arc<Details>> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(doc, scope_key(scope)))
            .cloned()
    }

    /// Reserves the build of `doc` in `scope`; `None` if one is reserved. The build ends when the reservation is
    /// dropped, however its holder ends; only a reservation still in force puts details.
    pub(crate) fn start(self: &Arc<Self>, doc: DocId, scope: Scope) -> Option<Reservation> {
        let key = (doc, scope_key(scope));
        let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        if busy.contains_key(&key) {
            return None;
        }
        let ticket = self.next.fetch_add(1, Ordering::Relaxed);
        busy.insert(key, ticket);
        Some(Reservation {
            cache: Arc::clone(self),
            key,
            ticket,
        })
    }

    /// Forgets the details and the reservations (another project state): builds under way count for nothing, and
    /// new ones may start at once.
    pub(crate) fn clear(&self) {
        let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        busy.clear();
    }
}

/// A reserved build of one ontology and scope ([`DetailsCache::start`]).
pub(crate) struct Reservation {
    cache: Arc<DetailsCache>,
    key: (DocId, ScopeKey),
    ticket: u64,
}

impl Reservation {
    /// Keeps `details` as the build's result, if the reservation is still in force.
    fn put(&self, details: Details) {
        let busy = self
            .cache
            .busy
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if busy.get(&self.key) == Some(&self.ticket) {
            self.cache
                .entries
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(self.key, Arc::new(details));
        }
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut busy = self
            .cache
            .busy
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if busy.get(&self.key) == Some(&self.ticket) {
            busy.remove(&self.key);
        }
    }
}

/// Building the details of one ontology and scope on a task. Dropped without running (the manager shut down) or
/// ended by a panic, it still gives up its reservation.
pub(crate) struct Building {
    pub(crate) name: String,
    pub(crate) reservation: Reservation,
    /// Computes them on the latest model; `None` if the ontology is gone or the project closed.
    pub(crate) run: Box<dyn FnOnce() -> Option<Details> + Send>,
    /// Tells the views (`LanguageChanged`).
    pub(crate) announce: Box<dyn Fn() + Send>,
}

/// The end of a build, however the run leaves: the reservation goes, then the views are told.
struct Ending {
    reservation: Option<Reservation>,
    announce: Box<dyn Fn() + Send>,
}

impl Drop for Ending {
    fn drop(&mut self) {
        self.reservation.take();
        (self.announce)();
    }
}

impl tasks::Task for Building {
    type Output = ();

    fn title(&self) -> tasks::Words {
        msg!("task-explain-language", name = text(self.name.clone())).into()
    }

    fn kind(&self) -> tasks::TaskKind {
        tasks::TaskKind::Index
    }

    fn cancellable(&self) -> bool {
        false
    }

    fn run(self: Box<Self>, ctx: &tasks::TaskCtx<()>) -> Result<(), tasks::TaskError> {
        ctx.indeterminate();
        let Building {
            reservation,
            run,
            announce,
            ..
        } = *self;
        let ending = Ending {
            reservation: Some(reservation),
            announce,
        };
        if let Some(details) = run()
            && let Some(reservation) = &ending.reservation
        {
            reservation.put(details);
        }
        drop(ending);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use tasks::{Outcome, TaskManager};

    use super::*;

    #[test]
    fn language_details_after_failed_run_can_start_again() {
        let manager = TaskManager::new().unwrap_or_else(|e| panic!("{e}"));
        let cache = Arc::new(DetailsCache::default());
        let doc = DocId::from_raw(1);
        let reservation = cache
            .start(doc, Scope::Document)
            .unwrap_or_else(|| panic!("free"));
        assert!(cache.start(doc, Scope::Document).is_none());
        let announced = Arc::new(AtomicBool::new(false));
        let told = Arc::clone(&announced);
        let run = manager.submit(Building {
            name: "a.ttl".to_owned(),
            reservation,
            run: Box::new(|| panic!("the run failed")),
            announce: Box::new(move || told.store(true, Ordering::SeqCst)),
        });
        assert!(matches!(run.wait(), Outcome::Failed(_)));
        assert!(announced.load(Ordering::SeqCst));
        let again = cache.start(doc, Scope::Document);
        assert!(again.is_some());
        drop(again);
        assert!(cache.start(doc, Scope::Closure).is_some());
    }

    fn details() -> Details {
        Details {
            model: crate::language::key::ModelKey::default(),
            expressivity: "AL".parse().unwrap_or_else(|e| panic!("{e:?}")),
            constructs: BTreeMap::new(),
            profiles: Vec::new(),
        }
    }

    #[test]
    fn cleared_details_cache_keeps_the_new_reservation() {
        let manager = TaskManager::new().unwrap_or_else(|e| panic!("{e}"));
        let cache = Arc::new(DetailsCache::default());
        let doc = DocId::from_raw(1);
        let old = cache
            .start(doc, Scope::Document)
            .unwrap_or_else(|| panic!("free"));
        // Another project state while the old build runs: a new build may start.
        cache.clear();
        let new = cache.start(doc, Scope::Document);
        assert!(new.is_some(), "a cleared cache takes a new build");
        // The old build ends late with a result.
        let run = manager.submit(Building {
            name: "a.ttl".to_owned(),
            reservation: old,
            run: Box::new(|| Some(details())),
            announce: Box::new(|| {}),
        });
        assert!(matches!(run.wait(), Outcome::Done(_)));
        assert!(
            cache.get(doc, Scope::Document).is_none(),
            "the late result does not count"
        );
        assert!(
            cache.start(doc, Scope::Document).is_none(),
            "the old build's end leaves the new reservation"
        );
        drop(new);
        assert!(cache.start(doc, Scope::Document).is_some());
    }
}
