//! The words of a name, one rule for the checks that read names and for the names Noesis makes.

/// The words of `name`: split at white space, `_`, `-` and `.` (but for a `.` between digits, `1.2`), and in
/// each part at camelCase boundaries (`cuttingTool` → `cutting`, `Tool`; `HTTPServer` → `HTTP`, `Server`).
/// Digits stay with the word before them (`HTTP2Server` → `HTTP2`, `Server`), and a percent escape is one character.
pub fn words(name: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for part in parts(name) {
        let chars: Vec<(usize, char)> = part.char_indices().collect();
        let mut start = 0;
        for (i, &(at, c)) in chars.iter().enumerate() {
            if i == 0 || !c.is_uppercase() || in_escape(&chars, i) {
                continue;
            }
            let before = chars[i - 1].1;
            let next_lower = chars.get(i + 1).is_some_and(|&(_, n)| n.is_lowercase());
            if before.is_lowercase()
                || (before.is_numeric() && chars[..i].iter().any(|(_, p)| p.is_alphabetic()))
                || (before.is_uppercase() && next_lower)
            {
                out.push(&part[start..at]);
                start = at;
            }
        }
        out.push(&part[start..]);
    }
    out.retain(|w| !w.is_empty());
    out
}

/// Whether the character `i` of `chars` is one of the two digits of a percent escape.
fn in_escape(chars: &[(usize, char)], i: usize) -> bool {
    (1..=2).any(|back| {
        i >= back
            && matches!(chars[i - back..], [(_, '%'), (_, a), (_, b), ..]
                if a.is_ascii_hexdigit() && b.is_ascii_hexdigit())
    })
}

/// `name` split at the separators of [`words`].
fn parts(name: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = name.char_indices().collect();
    let mut out = Vec::new();
    let mut start = 0;
    for (i, &(at, c)) in chars.iter().enumerate() {
        let separator = c.is_whitespace()
            || matches!(c, '_' | '-')
            || (c == '.'
                && !(i > 0
                    && chars[i - 1].1.is_ascii_digit()
                    && chars.get(i + 1).is_some_and(|(_, n)| n.is_ascii_digit())));
        if separator {
            out.push(&name[start..at]);
            start = at + c.len_utf8();
        }
    }
    out.push(&name[start..]);
    out
}

/// `text` with its percent escapes decoded; `None` if a `%` lacks two hex digits or the bytes are no UTF-8.
pub fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            if !hex.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(text.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Whether `word` is an acronym: at least two capitals and no small letter.
pub fn is_acronym(word: &str) -> bool {
    word.chars().filter(|c| c.is_uppercase()).count() >= 2 && !word.chars().any(char::is_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_split_acronyms_and_keep_digits() {
        assert_eq!(words("hasPartOf_x"), ["has", "Part", "Of", "x"]);
        assert_eq!(words("HTTPServer"), ["HTTP", "Server"]);
        assert_eq!(words("area51Zone"), ["area51", "Zone"]);
        assert_eq!(words("GO_0008150"), ["GO", "0008150"]);
        assert_eq!(words("cutting tool"), ["cutting", "tool"]);
        assert_eq!(words("CuttingTool"), ["Cutting", "Tool"]);
        assert_eq!(words("has_part-of  x"), ["has", "part", "of", "x"]);
        assert_eq!(words("Tool2Holder"), ["Tool2", "Holder"]);
        assert_eq!(words("press 7"), ["press", "7"]);
        assert_eq!(words("Dr. Smith"), ["Dr", "Smith"]);
        assert_eq!(words("kebab-case"), ["kebab", "case"]);
        assert_eq!(words("ÄußereHülle"), ["Äußere", "Hülle"]);
        assert!(words(" _-. ").is_empty());
        assert_eq!(words("HTTP2Server"), ["HTTP2", "Server"]);
        assert_eq!(words("ISO8601Date"), ["ISO8601", "Date"]);
        assert_eq!(words("3DModel"), ["3D", "Model"]);
        assert_eq!(words("Version 1.2"), ["Version", "1.2"]);
        assert_eq!(words("v1.2"), ["v1.2"]);
        assert_eq!(
            words(
                "end.
next	one"
            ),
            ["end", "next", "one"]
        );
        assert_eq!(words("𝔸lpha𝔹eta"), ["𝔸lpha", "𝔹eta"]);
        // An escape stands for one character.
        assert_eq!(words("ratio%2FInput"), ["ratio%2F", "Input"]);
        assert_eq!(words("gr%C3%B6%C3%9FeA"), ["gr%C3%B6%C3%9Fe", "A"]);
        assert!(is_acronym("HTTP2") && !is_acronym("Http") && !is_acronym("A"));
    }
}
