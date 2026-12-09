//! Development probe for tree-sitter edit/reparse timings and optional parser logs (`LOG`).
#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

use std::time::Instant;

use tree_sitter::{InputEdit, Parser, Point};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn point_at(text: &str, offset: usize) -> Point {
    let before = &text.as_bytes()[..offset];
    let row = before.iter().filter(|&&b| b == b'\n').count();
    let line_start = before
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |n| n + 1);
    Point::new(row, offset - line_start)
}

fn main() {
    let turtle = testkit::bench::generated_turtle();
    for (name, text) in turtle {
        let language: tree_sitter::Language = tree_sitter_turtle::LANGUAGE.into();
        let mut parser = Parser::new();
        parser.set_language(&language).unwrap();
        let start = Instant::now();
        let tree = parser.parse(&text, None).unwrap();
        eprintln!(
            "{name}: full parse {:?}, top-level {}",
            start.elapsed(),
            tree.root_node().child_count()
        );
        for frac in [10usize, 2, 1] {
            let at = text.len() - text.len() / frac / 2 - 1;
            let at = testkit::bench::offset_in_word(&text, at, text.len()).unwrap();
            let mut new = text.clone();
            new.insert(at, 'x');
            let edit = InputEdit {
                start_byte: at,
                old_end_byte: at,
                new_end_byte: at + 1,
                start_position: point_at(&text, at),
                old_end_position: point_at(&text, at),
                new_end_position: point_at(&new, at + 1),
            };
            if std::env::var("LOG").is_ok() && frac == 2 {
                use std::sync::{Arc, Mutex};
                let counts = Arc::new(Mutex::new(
                    std::collections::BTreeMap::<String, usize>::new(),
                ));
                let c = counts.clone();
                let mut logger_parser = Parser::new();
                logger_parser.set_language(&language).unwrap();
                let first = Arc::new(Mutex::new(Vec::<String>::new()));
                let f = first.clone();
                logger_parser.set_logger(Some(Box::new(move |_t, msg| {
                    let word = msg.split([' ', ':']).next().unwrap_or("").to_owned();
                    *c.lock().unwrap().entry(word).or_default() += 1;
                    let mut f = f.lock().unwrap();
                    if f.len() < 60 {
                        f.push(msg.to_owned());
                    }
                })));
                let mut old = tree.clone();
                old.edit(&edit);
                let _ = logger_parser.parse(&new, Some(&old)).unwrap();
                eprintln!("  log counts {:?}", counts.lock().unwrap());
                for line in first.lock().unwrap().iter() {
                    eprintln!("    {line}");
                }
            }
            for _ in 0..3 {
                let start = Instant::now();
                let mut old = tree.clone();
                old.edit(&edit);
                let edited = start.elapsed();
                let start = Instant::now();
                let reparsed = parser.parse(&new, Some(&old)).unwrap();
                let parsed = start.elapsed();
                let start = Instant::now();
                let changed: Vec<_> = old.changed_ranges(&reparsed).collect();
                eprintln!(
                    "  at {at}: edit {edited:?}, reparse {parsed:?}, changed {:?} in {:?}",
                    changed.len(),
                    start.elapsed()
                );
                // Second edit on the reparsed tree.
                let start = Instant::now();
                let mut again = reparsed.clone();
                again.edit(&InputEdit {
                    start_byte: at,
                    old_end_byte: at + 1,
                    new_end_byte: at,
                    start_position: point_at(&new, at),
                    old_end_position: point_at(&new, at + 1),
                    new_end_position: point_at(&text, at),
                });
                let _back = parser.parse(&text, Some(&again)).unwrap();
                eprintln!("    back on reparsed tree {:?}", start.elapsed());
            }
        }
    }
}
