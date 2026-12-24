//! Cycles of the class hierarchy.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use model::{AxiomId, Iri};

use super::{finding, representative};
use crate::engine::Analysis;
use crate::finding::{Finding, FindingKind, Target};
use crate::rule::ids;

/// The rule a cycle breaks (P06).
pub(super) const CYCLE_RULE: &str = ids::MODELING_CLASS_CYCLE;

/// A cycle of named `SubClassOf` edges through `class`, starting at its smallest member; `None` if there is none.
pub(crate) fn cycle(analysis: &Analysis, class: &Iri) -> Option<Vec<Iri>> {
    let supers = &analysis.index.supers;
    supers.get(class)?;
    let mut parent: HashMap<&Iri, &Iri> = HashMap::new();
    let mut queue: VecDeque<&Iri> = VecDeque::new();
    queue.push_back(class);
    while let Some(at) = queue.pop_front() {
        for sup in supers.get(at).into_iter().flat_map(|m| m.keys()) {
            if sup == class {
                let mut path = vec![at.clone()];
                let mut node = at;
                while node != class {
                    node = parent.get(node)?;
                    path.push(node.clone());
                }
                path.reverse();
                // `path` runs from `class` along sub → sup edges to the last class before `class`.
                let start = path
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1.cmp(b.1))
                    .map(|(i, _)| i)
                    .unwrap_or_default();
                path.rotate_left(start);
                return Some(path);
            }
            if !parent.contains_key(sup) && sup != class {
                parent.insert(sup, at);
                queue.push_back(sup);
            }
        }
    }
    None
}

/// The classes on a cycle together with one of `from`: the strongly connected components of `supers` with more than
/// one class that hold one of them, in one pass over the edges `from` reaches.
pub(crate) fn classes_in_cycles(
    supers: &HashMap<Iri, BTreeMap<Iri, BTreeSet<AxiomId>>>,
    from: &BTreeSet<Iri>,
) -> Vec<Iri> {
    fn targets<'a>(
        supers: &'a HashMap<Iri, BTreeMap<Iri, BTreeSet<AxiomId>>>,
        class: &Iri,
    ) -> Box<dyn Iterator<Item = &'a Iri> + 'a> {
        Box::new(supers.get(class).into_iter().flat_map(|m| m.keys()))
    }
    let mut out = Vec::new();
    // The order in which a class was reached, and the earliest one on the stack it leads back to.
    let mut order: HashMap<&Iri, usize> = HashMap::new();
    let mut low: HashMap<&Iri, usize> = HashMap::new();
    let mut open: Vec<&Iri> = Vec::new();
    let mut is_open: HashSet<&Iri> = HashSet::new();
    for root in from {
        if order.contains_key(root) {
            continue;
        }
        let mut path = vec![(root, targets(supers, root))];
        while let Some((class, rest)) = path.last_mut() {
            let class = *class;
            if !order.contains_key(class) {
                let at = order.len();
                order.insert(class, at);
                low.insert(class, at);
                open.push(class);
                is_open.insert(class);
            }
            if let Some(next) = rest.next() {
                if !order.contains_key(next) {
                    path.push((next, targets(supers, next)));
                } else if is_open.contains(next) {
                    let reached = order[next].min(low[class]);
                    low.insert(class, reached);
                }
                continue;
            }
            path.pop();
            if let Some((below, _)) = path.last() {
                let reached = low[class].min(low[below]);
                low.insert(below, reached);
            }
            if low[class] == order[class] {
                let start = open.iter().rposition(|c| *c == class).unwrap_or_default();
                let component = open.split_off(start);
                for member in &component {
                    is_open.remove(member);
                }
                if component.len() > 1 && component.iter().any(|c| from.contains(*c)) {
                    out.extend(component.into_iter().cloned());
                }
            }
        }
    }
    out
}

/// The finding of the cycle `members` (sub → sup edges in order, the last back to the first).
pub(crate) fn cycle_findings(analysis: &Analysis, members: &[Iri]) -> Vec<Finding> {
    let project = &analysis.context().project;
    let mut axioms = Vec::new();
    for (at, sub) in members.iter().enumerate() {
        let sup = &members[(at + 1) % members.len()];
        if let Some(id) = analysis
            .index
            .supers
            .get(sub)
            .and_then(|m| m.get(sup))
            .and_then(|ids| representative(ids, |id| project.contains(&id.doc)))
        {
            axioms.push(*id);
        }
    }
    if axioms.len() != members.len()
        || !axioms
            .iter()
            .any(|id| analysis.context().project.contains(&id.doc))
    {
        return Vec::new();
    }
    vec![finding(
        CYCLE_RULE,
        members
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("|"),
        axioms
            .iter()
            .zip(members.iter().cycle().skip(1))
            .map(|(id, sup)| Target::Component {
                id: *id,
                iri: Some(sup.clone()),
            })
            .collect(),
        FindingKind::Cycle {
            classes: members.to_vec(),
            axioms,
        },
    )]
}
