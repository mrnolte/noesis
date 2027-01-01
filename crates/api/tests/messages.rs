//! The words of the messages (`locales/`) and the code that uses them belong together: every message in every
//! language with the same arguments, every message of the code with words, no words nobody uses.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The messages of a resource: id to the arguments its words name, those of messages it refers to included.
fn resource(text: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut bodies: BTreeMap<String, String> = BTreeMap::new();
    let mut current = None;
    for line in text.lines() {
        if line.starts_with(|c: char| c.is_ascii_alphabetic()) {
            let (id, words) = line
                .split_once('=')
                .unwrap_or_else(|| panic!("no message: {line}"));
            let id = id.trim().to_owned();
            assert!(!bodies.contains_key(&id), "{id} twice");
            bodies.insert(id.clone(), words.to_owned());
            current = Some(id);
        } else if line.starts_with('#') || line.is_empty() {
            current = None;
        } else if let Some(body) = current.as_ref().and_then(|id| bodies.get_mut(id)) {
            body.push('\n');
            body.push_str(line);
        } else {
            panic!("belongs to no message: {line}");
        }
    }
    fn arguments(id: &str, bodies: &BTreeMap<String, String>, out: &mut BTreeSet<String>) {
        let body = bodies
            .get(id)
            .unwrap_or_else(|| panic!("a reference to {id}, which has no words"));
        let name = |text: &str| -> String {
            text.chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
                .collect()
        };
        for (_, rest) in body.match_indices('$').map(|(at, _)| body.split_at(at + 1)) {
            out.insert(name(rest));
        }
        for (at, _) in body.match_indices('{') {
            let rest = body[at + 1..].trim_start();
            let other = name(rest);
            if rest.starts_with(|c: char| c.is_ascii_lowercase()) {
                arguments(&other, bodies, out);
            }
        }
    }
    bodies
        .keys()
        .map(|id| {
            let mut names = BTreeSet::new();
            arguments(id, &bodies, &mut names);
            (id.clone(), names)
        })
        .collect()
}

fn core_words() -> BTreeMap<String, BTreeSet<String>> {
    resource(&read(&root().join("locales/en/core.ftl")))
}

/// The files below `dir` with one of the `endings`, without tests of the UI and generated ones.
fn sources(dir: &Path, endings: &[&str], out: &mut Vec<(PathBuf, String)>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap_or_else(|e| panic!("{e}")).path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            sources(&path, endings, out);
        } else if endings.iter().any(|ending| name.ends_with(ending))
            && !name.contains(".test.")
            && !name.contains(".scene.")
            && name != "messages.ts"
        {
            let text = read(&path);
            out.push((path, text));
        }
    }
}

/// The messages `text` makes with `msg!`: id and names of the arguments.
fn made(text: &str) -> Vec<(String, BTreeSet<String>)> {
    let mut out = Vec::new();
    for (at, _) in text.match_indices("msg!(") {
        let rest = text[at + 5..].trim_start();
        let Some(rest) = rest.strip_prefix('"') else {
            // The macro itself, or a mention of it.
            continue;
        };
        let (id, rest) = rest.split_once('"').unwrap_or_else(|| panic!("{rest}"));
        let mut names = BTreeSet::new();
        // Outside of every bracket, text and character of the call, each `name =` is an argument.
        let (mut depth, mut chars, mut word) = (0, rest.chars().peekable(), String::new());
        while let Some(c) = chars.next() {
            match c {
                '"' => {
                    while let Some(c) = chars.next() {
                        match c {
                            '\\' => {
                                chars.next();
                            }
                            '"' => break,
                            _ => {}
                        }
                    }
                }
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' if depth == 0 => break,
                ')' | ']' | '}' => depth -= 1,
                '=' if depth == 0 => {
                    names.insert(std::mem::take(&mut word));
                }
                ',' if depth == 0 => word.clear(),
                c if depth == 0 && !c.is_whitespace() => word.push(c),
                _ => {}
            }
        }
        out.push((id.to_owned(), names));
    }
    out
}

#[test]
fn every_message_exists_in_every_language() {
    // The core has only its own words; the windows have both files in one.
    for files in [&["core.ftl"][..], &["core.ftl", "ui.ftl"]] {
        let words = |language: &str| {
            let folder = root().join("locales").join(language);
            let texts: Vec<String> = files.iter().map(|file| read(&folder.join(file))).collect();
            resource(&texts.join("\n"))
        };
        let english = words("en");
        for language in api::Language::ALL {
            let tag = language.tag();
            assert_eq!(english, words(tag), "{files:?} in {tag}");
        }
    }
}

#[test]
fn every_message_of_the_core_has_words_with_its_arguments() {
    let words = core_words();
    let mut code = Vec::new();
    sources(&root().join("crates/api/src"), &[".rs"], &mut code);
    sources(&root().join("app/src"), &[".rs"], &mut code);
    let mut wrong = Vec::new();
    for (path, text) in &code {
        for (id, names) in made(text) {
            match words.get(&id) {
                None => wrong.push(format!("{}: {id} has no words", path.display())),
                Some(expected) if *expected != names => wrong.push(format!(
                    "{}: {id} names {expected:?}, the code gives {names:?}",
                    path.display()
                )),
                Some(_) => {}
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The messages whose id the code puts together: the words of the rules, their groups, the settings and their pages.
fn made_by_name() -> BTreeSet<String> {
    let rules = analysis::RULES.iter().flat_map(|rule| {
        let id = format!("rule-{}", rule.id.replace('.', "-"));
        let why = rule.reason.then(|| format!("{id}-why"));
        [Some(format!("{id}-description")), Some(id), why]
    });
    let groups = analysis::Group::ALL
        .iter()
        .map(|group| Some(format!("rule-group-{}", group.key())));
    let options = api::settings_schema().into_iter().flat_map(|spec| {
        let labels = spec.choices.into_iter().map(|choice| Some(choice.label));
        labels
            .chain([
                Some(spec.title),
                Some(spec.description),
                spec.unit,
                spec.warning.map(|warning| warning.message),
                spec.named.map(|named| named.label),
            ])
            .collect::<Vec<_>>()
    });
    let pages = api::settings_pages().into_iter().flat_map(|page| {
        let sections = page.sections.into_iter().map(|section| section.title);
        sections
            .chain([Some(page.title), page.group])
            .collect::<Vec<_>>()
    });
    let settings = options
        .chain(pages)
        .map(|message| message.map(|message| message.id.to_string()));
    rules.chain(groups).chain(settings).flatten().collect()
}

#[test]
fn every_rule_group_setting_page_and_choice_has_words() {
    let words = core_words();
    let missing: Vec<String> = made_by_name()
        .into_iter()
        .filter(|id| words.get(id).is_none_or(|names| !names.is_empty()))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn no_words_of_the_core_are_unused() {
    let by_name = made_by_name();
    let english = read(&root().join("locales/en/core.ftl"));
    let mut code = Vec::new();
    sources(&root().join("crates/api/src"), &[".rs"], &mut code);
    sources(&root().join("app/src"), &[".rs"], &mut code);
    sources(&root().join("ui/src"), &[".ts", ".svelte"], &mut code);
    let unused: Vec<String> = core_words()
        .into_keys()
        .filter(|id| {
            let quoted = format!("\"{id}\"");
            let referred = format!("{{ {id} }}");
            !by_name.contains(id)
                && !code.iter().any(|(_, text)| text.contains(&quoted))
                && !english.contains(&referred)
        })
        .collect();
    assert!(unused.is_empty(), "{unused:?}");
}

/// English opens with “ and closes with ”; the opening mark of German is none of its own.
#[test]
fn english_words_have_english_quotation_marks() {
    let mut wrong = Vec::new();
    for file in ["core.ftl", "ui.ftl"] {
        let text = read(&root().join("locales/en").join(file));
        for (at, line) in text.lines().enumerate() {
            let marks: String = line.chars().filter(|c| "„“”‚‘«»".contains(*c)).collect();
            if !marks.replace("“”", "").is_empty() {
                wrong.push(format!("{file}:{}: {line}", at + 1));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The fields that hold a text all the same, and what it is.
const ALLOWED: &[(&str, &str)] = &[
    ("AddedFile.source", "a path"),
    ("DocumentView.title", "the title in the ontology"),
    ("DragOver.title", "the name of a tab"),
    (
        "Goal.title",
        "the name of a tab, whose problems are counted",
    ),
    ("ImportInfo.title", "the title in the ontology"),
    ("ImportedFrom.title", "the title in the ontology"),
    ("OpenDialogWords.title", "words of the window"),
    ("ProblemGroup.title", "a path"),
    ("ValueCell.type_label", "a language tag or a datatype"),
];

/// The fields of the types the windows get that are text by name and `string` by type, as `Type.field`.
fn text_fields(bindings: &str) -> BTreeSet<String> {
    const TELLING: [&str; 16] = [
        "category",
        "description",
        "detail",
        "error",
        "failed",
        "hint",
        "label",
        "message",
        "reason",
        "redo",
        "source",
        "step",
        "title",
        "type_label",
        "undo",
        "why",
    ];
    let mut out = BTreeSet::new();
    let mut of = "";
    for line in bindings.lines() {
        if let Some(rest) = line.strip_prefix("export type ") {
            of = rest.split([' ', '<']).next().unwrap_or_default();
        }
        let Some((name, kind)) = line.trim().split_once(": ") else {
            continue;
        };
        if !of.is_empty() && TELLING.contains(&name) && kind.starts_with("string") {
            out.insert(format!("{of}.{name}"));
        }
    }
    out
}

/// What the core tells the user is a [`api::Message`]: no field that is one by its name is a plain text, and no message
/// is a sentence written in the code. The fields listed hold no words of the core.
#[test]
fn no_user_text_outside_resources() {
    let bindings = read(&root().join("ui/src/lib/api/bindings.ts"));
    let names: BTreeSet<String> = ALLOWED
        .iter()
        .map(|(field, _)| (*field).to_owned())
        .collect();
    assert_eq!(text_fields(&bindings), names);

    let mut code = Vec::new();
    sources(&root().join("crates/api/src"), &[".rs"], &mut code);
    sources(&root().join("app/src"), &[".rs"], &mut code);
    let written: Vec<String> = code
        .iter()
        .flat_map(|(path, text)| {
            let text = text.split("#[cfg(test)]").next().unwrap_or_default();
            // An internal error may put its words together, but it is no sentence for the user.
            let foreign = text.match_indices("foreign(").map(|found| (found, true));
            let internal = text.match_indices("internal(").map(|found| (found, false));
            foreign
                .chain(internal)
                .filter(|((at, call), format)| {
                    let given = text[at + call.len()..].trim_start();
                    (*format && given.starts_with("format!"))
                        || (given.starts_with('"') && !given.starts_with("\"\""))
                })
                .map(|(found, _)| found)
                .map(|(at, _)| format!("{}:{}", path.display(), text[..at].lines().count()))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(written.is_empty(), "{written:?}");
}
