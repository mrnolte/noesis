//! Statements written twice: a Turtle statement or an RDF/XML node element below the root with the same text as an
//! earlier one, under the same prefixes and base. Both read as the same triples, and a blank node in them is one
//! anonymous individual, not two, because its name comes from the text of its statement.

use std::ops::Range;

use crate::blocks::{Block, BlockKind};
use crate::text::Text;

/// A statement with the same text as an earlier one, under the same bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateStatement {
    /// The statement written again.
    pub range: Range<usize>,
    /// The first statement with its text.
    pub first: Range<usize>,
}

/// What a directive binds.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Binding {
    Prefix(String),
    Base,
    /// A directive that does not read: it may bind anything.
    Unknown,
}

/// The statements of `blocks` written again, in text order; `hash` gives the hash of the text of a block by its
/// index. Blocks overlapping `broken` do not count.
pub(crate) fn duplicate_statements(
    text: &Text,
    blocks: &[Block],
    hash: impl Fn(usize) -> u64,
    broken: &[Range<usize>],
) -> Vec<DuplicateStatement> {
    let mut directives: Vec<(Binding, String)> = Vec::new();
    // The statements outside broken regions: the hash of their text, their range and how many directives came
    // before them. Both lists are in text order.
    let mut statements: Vec<(u64, Range<usize>, usize)> = Vec::new();
    let mut broken = broken.iter().peekable();
    for (index, block) in blocks.iter().enumerate() {
        match block.kind {
            BlockKind::Directive => directives.push(directive(&text.slice(block.range.clone()))),
            BlockKind::Statement | BlockKind::Element => {
                let range = block.range.clone();
                while broken.next_if(|r| r.end <= range.start).is_some() {}
                if broken.peek().is_some_and(|r| r.start < range.end) {
                    continue;
                }
                statements.push((hash(index), range, directives.len()));
            }
            _ => {}
        }
    }
    // Equal texts have equal hashes: sorted by hash, then by place, only runs of equal hashes are read.
    let mut order: Vec<usize> = (0..statements.len()).collect();
    order.sort_unstable_by_key(|&i| (statements[i].0, i));
    let mut out = Vec::new();
    for run in order.chunk_by(|&a, &b| statements[a].0 == statements[b].0) {
        for (n, &later) in run.iter().enumerate().skip(1) {
            let (_, range, here) = &statements[later];
            let statement = text.slice(range.clone());
            let first = run[..n]
                .iter()
                .map(|&i| &statements[i])
                .find(|(_, other, at)| {
                    text.slice(other.clone()) == statement
                        && same_bindings(&statement, &directives, *at, *here)
                });
            if let Some((_, first, _)) = first {
                out.push(DuplicateStatement {
                    range: range.clone(),
                    first: first.clone(),
                });
            }
        }
    }
    out.sort_unstable_by_key(|d| d.range.start);
    out
}
/// What the directive `text` binds, and to what IRI as written.
fn directive(text: &str) -> (Binding, String) {
    let unknown = (Binding::Unknown, String::new());
    let trimmed = text.trim_start();
    let keyword_end = trimmed
        .find(|c: char| c.is_whitespace() || c == '<')
        .unwrap_or(trimmed.len());
    let (keyword, rest) = trimmed.split_at(keyword_end);
    let iri = |rest: &str| {
        let start = rest.find('<')?;
        let end = rest[start..].find('>')? + start;
        Some(rest[start + 1..end].to_owned())
    };
    match keyword.to_ascii_lowercase().as_str() {
        "@prefix" | "prefix" => {
            let Some(colon) = rest.find(':') else {
                return unknown;
            };
            let name = rest[..colon].trim();
            match iri(&rest[colon + 1..]) {
                Some(iri) if !name.contains(char::is_whitespace) => {
                    (Binding::Prefix(name.to_owned()), iri)
                }
                _ => unknown,
            }
        }
        "@base" | "base" => iri(rest).map_or(unknown, |iri| (Binding::Base, iri)),
        _ => unknown,
    }
}

/// Whether `statement` means the same after the first `a` directives as after the first `b`: no directive between
/// binds anew a prefix it may use or, if it may use relative IRIs, the base. In doubt, it does not.
fn same_bindings(statement: &str, directives: &[(Binding, String)], a: usize, b: usize) -> bool {
    let (a, b) = (a.min(b), a.max(b));
    let value = |binding: &Binding, at: usize| {
        directives[..at]
            .iter()
            .rev()
            .find(|(bound, _)| bound == binding)
            .map(|(_, value)| value.as_str())
    };
    // A relative IRI, in the statement or in a prefix it uses, resolves against the base.
    let base_same = value(&Binding::Base, a) == value(&Binding::Base, b);
    let uses = |name: &str| statement.contains(&format!("{name}:"));
    let relative = statement.contains('<')
        || directives[..b].iter().any(|(binding, iri)| {
            matches!(binding, Binding::Prefix(name) if uses(name)) && !is_absolute(iri)
        });
    directives[a..b].iter().all(|(binding, _)| match binding {
        Binding::Unknown => false,
        Binding::Base => base_same || !relative,
        Binding::Prefix(name) => {
            if !uses(name) {
                return true;
            }
            let (before, after) = (value(binding, a), value(binding, b));
            before == after && (base_same || before.is_some_and(is_absolute))
        }
    })
}

/// Whether `iri` has a scheme: it does not depend on the base.
fn is_absolute(iri: &str) -> bool {
    iri.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_in_broken_regions_do_not_count() {
        let text = ":a :p [ ] .\n:a :p [ ] .\n:a :p [ ] .\n";
        let block = |start: usize| Block {
            kind: BlockKind::Statement,
            range: start..start + 11,
            subject: None,
        };
        let blocks = [block(0), block(12), block(24)];
        let found = duplicate_statements(
            &Text::new(text),
            &blocks,
            |_| 7,
            std::slice::from_ref(&(0..11)),
        );
        assert_eq!(
            found,
            [DuplicateStatement {
                range: 24..35,
                first: 12..23
            }]
        );
    }

    #[test]
    fn directives_read_in_both_spellings() {
        assert_eq!(
            directive("@prefix ex: <http://e/> ."),
            (Binding::Prefix("ex".into()), "http://e/".into())
        );
        assert_eq!(
            directive("PREFIX : <http://e/>"),
            (Binding::Prefix(String::new()), "http://e/".into())
        );
        assert_eq!(directive("@base <x/> ."), (Binding::Base, "x/".into()));
        assert_eq!(
            directive("BASE<http://b/>"),
            (Binding::Base, "http://b/".into())
        );
        assert_eq!(directive("@prefix broken").0, Binding::Unknown);
    }

    #[test]
    fn a_prefix_bound_anew_between_makes_the_statement_another() {
        let directives = vec![
            (Binding::Prefix("ex".into()), "http://a/".into()),
            (Binding::Prefix("ex".into()), "http://b/".into()),
            (Binding::Prefix("other".into()), "http://c/".into()),
        ];
        assert!(!same_bindings("ex:a ex:p [ ] .", &directives, 1, 2));
        assert!(same_bindings("ex:a ex:p [ ] .", &directives, 2, 3));
        assert!(same_bindings(
            "<http://x> <http://p> [ ] .",
            &directives,
            1,
            2
        ));
    }

    #[test]
    fn a_new_base_matters_only_for_relative_iris() {
        let directives = vec![
            (Binding::Prefix("ex".into()), "rel/".into()),
            (Binding::Base, "http://a/".into()),
        ];
        assert!(!same_bindings("<x> <p> [ ] .", &directives, 1, 2));
        assert!(!same_bindings("ex:x ex:p [ ] .", &directives, 1, 2));
        assert!(same_bindings("_:x a _:y .", &directives, 1, 2));
        assert!(!same_bindings(
            "_:x a _:y .",
            &[(Binding::Unknown, String::new())],
            0,
            1
        ));
    }
}
