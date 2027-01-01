//! The pages of the website that show the settings and the rules, written from the same data the app has. With
//! `NOESIS_WRITE_SITE` set (`just site-pages`) the test writes them, else it compares them with the files.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use api::{
    Core, CoreOptions, OpenOptions, RuleDto, RuleGroupDto, SettingLayer, SettingSpecDto,
    SettingValueDto, SettingsPageDto, SettingsStateDto, Severity, UserSettings,
};
use camino::Utf8PathBuf;
use settings::{SEVERITIES, Value, options};

/// The folder of the rule pages; every file in it is written here.
const RULES: &str = "src/content/docs/problems";
const SETTINGS: &str = "src/content/docs/reference/settings.md";
/// The rule pages by group, for the navigation.
const NAVIGATION: &str = "src/problems.json";

fn site() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site")
}

/// The name of a rule in the address of its page and of an option in that of its place: `.` and `_` become `-`.
fn slug(name: &str) -> String {
    name.replace(['.', '_'], "-")
}

/// `words` as Markdown: what stands in backticks is code, everything else means itself.
fn markdown(words: &str) -> String {
    let mut out = String::new();
    let paired = words.matches('`').count().is_multiple_of(2);
    let mut code = false;
    for c in words.chars() {
        if c == '`' && paired {
            code = !code;
        } else if !code && "\\`*_[]<>&|~#$".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Markdown for the cell of a table, where `|` ends the cell even in code.
fn cell(words: &str) -> String {
    let mut out = String::new();
    let mut before = ' ';
    for c in markdown(words).chars() {
        if c == '|' && before != '\\' {
            out.push('\\');
        }
        out.push(c);
        before = c;
    }
    out
}

fn html(words: &str) -> String {
    words
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `text` as code.
fn code(text: &str) -> String {
    format!("`{text}`")
}

fn page(title: &str, description: &str, more: &str, body: &str) -> String {
    let quoted = |text: &str| serde_json::Value::from(text).to_string();
    format!(
        "---\ntitle: {}\ndescription: {}\n{more}---\n\n\
         <!-- Generated from the app by `just site-pages`; do not edit. -->\n\n{}\n",
        quoted(title),
        quoted(description),
        body.trim(),
    )
}

/// The page of the settings dialog as its list names it: „Editor › General“.
fn place(page: &SettingsPageDto) -> String {
    let title = page.title.english();
    match &page.group {
        Some(group) => format!("{} › {title}", group.english()),
        None => title,
    }
}

fn severity(rule: &RuleDto) -> &'static str {
    match rule.severity {
        Severity::Error => "Error",
        Severity::Warning => "Warning",
        Severity::WeakWarning => "Weak warning",
        Severity::Info => "Info",
    }
}

/// The settings that turn `rule` off.
fn rule_off(rule: &str) -> String {
    format!("[diagnostics.rules]\n\"{rule}\" = false\n")
}

fn rule_page(group: &RuleGroupDto, rule: &RuleDto) -> String {
    let description = rule.description.english();
    let mut body = format!(
        "{}\n\n- Severity: {}\n- Group: {}\n- ID: {}\n",
        markdown(&description),
        severity(rule),
        markdown(&group.title.english()),
        code(&rule.id),
    );
    if let Some(why) = &rule.why {
        let _ = write!(
            body,
            "\n## Why It Matters\n\n{}\n",
            markdown(&why.english())
        );
    }
    if let Some(pitfall) = &rule.pitfall {
        let _ = write!(
            body,
            "\nThis is pitfall {pitfall} of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).\n"
        );
    }
    if group.switchable {
        let pages = api::settings_pages();
        let dialog = pages
            .iter()
            .find(|page| {
                let mut keys = page.sections.iter().flat_map(|section| &section.options);
                keys.any(|key| key == options::DIAGNOSTICS_RULES.key())
            })
            .map(place)
            .unwrap_or_else(|| panic!("no page with the rules"));
        let severities: Vec<String> = SEVERITIES
            .iter()
            .map(|name| code(&format!("\"{name}\"")))
            .collect();
        let _ = write!(
            body,
            "\n## Turn It Off or Change Its Severity\n\n\
             In Noesis, open **File › Settings…** and go to **{dialog}**. \
             In a [settings file](../../reference/settings/#files):\n\n\
             ```toml\n{}```\n\n\
             For another severity, write {} instead of `false`.\n",
            rule_off(&rule.id),
            severities.join(", "),
        );
    } else {
        body.push_str(
            "\n## Always On\n\nThis rule says why Noesis refused a change, so it cannot be turned off.\n",
        );
    }
    page(&rule.title.english(), &description, "", &body)
}

fn rules_page(catalog: &[RuleGroupDto]) -> String {
    let mut body = String::from(
        "Noesis checks your ontologies while you work and lists what it finds in the Problems tool window. \
         Each kind of problem has a rule, and most rules can be turned off or get another severity.\n",
    );
    for group in catalog {
        let _ = write!(
            body,
            "\n## {}\n\n| Problem | Severity | What it finds |\n| --- | --- | --- |\n",
            markdown(&group.title.english())
        );
        for rule in &group.rules {
            let _ = writeln!(
                body,
                "| [{}](./{}/) | {} | {} |",
                cell(&rule.title.english()),
                slug(&rule.id),
                severity(rule),
                cell(&rule.description.english()),
            );
        }
    }
    page(
        "Problems",
        "Every problem Noesis finds in ontologies, by group.",
        "",
        &body,
    )
}

/// What the value of an option looks like, for the kinds the choices do not say it.
fn form(spec: &SettingSpecDto) -> String {
    let numbers = |(min, max): (i32, i32)| {
        let unit = spec.unit.as_ref().map_or(String::new(), |unit| {
            format!(" {}", markdown(&unit.english()))
        });
        format!("a whole number from {min} to {max}{unit}")
    };
    let names = || {
        let names: Vec<String> = spec.names.iter().map(|name| code(&name.value)).collect();
        names.join(", ")
    };
    match spec.kind.as_str() {
        "bool" => "`true` (on) or `false` (off)".to_owned(),
        "int" | "millis" => spec.range.map(numbers).unwrap_or_default(),
        "choice" | "theme" => "one of these".to_owned(),
        "text" => "a text".to_owned(),
        "text-list" => "a list of texts".to_owned(),
        "text-map" => "a table of texts".to_owned(),
        "files" => "a list of files or folders".to_owned(),
        "languages" => "a list of language tags".to_owned(),
        "names" => "a list of `rdfs:label`, `skos:prefLabel` or the IRI of another annotation property, each for \
                    texts without a language, or with `@` for some: `@en` for a language, `@project` for the \
                    content languages, `@interface` for the language of the interface, `@system` for the languages of the system, `@*` for all; or `fragment` for \
                    the end of the IRI, `prefixed` for the prefixed name, `iri` for the whole IRI"
            .to_owned(),
        "namespaces" => "a table with a namespace for each ontology".to_owned(),
        "first-ids" => "a table with a first ID for each ontology".to_owned(),
        "kind-cases" => format!("a table with one of these for each of {}", names()),
        "kind-ontologies" => format!("a table with an ontology for each of {}", names()),
        "rules" => format!(
            "a table with `false`, `true` or a severity ({}) for each [rule](../../problems/)",
            SEVERITIES
                .iter()
                .map(|name| code(&format!("\"{name}\"")))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        "flags" => format!(
            "a table with `false` or `true` for each of {}",
            api::rule_catalog()
                .iter()
                .filter(|group| group.switchable)
                .map(|group| code(&group.id))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        "targets" => "a table for each file, with targets for the ontology, for its imports closure or for both"
            .to_owned(),
        other => panic!("{}: no words for the kind {other}", spec.key),
    }
}

/// How a value that is a list or table is written in a settings file.
fn example(spec: &SettingSpecDto) -> Option<String> {
    let (table, name) = spec
        .key
        .rsplit_once('.')
        .unwrap_or_else(|| panic!("{} is in no table", spec.key));
    let list = |value: &str| Some(format!("[{table}]\n{name} = {value}\n"));
    let entry = |value: &str| Some(format!("[{}]\n{value}\n", spec.key));
    match spec.kind.as_str() {
        "files" => list("[\"drafts\"]"),
        "languages" => list("[\"en\", \"de\"]"),
        "names" => list("[\"rdfs:label@en\", \"rdfs:label\", \"fragment\"]"),
        "namespaces" => entry("\"pizza.ttl\" = \"https://example.org/pizza#\""),
        "first-ids" => entry("\"pizza.ttl\" = \"PIZZA_0000001\""),
        "kind-cases" => entry("individual = \"upper\""),
        "kind-ontologies" => entry("individual = \"pizza.ttl\""),
        "rules" => entry("\"import.unused\" = \"Info\""),
        "flags" => entry("modeling = false"),
        "targets" => Some(format!(
            "[[{}]]\nfile = \"pizza.ttl\"\nontology = \"EL\"\nclosure = \"DL\"\n",
            spec.key
        )),
        _ => None,
    }
}

/// The value without any setting, as a settings file has it.
fn default(spec: &SettingSpecDto) -> String {
    let value = options::spec(&spec.key)
        .map(|spec| (spec.default)())
        .unwrap_or_else(|| panic!("no option {}", spec.key));
    let unit = spec.unit.as_ref().map(|unit| markdown(&unit.english()));
    match value {
        Value::Bool(on) => code(&on.to_string()),
        Value::Int(number) => format!("{} {}", code(&number.to_string()), unit.unwrap_or_default()),
        Value::Text(text) if !text.is_empty() => code(&format!("\"{text}\"")),
        Value::List(list) if !list.is_empty() => list
            .iter()
            .map(|text| code(&format!("\"{text}\"")))
            .collect::<Vec<_>>()
            .join(", "),
        Value::Text(_) | Value::List(_) => "empty".to_owned(),
        // Rules and groups are on unless a file turns them off.
        Value::Rules(_) | Value::Flags(_) => {
            "no entries: every rule is on with its own severity".to_owned()
        }
        Value::Map(map) if map.is_empty() => "no entries".to_owned(),
        Value::Targets(targets) if targets.is_empty() => "no entries".to_owned(),
        other => panic!("{}: no words for the default {other:?}", spec.key),
    }
}

fn option(level: usize, spec: &SettingSpecDto, title_of: &BTreeMap<String, String>) -> String {
    let mut out = format!(
        "\n<h{level} id=\"{}\">{}</h{level}>\n\n{}\n\n- Key: {}\n- Value: {}\n",
        slug(&spec.key),
        html(&spec.title.english()),
        markdown(&spec.description.english()),
        code(&spec.key),
        form(spec),
    );
    for choice in &spec.choices {
        let _ = writeln!(
            out,
            "  - {} – {}",
            code(&format!("\"{}\"", choice.value)),
            markdown(&choice.label.english())
        );
    }
    let _ = writeln!(out, "- Default: {}", default(spec).trim_end());
    let levels: Vec<&str> = spec
        .levels
        .iter()
        .map(|layer| match layer {
            SettingLayer::User => "for you",
            SettingLayer::Project => "for the project",
            SettingLayer::ProjectLocal => "for the project on this computer",
            SettingLayer::Default | SettingLayer::Document => {
                panic!("{}: no settings file for {layer:?}", spec.key)
            }
        })
        .collect();
    let _ = writeln!(out, "- Can be set: {}", levels.join(", "));
    if let Some(when) = &spec.when {
        let title = title_of
            .get(when)
            .unwrap_or_else(|| panic!("no option {when}"));
        let _ = writeln!(
            out,
            "- Only counts while [{}](#{}) is on",
            markdown(title),
            slug(when)
        );
    }
    if spec.applies == "restart" {
        out.push_str("- Takes effect after Noesis restarts\n");
    }
    if let Some(warning) = &spec.warning {
        let value = match &warning.value {
            SettingValueDto::Bool(on) => on.to_string(),
            other => panic!("{}: no words for {other:?}", spec.key),
        };
        let _ = write!(
            out,
            "\n**With {}:** {}\n",
            code(&value),
            markdown(&warning.message.english())
        );
    }
    if let Some(example) = example(spec) {
        let _ = write!(out, "\n```toml\n{example}```\n");
    }
    out
}

fn settings_page() -> String {
    let specs: BTreeMap<String, SettingSpecDto> = api::settings_schema()
        .into_iter()
        .map(|spec| (spec.key.clone(), spec))
        .collect();
    let title_of = specs
        .iter()
        .map(|(key, spec)| (key.clone(), spec.title.english()))
        .collect();
    let mut body = format!(
        "Every option of Noesis, in the order of the settings dialog (**File › Settings…**).\n\n\
         ## Files\n\n\
         The dialog writes these files, and you can edit them as text. The later ones in the list win over the earlier \
         ones.\n\n\
         - For you: `{user}` in the folder `%APPDATA%\\noesis` on Windows, `$XDG_CONFIG_HOME/noesis` or else \
         `~/.config/noesis` on Linux and `~/Library/Application Support/noesis` on macOS\n\
         - For the project: `{project}` in the project folder, shared with everyone who works on it\n\
         - For the project on this computer: `{local}` in the project folder, kept out of version control\n\n\
         The part of a key before the last dot is the table, the rest the name in it. `write.read_back` is written \
         like this:\n\n\
         ```toml\n[write]\nread_back = false\n```\n",
        user = settings::USER_SETTINGS,
        project = settings::PROJECT_SETTINGS,
        local = settings::LOCAL_SETTINGS,
    );
    for page in api::settings_pages() {
        let _ = write!(body, "\n## {}\n", markdown(&place(&page)));
        for section in &page.sections {
            let level = match &section.title {
                Some(title) => {
                    let _ = write!(body, "\n### {}\n", markdown(&title.english()));
                    4
                }
                None => 3,
            };
            for key in &section.options {
                let spec = specs.get(key).unwrap_or_else(|| panic!("no option {key}"));
                body.push_str(&option(level, spec, &title_of));
            }
        }
    }
    page(
        "Settings",
        "Every option of Noesis: what it does, its values, its default and where it can be set.",
        "tableOfContents:\n  maxHeadingLevel: 2\n",
        &body,
    )
}

/// The rule pages by group, as the navigation of the website takes them.
fn navigation(catalog: &[RuleGroupDto]) -> String {
    let groups: Vec<serde_json::Value> = catalog
        .iter()
        .map(|group| {
            let pages: Vec<String> = group
                .rules
                .iter()
                .map(|rule| format!("problems/{}", slug(&rule.id)))
                .collect();
            serde_json::json!({ "label": group.title.english(), "items": pages })
        })
        .collect();
    let text = serde_json::to_string_pretty(&groups).unwrap_or_else(|e| panic!("{e}"));
    format!("{text}\n")
}

/// Every file written here, by its path in the website.
fn pages() -> BTreeMap<String, String> {
    let catalog = api::rule_catalog();
    let mut pages = BTreeMap::from([
        (SETTINGS.to_owned(), settings_page()),
        (NAVIGATION.to_owned(), navigation(&catalog)),
        (format!("{RULES}/index.md"), rules_page(&catalog)),
    ]);
    for group in &catalog {
        for rule in &group.rules {
            let path = format!("{RULES}/{}.md", slug(&rule.id));
            let other = pages.insert(path, rule_page(group, rule));
            assert!(other.is_none(), "{}: another rule has its page", rule.id);
        }
    }
    pages
}

/// The files in the folder of the rule pages at `site` that are none of `pages`.
fn left_over(site: &Path, pages: &BTreeMap<String, String>) -> Vec<String> {
    let Ok(entries) = fs::read_dir(site.join(RULES)) else {
        return Vec::new();
    };
    entries
        .map(|entry| {
            let name = entry.unwrap_or_else(|e| panic!("{e}")).file_name();
            format!("{RULES}/{}", name.to_string_lossy())
        })
        .filter(|path| !pages.contains_key(path))
        .collect()
}

/// How the files at `site` differ from `pages`.
fn outdated(site: &Path, pages: &BTreeMap<String, String>) -> Vec<String> {
    let mut out: Vec<String> = pages
        .iter()
        .filter_map(|(path, text)| match fs::read_to_string(site.join(path)) {
            Ok(file) if file.replace("\r\n", "\n") == *text => None,
            Ok(_) => Some(format!("{path} is out of date")),
            Err(_) => Some(format!("{path} is missing")),
        })
        .collect();
    let left = left_over(site, pages);
    out.extend(left.iter().map(|path| format!("{path} is of no rule")));
    out
}

fn write_all(site: &Path, pages: &BTreeMap<String, String>) {
    for path in left_over(site, pages) {
        fs::remove_file(site.join(&path)).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    for (path, text) in pages {
        let file = site.join(path);
        fs::create_dir_all(file.parent().unwrap_or(site)).unwrap_or_else(|e| panic!("{e}"));
        fs::write(&file, text).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
}

/// What the core says of the project settings `text`, in a project with the file the examples name.
fn state_with(text: &str) -> SettingsStateDto {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let file = root.join(settings::PROJECT_SETTINGS);
    fs::create_dir_all(file.parent().unwrap_or(&root)).unwrap_or_else(|e| panic!("{e}"));
    fs::write(&file, text).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        root.join("pizza.ttl"),
        "<http://e/pizza> a <http://www.w3.org/2002/07/owl#Ontology> .\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let core = Core::with(CoreOptions {
        user_settings: UserSettings::none(),
        ..CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(root.join("cache")),
        ..OpenOptions::default()
    };
    core.open_project(&root, &options)
        .unwrap_or_else(|e| panic!("{e}"));
    core.settings_state()
}

#[test]
fn site_pages_are_current() {
    let pages = pages();
    if std::env::var_os("NOESIS_WRITE_SITE").is_some() {
        write_all(&site(), &pages);
    }
    let outdated = outdated(&site(), &pages);
    assert!(
        outdated.is_empty(),
        "run `just site-pages`:\n{}",
        outdated.join("\n")
    );
}

#[test]
fn every_option_has_its_anchor() {
    let page = settings_page();
    let ids: Vec<&str> = page
        .split(" id=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    let distinct: BTreeSet<&str> = ids.iter().copied().collect();
    assert_eq!(distinct.len(), ids.len(), "an anchor twice: {ids:?}");
    let options: Vec<String> = api::settings_schema()
        .iter()
        .map(|spec| slug(&spec.key))
        .collect();
    assert_eq!(distinct, options.iter().map(String::as_str).collect());
}

#[test]
fn every_rule_has_one_page() {
    let pages = pages();
    let catalog = api::rule_catalog();
    let rules: Vec<&RuleDto> = catalog.iter().flat_map(|group| &group.rules).collect();
    let overview = &pages[&format!("{RULES}/index.md")];
    for rule in &rules {
        let page = &pages[&format!("{RULES}/{}.md", slug(&rule.id))];
        assert!(page.contains(&format!("- ID: `{}`\n", rule.id)), "{page}");
        let link = format!("](./{}/)", slug(&rule.id));
        assert_eq!(overview.matches(&link).count(), 1, "{}", rule.id);
        assert_eq!(page.contains("## Why It Matters"), rule.why.is_some());
    }
    let written = pages.keys().filter(|path| path.starts_with(RULES)).count();
    assert_eq!(written, rules.len() + 1);
}

#[test]
fn a_page_of_a_removed_rule_is_reported() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let pages = pages();
    write_all(dir.path(), &pages);
    assert_eq!(outdated(dir.path(), &pages), Vec::<String>::new());
    let path = |name: &str| format!("{RULES}/{name}.md");
    let file = |name: &str| dir.path().join(path(name));
    fs::write(file("no-such-rule"), "old").unwrap_or_else(|e| panic!("{e}"));
    fs::write(file("import-cycle"), "old").unwrap_or_else(|e| panic!("{e}"));
    fs::remove_file(file("import-unused")).unwrap_or_else(|e| panic!("{e}"));
    // Line ends as Git may write them are no difference.
    let crlf = pages[SETTINGS].replace('\n', "\r\n");
    fs::write(dir.path().join(SETTINGS), crlf).unwrap_or_else(|e| panic!("{e}"));
    let mut found = outdated(dir.path(), &pages);
    found.sort_unstable();
    let expected = [
        format!("{} is of no rule", path("import-cycle")),
        format!("{} is missing", path("import-unused")),
        format!("{} is of no rule", path("no-such-rule")),
    ];
    assert_eq!(found, expected);
    write_all(dir.path(), &pages);
    assert_eq!(outdated(dir.path(), &pages), Vec::<String>::new());
}

#[test]
fn the_example_of_a_rule_page_turns_the_rule_off() {
    let catalog = api::rule_catalog();
    let rules: Vec<&RuleDto> = catalog
        .iter()
        .filter(|group| group.switchable)
        .flat_map(|group| &group.rules)
        .collect();
    let pages = pages();
    let mut text = String::from("[diagnostics.rules]\n");
    for rule in &rules {
        let example = rule_off(&rule.id);
        let page = &pages[&format!("{RULES}/{}.md", slug(&rule.id))];
        assert!(page.contains(&format!("```toml\n{example}```\n")), "{page}");
        let (_, entry) = example
            .split_once('\n')
            .unwrap_or_else(|| panic!("no table: {example}"));
        text.push_str(entry);
    }
    let state = state_with(&text);
    let option = state
        .options
        .iter()
        .find(|option| option.key == options::DIAGNOSTICS_RULES.key())
        .unwrap_or_else(|| panic!("no rules"));
    assert_eq!(option.problems, Vec::new());
    let off: BTreeSet<&str> = option
        .entries
        .iter()
        .filter(|entry| entry.value == SettingValueDto::Bool(false))
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(off, rules.iter().map(|rule| rule.id.as_str()).collect());
}

#[test]
fn the_examples_of_the_settings_page_are_valid() {
    let page = settings_page();
    let mut text = String::from("[write]\nread_back = false\n");
    let mut keys = BTreeSet::from(["write.read_back".to_owned()]);
    assert!(page.contains(&format!("```toml\n{text}```\n")));
    for spec in api::settings_schema() {
        if let Some(example) = example(&spec) {
            assert!(page.contains(&format!("```toml\n{example}```\n")));
            // One table with several options stands in a file once.
            let (table, entry) = example.split_once('\n').unwrap_or((&example, ""));
            match text.find(&format!("{table}\n")) {
                Some(at) => text.insert_str(at + table.len() + 1, entry),
                None => text.push_str(&example),
            }
            keys.insert(spec.key);
        }
    }
    let state = state_with(&text);
    for option in &state.options {
        assert_eq!(option.problems, Vec::new(), "{}\n{text}", option.key);
        let set = !option.set.is_empty() || !option.entries.is_empty();
        assert_eq!(set, keys.contains(&option.key), "{}", option.key);
    }
}

#[test]
fn special_characters_stay_text_in_tables() {
    assert_eq!(
        cell(r"a|b <i> *c* [d](e) `f|g_h` C:\x"),
        r"a\|b \<i\> \*c\* \[d\](e) `f\|g_h` C:\\x"
    );
    // A backtick alone starts no code.
    assert_eq!(markdown("a ` b_c"), r"a \` b\_c");
    assert_eq!(html("R&D <b>"), "R&amp;D &lt;b&gt;");
}
