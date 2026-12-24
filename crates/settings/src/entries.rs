//! Changing the entries of a list or a table of a settings file in place: an entry that stays keeps how it is written,
//! its line and its comments, also where it changes places; one that takes the place of another takes its comments
//! over; the comments of one that goes stay.

use toml_edit::{Array, Item, RawString, Table, Value};

use crate::document::ANCHOR;

/// An entry of an array with what belongs to it.
struct Entry {
    /// What stands before it: from the end of the line before on, or the spaces on its line.
    lead: String,
    value: Value,
    /// What follows it on its line: its comment.
    trail: String,
}

fn text(raw: Option<&RawString>) -> &str {
    raw.and_then(RawString::as_str).unwrap_or_default()
}

/// Whether `text`, which stands between entries, holds a comment of the file.
fn holds_comment(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim_start);
    lines.any(|line| line.starts_with('#') && !line.starts_with(ANCHOR))
}

/// `text` up to the end of its first line and the rest, which starts with that line end.
fn first_line(text: &str) -> (&str, &str) {
    let end = text.find('\n').unwrap_or(text.len());
    let end = match text[..end].strip_suffix('\r') {
        Some(line) if end < text.len() => line.len(),
        _ => end,
    };
    text.split_at(end)
}

/// Where each entry of `new` comes from in `old`: the same entry, the first of several alike first, or, for one that
/// `old` does not have, the entry that went from its place.
fn origins(old: &[Option<&str>], new: &[&str]) -> Vec<Option<usize>> {
    let mut free: Vec<bool> = old.iter().map(|_| true).collect();
    let mut from: Vec<Option<usize>> = new
        .iter()
        .map(|entry| {
            let at = (0..old.len()).find(|at| free[*at] && old[*at] == Some(*entry))?;
            free[at] = false;
            Some(at)
        })
        .collect();
    let mut place = 0;
    for from in &mut from {
        if from.is_none() && free.get(place) == Some(&true) {
            free[place] = false;
            *from = Some(place);
        }
        if let Some(at) = from {
            place = *at + 1;
        }
    }
    from
}

/// Makes `new` the entries of `array`, in their order.
pub(crate) fn set_list(array: &mut Array, new: &[String]) {
    let (mut old, mut end) = taken_apart(array);
    let known: Vec<Option<&str>> = old
        .iter()
        .map(|entry| entry.as_ref()?.value.as_str().map(str::trim))
        .collect();
    let wanted: Vec<&str> = new.iter().map(|entry| entry.trim()).collect();
    let from = origins(&known, &wanted);
    // How an entry of its own line starts, if the last one has such a line, or the end where there is none.
    let own_line = match old.last() {
        Some(last) => last
            .as_ref()
            .and_then(|last| last.lead.rsplit_once('\n'))
            .map(|(_, indent)| format!("\n{indent}")),
        None => end.contains('\n').then(|| "\n    ".to_owned()),
    };
    let on_line = |lead: &str| lead.contains('\n');
    let break_line = own_line.clone().unwrap_or_else(|| "\n    ".to_owned());
    let first = old
        .first()
        .and_then(Option::as_ref)
        .map(|first| first.lead.clone());

    let mut entries: Vec<Entry> = Vec::with_capacity(new.len());
    // The comments of entries that go, each before the entry that follows it.
    let mut left: Vec<(usize, String)> = Vec::new();
    for (at, entry) in old.iter().enumerate() {
        if let Some(entry) = entry
            && !from.contains(&Some(at))
        {
            left.push((at, comments(entry, &break_line)));
        }
    }
    for (from, wanted) in from.iter().zip(&wanted) {
        let taken = from.and_then(|at| Some((at, old.get_mut(at)?.take()?)));
        let entry = match taken {
            Some((at, mut entry)) => {
                if entry.value.as_str().map(str::trim) != Some(*wanted) {
                    entry.value = Value::from(*wanted);
                }
                let lost: String = left
                    .extract_if(.., |(before, _)| *before < at)
                    .map(|(_, comments)| comments)
                    .collect();
                if !lost.is_empty() {
                    let lead = if on_line(&entry.lead) {
                        &entry.lead
                    } else {
                        &break_line
                    };
                    entry.lead = lost + lead;
                }
                entry
            }
            None => Entry {
                lead: own_line.clone().unwrap_or_else(|| " ".to_owned()),
                value: Value::from(*wanted),
                trail: String::new(),
            },
        };
        entries.push(entry);
    }
    let lost: String = left.into_iter().map(|(_, comments)| comments).collect();
    if !lost.is_empty() {
        let line = if on_line(&end) { "" } else { "\n" };
        end = format!("{lost}{line}{end}");
    }
    // The comments of a list without entries stay above the first one.
    if old.is_empty()
        && let Some(first) = entries.first_mut()
        && let Some((above, last)) = end.rsplit_once('\n')
        && holds_comment(above)
    {
        first.lead = format!("{above}{break_line}");
        end = format!("\n{last}");
    }

    // What is on one line starts as its first entry did, and the others after a space.
    let mut before = String::new();
    array.clear();
    for (at, mut entry) in entries.into_iter().enumerate() {
        if !on_line(&entry.lead) {
            if before.contains('#') {
                entry.lead.clone_from(&break_line);
            } else if at > 0 {
                " ".clone_into(&mut entry.lead);
            } else {
                entry.lead = first.clone().unwrap_or_default();
            }
        }
        entry
            .value
            .decor_mut()
            .set_prefix(std::mem::take(&mut before) + &entry.lead);
        entry.value.decor_mut().set_suffix("");
        before = entry.trail;
        array.push_formatted(entry.value);
    }
    let end = match (before.contains('#') && !on_line(&end), array.is_empty()) {
        (true, _) => format!("{before}\n{end}"),
        (false, true) if !holds_comment(&end) => String::new(),
        _ => before + &end,
    };
    array.set_trailing(end);
}

/// The entries of `array`, each with what belongs to it, and what stands between the last and the bracket.
fn taken_apart(array: &Array) -> (Vec<Option<Entry>>, String) {
    let mut entries: Vec<Option<Entry>> = Vec::with_capacity(array.len());
    let mut after = String::new();
    for value in array {
        after.push_str(text(value.decor().prefix()));
        let lead = pass_on(&mut entries, &after);
        after = text(value.decor().suffix()).to_owned();
        entries.push(Some(Entry {
            lead,
            value: value.clone(),
            trail: String::new(),
        }));
    }
    after.push_str(text(Some(array.trailing())));
    let end = pass_on(&mut entries, &after);
    (entries, end)
}

/// Gives the last of `entries` what of `after` stands on its line; returns the rest.
fn pass_on(entries: &mut [Option<Entry>], after: &str) -> String {
    let Some(Some(last)) = entries.last_mut() else {
        return after.to_owned();
    };
    let (line, rest) = first_line(after);
    if line.contains('#') {
        line.trim_end().clone_into(&mut last.trail);
        rest.to_owned()
    } else {
        after.to_owned()
    }
}

/// The comments of `entry`, which goes, on lines of their own.
fn comments(entry: &Entry, break_line: &str) -> String {
    let mut lines = String::new();
    if let Some((above, _)) = entry.lead.rsplit_once('\n')
        && holds_comment(above)
    {
        lines.push_str(above);
    }
    if !entry.trail.is_empty() {
        lines.push_str(break_line);
        lines.push_str(entry.trail.trim_start());
    }
    lines
}

/// Makes `new` the entries of `table`, in their order. The comments above an entry that goes are left to the document.
pub(crate) fn set_table(table: &mut Table, new: &[(String, String)]) {
    let names: Vec<String> = table.iter().map(|(name, _)| name.to_owned()).collect();
    let known: Vec<Option<&str>> = names.iter().map(|name| Some(name.trim())).collect();
    let wanted: Vec<&str> = new.iter().map(|(name, _)| name.trim()).collect();
    let from = origins(&known, &wanted);
    let mut old: Vec<_> = names
        .iter()
        .map(|name| table.remove_entry(name.as_str()))
        .collect();
    for ((name, value), from) in new.iter().zip(from) {
        let mut item = toml_edit::value(value);
        match from.and_then(|at| old.get_mut(at)?.take()) {
            Some((key, was)) => {
                if was.as_str().map(str::trim) == Some(value.trim()) {
                    item = was;
                } else if let (Item::Value(was), Item::Value(value)) = (&was, &mut item) {
                    *value.decor_mut() = was.decor().clone();
                }
                if key.get().trim() == name.trim() {
                    table.insert_formatted(&key, item);
                } else {
                    table.insert(name, item);
                    if let Some(mut new) = table.key_mut(name) {
                        *new.leaf_decor_mut() = key.leaf_decor().clone();
                    }
                }
            }
            None => {
                table.insert(name, item);
            }
        }
    }
}
