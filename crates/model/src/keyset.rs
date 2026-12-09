//! A persistent ordered set that stores a single element inline.

use imbl::OrdSet;

/// A non-empty ordered set. Most index entries hold a single key; a persistent set for each of them would cost
/// a tree node, so one element is kept inline and only two or more go into an [`OrdSet`].
///
/// `Many` always holds at least two elements, so equal sets have the same representation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum KeySet<T: Ord + Clone> {
    One(T),
    Many(OrdSet<T>),
}

impl<T: Ord + Clone> KeySet<T> {
    /// Adds `value`.
    pub(crate) fn insert(&mut self, value: T) {
        match self {
            KeySet::One(one) if *one == value => {}
            KeySet::One(one) => {
                *self = KeySet::Many(OrdSet::from_iter([one.clone(), value]));
            }
            KeySet::Many(many) => {
                many.insert(value);
            }
        }
    }

    /// The set of `values`, which are sorted and distinct; `None` if there are none.
    pub(crate) fn from_sorted(values: Vec<T>) -> Option<KeySet<T>> {
        match values.len() {
            0 => None,
            1 => values.into_iter().next().map(KeySet::One),
            _ => Some(KeySet::Many(OrdSet::from(values))),
        }
    }

    /// Removes `value`; `true` if the set would be empty now, in which case the caller drops it.
    pub(crate) fn remove(&mut self, value: &T) -> bool {
        match self {
            KeySet::One(one) => one == value,
            KeySet::Many(many) => {
                many.remove(value);
                if many.len() == 1
                    && let Some(last) = many.get_min()
                {
                    *self = KeySet::One(last.clone());
                }
                false
            }
        }
    }

    pub(crate) fn first(&self) -> Option<&T> {
        match self {
            KeySet::One(one) => Some(one),
            KeySet::Many(many) => many.get_min(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            KeySet::One(_) => 1,
            KeySet::Many(many) => many.len(),
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &T> {
        let (one, many) = match self {
            KeySet::One(one) => (Some(one), None),
            KeySet::Many(many) => (None, Some(many)),
        };
        one.into_iter().chain(many.into_iter().flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::KeySet;

    fn items(set: &KeySet<u32>) -> Vec<u32> {
        set.iter().copied().collect()
    }

    #[test]
    fn keyset_normalizes() {
        let mut set = KeySet::One(2);
        set.insert(2);
        assert_eq!(set, KeySet::One(2));
        set.insert(1);
        set.insert(3);
        assert_eq!(items(&set), vec![1, 2, 3]);
        assert_eq!(set.first(), Some(&1));
        assert!(!set.remove(&1));
        assert!(!set.remove(&3));
        assert_eq!(set, KeySet::One(2), "a single element is inline again");
        assert!(!set.remove(&5));
        assert!(set.remove(&2));
    }
}
