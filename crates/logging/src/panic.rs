//! What of the text of a panic may go into the log.

use std::any::Any;

/// The panics of the standard library whose text is made at run time and says nothing of the values at hand; `#` is a
/// number, `*` the end, which is left out as it may hold content.
const KNOWN: &[&str] = &[
    "index out of bounds: the len is # but the index is #",
    "range start index # out of range for slice of length #",
    "range end index # out of range for slice of length #",
    "slice index starts at # but ends at #",
    "called `Result::unwrap()` on an `Err` value*",
    "called `Result::unwrap_err()` on an `Ok` value*",
    "called `Result::expect_err()` on an `Ok` value*",
    "assertion `left == right` failed*",
    "assertion `left != right` failed*",
    "insertion index (is #) should be <= len (is #)",
    "removal index (is #) should be < len (is #)",
    "swap_remove index (is #) should be < len (is #)",
    "byte index # is not a char boundary*",
    "byte index # is out of bounds*",
    "start byte index # is not a char boundary*",
    "end byte index # is not a char boundary*",
];

/// The text of a panic for the log: one fixed in the code, or a known one of the standard library without the values
/// it quotes. Any other may hold content, so it is only said that there is one; the place tells which it was.
pub fn panic_text(payload: &(dyn Any + Send)) -> String {
    if let Some(fixed) = payload.downcast_ref::<&'static str>() {
        return (*fixed).to_owned();
    }
    let Some(text) = payload.downcast_ref::<String>() else {
        return "(no text)".to_owned();
    };
    KNOWN
        .iter()
        .find_map(|known| fits(text, known))
        .unwrap_or("(text left out)")
        .to_owned()
}

/// The part of `text` that `known` covers, if it does.
fn fits<'t>(text: &'t str, known: &str) -> Option<&'t str> {
    let (known, open) = match known.strip_suffix('*') {
        Some(known) => (known, true),
        None => (known, false),
    };
    let mut rest = text;
    for (at, part) in known.split('#').enumerate() {
        if at > 0 {
            let digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
            if digits.len() == rest.len() {
                return None;
            }
            rest = digits;
        }
        rest = rest.strip_prefix(part)?;
    }
    (open || rest.is_empty()).then(|| &text[..text.len() - rest.len()])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The log text of the panic of `f`.
    fn text(f: impl FnOnce() + std::panic::UnwindSafe) -> String {
        match std::panic::catch_unwind(f) {
            Ok(()) => panic!("it does not panic"),
            Err(payload) => panic_text(payload.as_ref()),
        }
    }

    #[test]
    fn a_panic_never_tells_a_value() {
        let secret = String::from("grüner secret");
        let of = |f: &dyn Fn()| text(std::panic::AssertUnwindSafe(f));
        assert_eq!(of(&|| panic!("fixed in the code")), "fixed in the code");
        assert_eq!(of(&|| panic!("found {secret}")), "(text left out)");
        assert_eq!(
            of(&|| {
                let failed: Result<(), String> = std::hint::black_box(Err(secret.clone()));
                #[allow(clippy::unwrap_used)]
                failed.unwrap();
            }),
            "called `Result::unwrap()` on an `Err` value"
        );
        assert_eq!(
            of(&|| assert_eq!(secret, "")),
            "assertion `left == right` failed"
        );
        let cut = of(&|| drop(secret[..3].to_owned()));
        assert!(!cut.contains("secret"), "{cut}");
        assert_eq!(
            of(&|| assert!(secret.as_bytes()[secret.len()] > 0)),
            "index out of bounds: the len is 14 but the index is 14"
        );
        assert_eq!(of(&|| std::panic::panic_any(7)), "(no text)");
    }

    #[test]
    fn a_known_text_with_more_behind_it_is_left_out() {
        let known = "index out of bounds: the len is # but the index is #";
        assert_eq!(
            fits(
                "index out of bounds: the len is 1 but the index is 2 secret",
                known
            ),
            None
        );
        assert_eq!(
            fits(
                "index out of bounds: the len is x but the index is 2",
                known
            ),
            None
        );
    }
}
