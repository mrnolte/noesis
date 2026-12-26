//! What the settings `[new_entities]` say, read, and the numbers they give.

use std::ops::RangeInclusive;

use model::EntityKind;
use model::wellformed::is_absolute_iri;
use settings::{At, Layer, Settings, options};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// The names of the kinds in tables of the settings.
const KINDS: [(&str, EntityKind); 6] = [
    ("class", EntityKind::Class),
    ("object_property", EntityKind::ObjectProperty),
    ("data_property", EntityKind::DataProperty),
    ("annotation_property", EntityKind::AnnotationProperty),
    ("individual", EntityKind::NamedIndividual),
    ("datatype", EntityKind::Datatype),
];

/// The kinds with their names in tables of the settings.
pub(crate) fn kinds() -> impl Iterator<Item = (&'static str, EntityKind)> {
    KINDS.into_iter()
}

/// The kind the settings call `name`.
pub(crate) fn kind_named(name: &str) -> Option<EntityKind> {
    KINDS
        .iter()
        .find(|(own, _)| *own == name)
        .map(|(_, kind)| *kind)
}

/// The entry of the table `map` for `kind`.
pub(crate) fn for_kind(map: &[(String, String)], kind: EntityKind) -> Option<&str> {
    map.iter()
        .find(|(name, _)| kind_named(name) == Some(kind))
        .map(|(_, value)| value.as_str())
}

/// The time now as an `xsd:dateTime` in UTC, in whole seconds.
pub(crate) fn now() -> String {
    // Only a year of five digits has no such form.
    written(OffsetDateTime::now_utc()).unwrap_or_default()
}

fn written(time: OffsetDateTime) -> Option<String> {
    time.replace_nanosecond(0).ok()?.format(&Rfc3339).ok()
}

/// Whether `text` is a time as [`now`] writes it.
pub(crate) fn is_time(text: &str) -> bool {
    let read = OffsetDateTime::parse(text, &Rfc3339).ok();
    text.ends_with('Z') && read.and_then(written).as_deref() == Some(text)
}

/// The most digits a number has: with them every number and the one after it fit in 64 bits.
const MOST_DIGITS: usize = 18;

/// The first ID of new entities: what stands before the number, how many digits it has and where counting starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FirstId {
    prefix: String,
    digits: usize,
    start: u64,
}

impl FirstId {
    /// The first ID `text`: the digits at its end after some text that an IRI takes; `None` for another text.
    pub(crate) fn parse(text: &str) -> Option<FirstId> {
        let prefix = text.trim_end_matches(|c: char| c.is_ascii_digit());
        let number = text.strip_prefix(prefix)?;
        let fits = !prefix.is_empty()
            && (1..=MOST_DIGITS).contains(&number.len())
            && is_absolute_iri(&format!("http://example.org/{text}"));
        if !fits {
            return None;
        }
        Some(FirstId {
            prefix: prefix.to_owned(),
            digits: number.len(),
            start: number.parse().ok()?,
        })
    }

    /// The ID with the number `number`.
    pub(crate) fn with(&self, number: u64) -> String {
        format!("{}{number:0digits$}", self.prefix, digits = self.digits)
    }

    /// The greatest number its digits hold.
    fn greatest(&self) -> u64 {
        10_u64
            .checked_pow(u32::try_from(self.digits).unwrap_or(u32::MAX))
            .map_or(u64::MAX, |beyond| beyond - 1)
    }

    /// The numbers it has in `iris`, those in `namespace` that go on with its text and then digits alone, however many.
    fn taken<'a>(
        &self,
        namespace: &str,
        iris: impl Iterator<Item = &'a str>,
    ) -> impl Iterator<Item = u64> {
        let before = format!("{namespace}{}", self.prefix);
        iris.filter_map(move |iri| {
            let number = iri.strip_prefix(before.as_str())?;
            let digits = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
            // One that is too great for 64 bits is beyond every scheme too.
            digits.then(|| number.parse().ok())?
        })
    }
}

/// The numbers one person gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NumberRange(RangeInclusive<u64>);

impl NumberRange {
    /// The range `text`, `2000-2999`; `None` for another text and for one that ends before it begins.
    pub(crate) fn parse(text: &str) -> Option<NumberRange> {
        let (from, to) = text.split_once('-')?;
        let number = |text: &str| {
            let text = text.trim();
            let fits =
                (1..=MOST_DIGITS).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
            fits.then(|| text.parse::<u64>().ok())?
        };
        let (from, to) = (number(from)?, number(to)?);
        (from <= to).then_some(NumberRange(from..=to))
    }
}

/// The number after the greatest of `taken`, from the start of `first` on; within `range`, only what lies in it counts.
/// `None` if there is none left: a gap may have had a meaning before, so none is filled.
fn next_number(
    first: &FirstId,
    range: Option<&NumberRange>,
    taken: impl Iterator<Item = u64>,
) -> Option<u64> {
    let all = 0..=u64::MAX;
    let range = range.map_or(&all, |range| &range.0);
    let last = first.greatest().min(*range.end());
    let greatest = taken
        .filter(|number| *number <= last && range.contains(number))
        .max();
    let next = greatest
        .map_or(0, |number| number + 1)
        .max(first.start)
        .max(*range.start());
    (next <= last).then_some(next)
}

/// How new entities are numbered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Numbering {
    /// The first ID unless `firsts` says otherwise.
    first: Option<String>,
    /// The first ID per ontology: key ontology IRI, file name or name without extension.
    firsts: Vec<(String, String)>,
    /// The ontologies whose first ID does not read, by the same keys; `None` if the table does not read.
    unread: Option<Vec<String>>,
    /// The numbers of this person, as written; `Err` if a file says something of them that does not read. Without
    /// them, the numbers of others would be given.
    range: Result<Option<String>, ()>,
}

/// Why there is no next number.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NoNumber {
    /// The settings name no first ID that reads.
    NoFirstId,
    /// The range of this person does not read.
    UnreadRange,
    /// Nothing is left in this range.
    FullRange(String),
    /// Nothing is left after this ID, the last its digits hold.
    UsedUp(String),
}

impl Numbering {
    /// What `settings` say of it; `None` if new entities are named.
    pub(crate) fn from_settings(settings: &Settings) -> Option<Numbering> {
        if !settings.get(&options::NEW_ENTITIES_AUTO_ID) {
            return None;
        }
        let range = settings.get(&options::NEW_ENTITIES_ID_RANGE);
        let unread_range = range.is_none()
            && settings.files().iter().any(|file| {
                file.problems_of(options::NEW_ENTITIES_ID_RANGE.key())
                    .next()
                    .is_some()
                    || (file.layer() == Layer::ProjectLocal
                        && !file.is_newer()
                        && (file.locked_by().is_some()
                            || file.problems_of("new_entities").next().is_some()))
            });
        // Only the project's file gives first IDs; in another they have no effect, wrong or not.
        let mut unread = Some(Vec::new());
        for problem in settings
            .files()
            .iter()
            .filter(|file| file.layer() == Layer::Project)
            .flat_map(|file| file.problems_of(options::NEW_ENTITIES_FIRST_IDS.key()))
        {
            match &problem.at {
                At::Key(name) => unread.iter_mut().for_each(|keys| keys.push(name.clone())),
                _ => unread = None,
            }
        }
        Some(Numbering {
            first: settings.get(&options::NEW_ENTITIES_FIRST_ID),
            firsts: settings.get(&options::NEW_ENTITIES_FIRST_IDS),
            unread,
            range: if unread_range { Err(()) } else { Ok(range) },
        })
    }

    /// The next ID in `namespace` for the ontology that `is_named` tells by a key, where `iris` are those in use.
    pub(crate) fn next_id<'a>(
        &self,
        is_named: impl Fn(&str) -> bool,
        namespace: &str,
        iris: impl Iterator<Item = &'a str>,
    ) -> Result<String, NoNumber> {
        let unread = match &self.unread {
            Some(keys) => keys.iter().any(|key| is_named(key)),
            None => true,
        };
        if unread {
            return Err(NoNumber::NoFirstId);
        }
        let own = self.firsts.iter().find(|(key, _)| is_named(key));
        let first = own
            .map(|(_, first)| first)
            .or(self.first.as_ref())
            .and_then(|text| FirstId::parse(text))
            .ok_or(NoNumber::NoFirstId)?;
        let written = self.range.as_ref().map_err(|()| NoNumber::UnreadRange)?;
        let range = match written {
            Some(text) => Some(NumberRange::parse(text).ok_or(NoNumber::UnreadRange)?),
            None => None,
        };
        let taken = first.taken(namespace, iris);
        next_number(&first, range.as_ref(), taken)
            .map(|number| first.with(number))
            .ok_or_else(|| match written {
                Some(range) => NoNumber::FullRange(range.clone()),
                None => NoNumber::UsedUp(first.with(first.greatest())),
            })
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn a_first_id_has_text_and_then_digits() {
        let first = FirstId::parse("GO_v2_0070").unwrap_or_else(|| panic!("reads"));
        assert_eq!((first.digits, first.start), (4, 70));
        assert_eq!(first.with(7), "GO_v2_0007");
        let most = "9".repeat(MOST_DIGITS);
        assert!(FirstId::parse(&format!("A{most}")).is_some());
        for text in [
            "",
            "A",
            "12",
            "A1b",
            "A٣",
            "a b1",
            "a<1",
            &format!("A{most}9"),
        ] {
            assert_eq!(FirstId::parse(text), None, "{text}");
        }
    }

    #[test]
    fn a_range_goes_from_one_number_to_another() {
        assert_eq!(NumberRange::parse("7-7"), Some(NumberRange(7..=7)));
        assert_eq!(
            NumberRange::parse(" 0010 - 20 "),
            Some(NumberRange(10..=20))
        );
        for text in [
            "",
            "-",
            "5",
            "5-",
            "-5",
            "6-5",
            "1-2-3",
            "a-b",
            "+1-2",
            "1-9999999999999999999",
        ] {
            assert_eq!(NumberRange::parse(text), None, "{text}");
        }
    }

    proptest! {
        /// Whatever is taken, the next number is free, fits in the digits and the range and is not before the start.
        #[test]
        fn any_next_number_is_free_and_fits(
            taken in proptest::collection::vec(prop_oneof![0_u64..1200, 0_u64..=u64::MAX], 0..40),
            start in 0_u64..1000,
            digits in 3_usize..5,
            range in proptest::option::of((0_u64..1200, 0_u64..300)),
        ) {
            let first = FirstId::parse(&format!("A{start:0digits$}"))
                .ok_or_else(|| TestCaseError::fail("reads"))?;
            let range = range.map(|(from, more)| NumberRange(from..=from + more));
            // As the documents have them, in digits of any length.
            let iris: Vec<String> = taken
                .iter()
                .enumerate()
                .map(|(at, n)| format!("http://e/A{n:0width$}", width = at % 25))
                .collect();
            let next = next_number(
                &first,
                range.as_ref(),
                first.taken("http://e/", iris.iter().map(String::as_str)),
            );
            let within = |n: u64| range.as_ref().is_none_or(|range| range.0.contains(&n));
            match next {
                Some(n) => {
                    prop_assert!(!taken.contains(&n));
                    prop_assert!(n >= start && within(n));
                    prop_assert_eq!(first.with(n).len(), 1 + digits);
                    let made = format!("http://e/{}", first.with(n));
                    prop_assert!(!iris.contains(&made));
                }
                // Then the last one is taken, or the range has none from the start on.
                None => {
                    let last = range.as_ref().map_or(u64::MAX, |range| *range.0.end()).min(first.greatest());
                    prop_assert!(taken.contains(&last) || last < start || !within(last));
                }
            }
        }
    }
}
