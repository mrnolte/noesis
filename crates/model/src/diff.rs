//! Matches document versions by structure, then without annotations, then by source location.
//!
//! Matched components keep their [`AxiomKey`]. Locations are opaque values supplied by the syntax layer.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};
use std::hash::Hash;
use std::sync::Arc;

use crate::{Annotations, AxiomKey, Comp, ComponentStore, Kinded, StoreError};

/// The stage of the matching (structure, then without annotations, then source location) that matched a changed
/// component with a stored one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MatchStage {
    /// Equal when annotations are ignored: only the annotations changed.
    Logical,
    /// At the same location in the source: the component was edited there.
    Location,
}

/// A stored component matched with a different new one; the key stays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    /// The key, kept for the new value.
    pub key: AxiomKey,
    /// The stored value.
    pub old: Arc<Comp>,
    /// The new value.
    pub new: Arc<Comp>,
    /// The stage that matched them.
    pub stage: MatchStage,
}

/// The difference between a stored document and a new version of its components.
///
/// The lists are ordered: `changed` and `removed` by key, `added` by component. Applying the diff to the store it
/// was computed from yields the new version.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocDiff {
    /// Number of components present in both versions; they keep their keys.
    pub unchanged: usize,
    /// Components matched by logical equality or location; they keep their keys.
    pub changed: Vec<Changed>,
    /// Stored components without a match.
    pub removed: Vec<(AxiomKey, Arc<Comp>)>,
    /// New components without a match; they get new keys.
    pub added: Vec<Arc<Comp>>,
}

/// Why a [`DocDiff`] could not be applied. The store is unchanged.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ApplyError {
    /// The component under the key is not the one the diff was computed from.
    #[error("the component under {0:?} changed since the diff was computed")]
    Stale(AxiomKey),
    /// The store refused a change.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl DocDiff {
    /// Whether both versions hold the same components.
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.removed.is_empty() && self.added.is_empty()
    }

    /// Atomically applies to the original store, returning keys in [`added`](Self::added) order.
    pub fn apply(&self, store: &mut ComponentStore) -> Result<Vec<AxiomKey>, ApplyError> {
        // Publish the cheap working copy only after all changes succeed.
        let mut copy = store.clone();
        for (key, old) in &self.removed {
            expect(&copy, *key, old)?;
            copy.remove(*key)?;
        }
        for changed in &self.changed {
            expect(&copy, changed.key, &changed.old)?;
            copy.replace(changed.key, Arc::clone(&changed.new))?;
        }
        let added = self
            .added
            .iter()
            .map(|comp| copy.insert(Arc::clone(comp)))
            .collect::<Result<Vec<_>, _>>()?;
        *store = copy;
        Ok(added)
    }
}

fn expect(store: &ComponentStore, key: AxiomKey, old: &Comp) -> Result<(), ApplyError> {
    match store.get(key) {
        Some(stored) if stored == old => Ok(()),
        _ => Err(ApplyError::Stale(key)),
    }
}

/// Matches `new` with the components of `old` by structural, then logical equality (the first two stages),
/// for versions without source locations (RDF/XML, Git revisions).
pub fn diff(old: &ComponentStore, new: impl IntoIterator<Item = Arc<Comp>>) -> DocDiff {
    diff_located(old, new.into_iter().map(|comp| (comp, None::<()>)), |_| {
        None
    })
}

/// Matches `new` with the components of `old` in all three stages: structure, without annotations, source location.
///
/// Each new component may carry a location; `old_location` gives the location of a stored one. A stored and a
/// new component left over after stages 1 and 2 match when their locations are equal.
///
/// Ties are broken deterministically, independent of the order of `new`: stage 2 prefers the stored component
/// sharing the most annotations, stage 3 one of the same kind; then the smallest key. Duplicates in `new` count
/// once; of duplicates with different locations the first one's location counts.
pub fn diff_located<L: Hash + Eq>(
    old: &ComponentStore,
    new: impl IntoIterator<Item = (Arc<Comp>, Option<L>)>,
    old_location: impl Fn(AxiomKey) -> Option<L>,
) -> DocDiff {
    diff_in(old, Scope::All, new, old_location)
}

/// Like [`diff_located`], for a new version of only part of a document (the blocks of a source text that were
/// read again after an input): `new` replaces the stored components in `scope`, the rest stays.
///
/// A new component equal to a stored one counts as unchanged wherever that one is. Only components in `scope`
/// can be matched in stages 2 and 3 or be removed.
pub fn diff_scoped<L: Hash + Eq>(
    old: &ComponentStore,
    scope: &BTreeSet<AxiomKey>,
    new: impl IntoIterator<Item = (Arc<Comp>, Option<L>)>,
    old_location: impl Fn(AxiomKey) -> Option<L>,
) -> DocDiff {
    diff_in(old, Scope::Keys(scope), new, old_location)
}

/// The stored components a diff may match in stages 2 and 3 and remove.
#[derive(Clone, Copy)]
enum Scope<'a> {
    All,
    Keys(&'a BTreeSet<AxiomKey>),
}

impl Scope<'_> {
    fn contains(self, key: AxiomKey) -> bool {
        match self {
            Scope::All => true,
            Scope::Keys(keys) => keys.contains(&key),
        }
    }

    /// The stored components in scope, by key.
    fn components<'s>(
        self,
        old: &'s ComponentStore,
    ) -> Box<dyn Iterator<Item = (AxiomKey, &'s Arc<Comp>)> + 's>
    where
        Self: 's,
    {
        match self {
            Scope::All => Box::new(old.iter_shared()),
            Scope::Keys(keys) => Box::new(
                keys.iter()
                    .filter_map(|key| old.get_shared(*key).map(|comp| (*key, comp))),
            ),
        }
    }
}

fn diff_in<L: Hash + Eq>(
    old: &ComponentStore,
    scope: Scope<'_>,
    new: impl IntoIterator<Item = (Arc<Comp>, Option<L>)>,
    old_location: impl Fn(AxiomKey) -> Option<L>,
) -> DocDiff {
    let mut matched = KeyBits::new(old.issued());

    // Stage 1: structurally equal.
    let (comps, locations): (Vec<_>, Vec<_>) = new.into_iter().unzip();
    let found = find_all(old, &comps);
    let mut unchanged = 0;
    let mut rest = Vec::new();
    for ((comp, location), found) in comps.into_iter().zip(locations).zip(found) {
        match found {
            Some(key) => {
                if matched.insert(key) {
                    unchanged += 1;
                }
            }
            None => rest.push((comp, location)),
        }
    }
    // A fixed order for the tie rules; equal neighbours are duplicates (stable sort: the first one stays).
    rest.sort_by(|a, b| a.0.cmp(&b.0));
    rest.dedup_by(|a, b| a.0 == b.0);

    // Stage 2: logically equal.
    let mut changed = Vec::new();
    let mut left = Vec::new();
    for (comp, location) in rest {
        let best = old
            .logically_equal(&comp.component)
            .filter(|key| scope.contains(*key) && !matched.contains(*key))
            .filter_map(|key| old.get_shared(key).map(|stored| (key, stored)))
            .max_by_key(|(key, stored)| (shared(&stored.ann, &comp.ann), Reverse(*key)));
        match best {
            Some((key, stored)) => {
                matched.insert(key);
                changed.push(Changed {
                    key,
                    old: Arc::clone(stored),
                    new: comp,
                    stage: MatchStage::Logical,
                });
            }
            None => left.push((comp, location)),
        }
    }

    // Stage 3: same location.
    let mut added = Vec::new();
    if left.iter().any(|(_, location)| location.is_some()) {
        let mut free: HashMap<L, Vec<(AxiomKey, &Arc<Comp>)>> = HashMap::new();
        for (key, stored) in scope.components(old) {
            if !matched.contains(key)
                && let Some(location) = old_location(key)
            {
                free.entry(location).or_default().push((key, stored));
            }
        }
        for (comp, location) in left {
            let candidates = location.and_then(|l| free.get_mut(&l));
            match candidates.and_then(|c| take_same_kind_first(c, &comp)) {
                Some((key, stored)) => {
                    matched.insert(key);
                    changed.push(Changed {
                        key,
                        old: Arc::clone(stored),
                        new: comp,
                        stage: MatchStage::Location,
                    });
                }
                None => added.push(comp),
            }
        }
    } else {
        added.extend(left.into_iter().map(|(comp, _)| comp));
    }

    let removed = scope
        .components(old)
        .filter(|(key, _)| !matched.contains(*key))
        .map(|(key, stored)| (key, Arc::clone(stored)))
        .collect();
    changed.sort_by_key(|c| c.key);
    DocDiff {
        unchanged,
        changed,
        removed,
        added,
    }
}

/// Keep small reparses on the calling thread.
const PARALLEL_FROM: usize = 16_384;

/// Structural lookup per component. Large inputs parallelize hashing while preserving input order.
fn find_all(old: &ComponentStore, comps: &[Arc<Comp>]) -> Vec<Option<AxiomKey>> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    if comps.len() < PARALLEL_FROM || threads < 2 {
        return comps.iter().map(|comp| old.find(comp)).collect();
    }
    let chunk = comps.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let parts: Vec<_> = comps
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || part.iter().map(|comp| old.find(comp)).collect::<Vec<_>>())
            })
            .collect();
        parts
            .into_iter()
            .flat_map(|part| {
                part.join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    })
}

/// Removes and returns the first candidate (smallest key) of the same kind as `comp`, else the first one.
fn take_same_kind_first<'a>(
    candidates: &mut Vec<(AxiomKey, &'a Arc<Comp>)>,
    comp: &Comp,
) -> Option<(AxiomKey, &'a Arc<Comp>)> {
    let kind = comp.kind();
    let at = candidates
        .iter()
        .position(|(_, stored)| stored.kind() == kind)
        .or(if candidates.is_empty() { None } else { Some(0) })?;
    Some(candidates.remove(at))
}

fn shared(a: &Annotations, b: &Annotations) -> usize {
    let (small, large) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    small.iter().filter(|x| large.contains(x)).count()
}

/// A set of keys below a bound, one bit each.
struct KeyBits(Vec<u64>);

impl KeyBits {
    fn new(bound: u64) -> KeyBits {
        KeyBits(vec![0; bound.div_ceil(64) as usize])
    }

    /// Adds `key`; `false` if it was there already.
    fn insert(&mut self, key: AxiomKey) -> bool {
        let (word, bit) = Self::at(key);
        let Some(w) = self.0.get_mut(word) else {
            // Not issued by the store; cannot happen for keys the store returned.
            return false;
        };
        let new = *w & bit == 0;
        *w |= bit;
        new
    }

    fn contains(&self, key: AxiomKey) -> bool {
        let (word, bit) = Self::at(key);
        self.0.get(word).is_some_and(|w| w & bit != 0)
    }

    fn at(key: AxiomKey) -> (usize, u64) {
        let raw = key.raw();
        ((raw / 64) as usize, 1 << (raw % 64))
    }
}
