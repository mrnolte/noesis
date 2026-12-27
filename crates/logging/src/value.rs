//! What a field of the log may hold.

use std::any::Any;
use std::collections::BTreeSet;
use std::fmt::{self, Formatter, Write as _};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use camino::{Utf8Path, Utf8PathBuf};

/// Stands in the log for a text that may hold content.
pub const HIDDEN: &str = "…";

/// As many items of a list are written; the rest is counted.
const LISTED: usize = 10;

/// A value the log may hold: nothing in it comes from the text of a file or from what the user typed.
///
/// Never implement it by the `Debug` or `Display` of something that holds such text; write [`HIDDEN`] in its place.
#[diagnostic::on_unimplemented(
    message = "`{Self}` may not go into the log",
    note = "text made at run time may hold content of a file: log its kind, its length or its place"
)]
pub trait LogValue {
    /// Writes the value.
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result;
}

/// A value as the log writes it.
pub struct Shown<'a, T: ?Sized>(pub &'a T);

impl<T: LogValue + ?Sized> fmt::Display for Shown<'_, T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.0.log(f)
    }
}

/// What a text was made from: worded again in other languages, and in the log.
pub trait Origin: Any + Send + Sync + LogValue {}

impl<T: Any + Send + Sync + LogValue> Origin for T {}

/// By their `Display`: numbers and the like, which hold no text.
macro_rules! displayed {
    ($($type:ty),*) => {
        $(impl LogValue for $type {
            fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(self, f)
            }
        })*
    };
}

displayed!(bool, u8, u16, u32, u64, usize, i32, i64);

/// A text fixed in the code.
impl LogValue for &'static str {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self)
    }
}

impl<T: LogValue + ?Sized> LogValue for &T {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        T::log(self, f)
    }
}

impl<T: LogValue + ?Sized> LogValue for Arc<T> {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        T::log(self, f)
    }
}

impl<T: LogValue + ?Sized> LogValue for Box<T> {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        T::log(self, f)
    }
}

impl<T: LogValue> LogValue for Option<T> {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Some(value) => value.log(f),
            None => f.write_str("none"),
        }
    }
}

impl LogValue for Duration {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{self:.1?}")
    }
}

impl LogValue for Range<usize> {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}..{}", self.start, self.end)
    }
}

/// `text` on one line: a control character would break the line of the log.
fn on_one_line(text: &str, f: &mut Formatter<'_>) -> fmt::Result {
    text.chars()
        .try_for_each(|c| f.write_char(if c.is_control() { '\u{FFFD}' } else { c }))
}

impl LogValue for Utf8Path {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        on_one_line(self.as_str(), f)
    }
}

impl LogValue for Utf8PathBuf {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.as_path().log(f)
    }
}

impl LogValue for Path {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        on_one_line(&self.to_string_lossy(), f)
    }
}

impl LogValue for PathBuf {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.as_path().log(f)
    }
}

/// The words of the system; of an error made elsewhere only its kind, as its words may quote what was read.
impl LogValue for std::io::Error {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if self.raw_os_error().is_some() {
            on_one_line(&self.to_string(), f)
        } else {
            fmt::Display::fmt(&self.kind(), f)
        }
    }
}

fn list<T: LogValue>(
    items: impl ExactSizeIterator<Item = T>,
    f: &mut Formatter<'_>,
) -> fmt::Result {
    let more = items.len().saturating_sub(LISTED);
    f.write_char('[')?;
    for (at, item) in items.take(LISTED).enumerate() {
        if at > 0 {
            f.write_str(", ")?;
        }
        item.log(f)?;
    }
    if more > 0 {
        write!(f, ", and {more} more")?;
    }
    f.write_char(']')
}

impl<T: LogValue> LogValue for [T] {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        list(self.iter(), f)
    }
}

impl<T: LogValue> LogValue for Vec<T> {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.as_slice().log(f)
    }
}

impl<T: LogValue> LogValue for BTreeSet<T> {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        list(self.iter(), f)
    }
}

/// A text that should be an IRI, made with [`iri`].
#[derive(Clone, Copy)]
pub struct Iri<'a>(&'a str);

/// `text` as an IRI for the log: what is none (it lacks a scheme or has characters no IRI has) is [`HIDDEN`].
pub fn iri(text: &str) -> Iri<'_> {
    Iri(text)
}

impl LogValue for Iri<'_> {
    fn log(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let scheme = self.0.split_once(':').is_some_and(|(scheme, _)| {
            scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        });
        let foreign = |c: char| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '<' | '>' | '"' | '{' | '}' | '|' | '\\' | '^' | '`')
        };
        f.write_str(if scheme && !self.0.contains(foreign) {
            self.0
        } else {
            HIDDEN
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(value: impl LogValue) -> String {
        Shown(&value).to_string()
    }

    #[test]
    fn text_made_at_run_time_is_no_log_value() {
        /// Chosen if `T` is no [`LogValue`]; with one, the call below fits both and does not compile.
        trait Unless<A> {
            fn holds() {}
        }
        impl<T: ?Sized> Unless<()> for T {}
        struct Is;
        impl<T: ?Sized + LogValue> Unless<Is> for T {}
        <String as Unless<_>>::holds();
        <str as Unless<_>>::holds();
        <std::borrow::Cow<'static, str> as Unless<_>>::holds();
        <Box<str> as Unless<_>>::holds();
        <Arc<str> as Unless<_>>::holds();
        <Vec<String> as Unless<_>>::holds();
        <Option<String> as Unless<_>>::holds();
        <char as Unless<_>>::holds();
        <Box<dyn std::error::Error> as Unless<_>>::holds();
    }

    #[test]
    fn a_text_that_is_no_iri_is_hidden() {
        assert_eq!(shown(iri("http://e.org/a#B")), "http://e.org/a#B");
        assert_eq!(shown(iri("urn:x:y")), "urn:x:y");
        for text in [
            "a label",
            "note: a comment",
            "http://e/a b",
            "x:\"lit\"",
            "",
            "ä:b",
        ] {
            assert_eq!(shown(iri(text)), HIDDEN, "{text}");
        }
    }

    #[test]
    fn an_error_made_elsewhere_tells_only_its_kind() {
        let parser = std::io::Error::new(std::io::ErrorKind::InvalidData, "found \"secret\"");
        assert_eq!(shown(parser), "invalid data");
        let system = std::io::Error::from_raw_os_error(2);
        let words = system.to_string();
        assert_eq!(shown(system), words);
    }

    #[test]
    fn long_lists_are_counted_and_paths_stay_on_one_line() {
        assert_eq!(shown(vec![1_u32, 2]), "[1, 2]");
        assert_eq!(
            shown((0..12_u32).collect::<Vec<_>>()),
            "[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, and 2 more]"
        );
        assert_eq!(shown(Path::new("a\nb.ttl")), "a\u{FFFD}b.ttl");
        assert_eq!(shown(Duration::from_micros(1_234)), "1.2ms");
        assert_eq!(shown(None::<u32>), "none");
    }
}
