//! Corpus checks of CLI output, exit codes and format roundtrips.

use std::fs;
use std::process::Command;
use std::time::{Duration, SystemTime};

use api::{OpenOptions, Project, Severity};
use camino::{Utf8Path, Utf8PathBuf};
use testkit::Group;

const BIN: &str = env!("CARGO_BIN_EXE_noesis");

/// Expected corpus rules that require a reasoner and are excluded from the current CLI gate.
const REASONER_RULES: [&str; 1] = ["axiom.redundant"];

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Runs `noesis` with `args` under an empty profile: the settings of whoever runs the tests do not reach them.
fn noesis(args: &[&str]) -> Run {
    let profile = folder();
    noesis_in(&profile.path, args)
}

/// Runs `noesis` with `args` under the profile folder `profile`.
fn noesis_in(profile: &Utf8Path, args: &[&str]) -> Run {
    let output = Command::new(BIN)
        .arg("--profile")
        .arg(profile)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("noesis starts: {e}"));
    Run {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn corpus(path: &str) -> Utf8PathBuf {
    let dir = Utf8PathBuf::from_path_buf(testkit::corpus_dir())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    resolver::absolute(&dir.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

struct Folder {
    _dir: tempfile::TempDir,
    path: Utf8PathBuf,
}

fn folder() -> Folder {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let path = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let path = resolver::absolute(&path).unwrap_or_else(|e| panic!("{e}"));
    Folder { _dir: dir, path }
}

/// A cache holding the pinned OWL-Time and PROV-O of the corpus under their IRIs, as a fetch `age` ago would leave it.
fn web_cache(age: Duration) -> Folder {
    let entries = [
        testkit::entry("fetched/web/time.ttl"),
        testkit::entry("fetched/web/prov-o.ttl"),
    ];
    testkit::require_present(&entries);
    let dir = folder();
    let cache = resolver::Cache::new(dir.path.join("cache"));
    let fetched = SystemTime::now()
        .checked_sub(age)
        .unwrap_or_else(|| panic!("{age:?} is too long ago"));
    for (iri, entry) in [
        ("http://www.w3.org/2006/time", &entries[0]),
        ("http://www.w3.org/ns/prov-o", &entries[1]),
    ] {
        let bytes = entry.read();
        cache
            .store(
                &resolver::Response {
                    requested: iri,
                    iri,
                    bytes: bytes.into(),
                    content_type: Some("text/turtle".to_owned()),
                    ..resolver::Response::default()
                },
                fetched,
            )
            .unwrap_or_else(|e| panic!("{iri}: {e}"));
    }
    dir
}

/// `noesis check` of acme-mfg at `root`, offline, with the web cache in `cache`; its output without the ages of
/// cached ontologies.
fn check_acme(root: &Utf8Path, cache: &Utf8Path) -> String {
    let args = [
        "check",
        root.as_str(),
        "--offline",
        "--cache",
        cache.as_str(),
    ];
    let run = noesis(&args);
    assert_eq!(run.code, Some(1), "errors found; stderr: {}", run.stderr);
    without_ages(&run.stdout)
}

/// `output` with `<age>` for how long ago cached ontologies were fetched, which depends on when the test runs.
/// Everything else about where they come from stays.
fn without_ages(output: &str) -> String {
    const CACHED: &str = "Resolved from the web, cached ";
    let mut out = String::new();
    for line in output.split_inclusive('\n') {
        match line
            .split_once(CACHED)
            .and_then(|(start, rest)| Some((start, rest.split_once(" ago")?)))
        {
            Some((start, (age, rest))) if is_age(age) => {
                out.push_str(&format!("{start}{CACHED}<age> ago{rest}"));
            }
            _ => out.push_str(line),
        }
    }
    out
}

fn is_age(text: &str) -> bool {
    text == "less than a minute"
        || text.split_once(' ').is_some_and(|(number, unit)| {
            number.parse::<u32>().is_ok() && ["min", "h", "day", "days"].contains(&unit)
        })
}

/// acme-mfg copied without its `.noesis` folder: the settings someone set while working on it (a language target,
/// suppressions) do not change what the tests see.
fn acme() -> Folder {
    let entries: Vec<_> = testkit::ontologies(Group::Small)
        .into_iter()
        .filter(|e| e.path.starts_with("acme-mfg/"))
        .collect();
    testkit::require_present(&entries);
    let copy = folder();
    copy_dir(&corpus("acme-mfg"), &copy.path);
    copy
}

fn copy_dir(from: &Utf8Path, to: &Utf8Path) {
    fs::create_dir_all(to).unwrap_or_else(|e| panic!("{to}: {e}"));
    for entry in fs::read_dir(from).unwrap_or_else(|e| panic!("{from}: {e}")) {
        let entry = entry.unwrap_or_else(|e| panic!("{e}"));
        let name = entry
            .file_name()
            .into_string()
            .unwrap_or_else(|n| panic!("{n:?}"));
        if name == ".noesis" {
            continue;
        }
        if entry.file_type().unwrap_or_else(|e| panic!("{e}")).is_dir() {
            copy_dir(&from.join(&name), &to.join(&name));
        } else {
            fs::copy(entry.path(), to.join(&name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}

/// `noesis check` reports every problem of acme-mfg in `expected-problems.tsv` but those that need a
/// reasoner, with OWL-Time and PROV-O from the cache. Only rules the file names are
/// compared; the other findings (modeling rules) are in the snapshot.
#[test]
fn check_acme_mfg_matches_expected_problems() {
    let acme = acme();
    let root = acme.path.clone();
    let cache = web_cache(Duration::ZERO);
    let cache_dir = cache.path.join("cache");
    let checked = check_acme(&root, &cache_dir);
    insta::assert_snapshot!(checked);

    // Independently compare the API's rule, severity, file and line with the corpus oracle.
    let options = OpenOptions {
        offline: true,
        cache: Some(cache_dir),
        ..OpenOptions::default()
    };
    let project = Project::open(&root, &options).unwrap_or_else(|e| panic!("{e}"));
    let tsv =
        fs::read_to_string(root.join("expected-problems.tsv")).unwrap_or_else(|e| panic!("{e}"));
    let named: Vec<&str> = tsv
        .lines()
        .skip(1)
        .filter_map(|row| row.split('\t').next())
        .collect();
    let mut found: Vec<(String, String, String, String)> = project
        .check()
        .iter()
        .filter(|d| named.contains(&d.rule))
        .filter_map(|d| {
            let location = d.location()?;
            let file = location.file.strip_prefix(&root).map_or_else(
                |_| location.file.to_string(),
                |p| p.as_str().replace('\\', "/"),
            );
            let line = location.line.map_or("-".to_owned(), |l| l.to_string());
            Some((
                d.rule.to_owned(),
                severity(d.severity).to_owned(),
                file,
                line,
            ))
        })
        .collect();
    let mut expected: Vec<(String, String, String, String)> = tsv
        .lines()
        .skip(1)
        .filter_map(|row| {
            let cols: Vec<&str> = row.split('\t').collect();
            (cols.len() >= 4 && !REASONER_RULES.contains(&cols[0])).then(|| {
                (
                    cols[0].to_owned(),
                    cols[1].to_owned(),
                    cols[2].to_owned(),
                    cols[3].to_owned(),
                )
            })
        })
        .collect();
    assert_eq!(expected.len(), 29, "rows without reasoner");
    found.sort();
    expected.sort();
    assert_eq!(found, expected);
}

#[test]
fn the_check_of_acme_mfg_does_not_depend_on_the_age_of_the_cache() {
    let acme = acme();
    let check = |cache: &Folder| check_acme(&acme.path, &cache.path.join("cache"));
    let fresh = check(&web_cache(Duration::ZERO));
    assert!(fresh.contains("Resolved from the web, cached "), "{fresh}");
    assert_eq!(check(&web_cache(Duration::from_secs(60))), fresh);

    // What the cache holds still shows: without the copies the imports do not resolve.
    let without = check(&folder());
    assert_ne!(without, fresh);
    let missing = |output: &str| output.matches("the cache has no copy").count();
    assert_eq!(missing(&without), missing(&fresh) + 2, "{without}");
    assert!(!without.contains("Resolved from the web"), "{without}");
}

#[test]
fn pizza_diagnostics_snapshot() {
    let cache = folder();
    let run = noesis(&[
        "check",
        corpus("pizza/pizza.ttl").as_str(),
        "--offline",
        "--cache",
        cache.path.as_str(),
    ]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    insta::assert_snapshot!(run.stdout);
}

fn severity(severity: Severity) -> &'static str {
    severity.name()
}

/// Offline without a cache, OWL-Time and PROV-O do not resolve either.
#[test]
fn check_offline_without_cache() {
    let acme = acme();
    let root = acme.path.clone();
    let cache = folder();
    let run = noesis(&[
        "check",
        root.as_str(),
        "--offline",
        "--cache",
        cache.path.as_str(),
    ]);
    assert_eq!(run.code, Some(1));
    insta::assert_snapshot!(run.stdout);
}

/// The deliberately broken files of the corpus: each syntax error costs only its block, or the file does not load.
#[test]
fn check_reports_parse_errors() {
    let entries = testkit::ontologies(Group::Small);
    testkit::require_present(&entries);
    let cache = folder();
    let run = noesis(&[
        "check",
        corpus("edge-cases").as_str(),
        "--offline",
        "--cache",
        cache.path.as_str(),
    ]);
    assert_eq!(run.code, Some(1));
    insta::assert_snapshot!(run.stdout);
}

#[test]
fn check_clean_file_succeeds() {
    let cache = folder();
    let run = noesis(&[
        "check",
        corpus("pizza/pizza.ttl").as_str(),
        "--offline",
        "--cache",
        cache.path.as_str(),
    ]);
    // Only errors fail the check; warnings and informational findings still appear.
    assert_eq!(run.code, Some(0), "{}", run.stdout);
    assert!(run.stdout.contains("\n0 errors, "), "{}", run.stdout);
}

#[test]
fn diff_mfg_v2() {
    let cache = folder();
    let old = corpus("acme-mfg/ontologies/mfg.ttl");
    let new = corpus("diff/mfg-v2.ttl");
    let run = noesis(&[
        "diff",
        old.as_str(),
        new.as_str(),
        "--offline",
        "--cache",
        cache.path.as_str(),
    ]);
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    let stdout = run
        .stdout
        .replace(old.as_str(), "acme-mfg/ontologies/mfg.ttl")
        .replace(new.as_str(), "diff/mfg-v2.ttl");
    insta::assert_snapshot!(stdout);
}

/// A file with a broken block is never equal to another, even if the rest of it is.
#[test]
fn a_diff_with_a_broken_block_is_incomplete() {
    const TURTLE: (&str, &str, &str) = (
        "ttl",
        "@prefix : <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/o> a owl:Ontology .\n:A a owl:Class .\n",
        ":B a owl:Class ; ; [ .\n",
    );
    const FUNCTIONAL: (&str, &str, &str) = (
        "ofn",
        "Prefix(:=<http://e/>)\nOntology(<http://e/o>\nDeclaration(Class(:A))\n",
        "SubClassOff(:B :A)\n",
    );
    for (extension, text, broken) in [TURTLE, FUNCTIONAL] {
        let folder = folder();
        let write = |name: &str, text: &str| {
            let file = folder.path.join(name).join(format!("o.{extension}"));
            fs::create_dir_all(folder.path.join(name)).unwrap_or_else(|e| panic!("{e}"));
            let end = if extension == "ofn" { ")\n" } else { "" };
            fs::write(&file, format!("{text}{end}")).unwrap_or_else(|e| panic!("{e}"));
            file
        };
        let whole = write("whole", text);
        let same = write("same", text);
        let defect = write("defect", &format!("{text}{broken}"));
        let other = write(
            "other",
            &text
                .replace("Class(:A)", "Class(:C)")
                .replace(":A a owl:Class", ":C a owl:Class"),
        );
        let crlf = write("crlf", "");
        let bytes = fs::read_to_string(&defect).unwrap_or_else(|e| panic!("{e}"));
        fs::write(&crlf, format!("\u{feff}{}", bytes.replace('\n', "\r\n")))
            .unwrap_or_else(|e| panic!("{e}"));
        let line = text.lines().count() + 1;
        let cache = folder.path.join("cache");
        let run = |old: &Utf8Path, new: &Utf8Path| {
            noesis(&[
                "diff",
                old.as_str(),
                new.as_str(),
                "--offline",
                "--cache",
                cache.as_str(),
            ])
        };
        assert_eq!(run(&whole, &same).code, Some(0), "{extension}");
        assert_eq!(run(&whole, &other).code, Some(1), "{extension}");
        for (old, new, count) in [
            (&defect, &whole, 1),
            (&whole, &defect, 1),
            (&defect, &defect, 2),
            (&defect, &other, 1),
        ] {
            let run = run(old, new);
            assert_eq!(run.code, Some(2), "{extension}: {}", run.stdout);
            assert_eq!(
                run.stderr.matches(&format!("{defect}:{line}:")).count(),
                count,
                "{extension}: {}",
                run.stderr
            );
        }
        let windows = run(&crlf, &whole);
        assert_eq!(windows.code, Some(2), "{extension}");
        assert!(
            windows.stderr.contains(&format!("{crlf}:{line}:")),
            "{extension}: {}",
            windows.stderr
        );
        // What reads is compared all the same.
        assert!(
            run(&defect, &other).stdout.contains("1 added"),
            "{extension}"
        );
    }
}

#[test]
fn diff_of_equal_files_is_empty() {
    let cache = folder();
    let file = corpus("pizza/pizza.ttl");
    let run = noesis(&[
        "diff",
        file.as_str(),
        file.as_str(),
        "--offline",
        "--cache",
        cache.path.as_str(),
    ]);
    assert_eq!(run.code, Some(0));
    assert!(
        run.stdout.ends_with("0 removed, 0 added, 0 changed\n"),
        "{}",
        run.stdout
    );
}

#[test]
fn stats_pizza() {
    let cache = folder();
    let run = noesis(&[
        "stats",
        corpus("pizza/pizza.ttl").as_str(),
        "--offline",
        "--cache",
        cache.path.as_str(),
    ]);
    assert_eq!(run.code, Some(0));
    insta::assert_snapshot!(run.stdout);
}

/// The same ontology in RDF/XML and Turtle has the same figures. (`pizza.omn` has more.)
#[test]
fn stats_agree_across_formats() {
    let cache = folder();
    let options = OpenOptions {
        offline: true,
        cache: Some(cache.path.clone()),
        ..OpenOptions::default()
    };
    let logical = |path: &str| {
        let project = Project::open(&corpus(path), &options).unwrap_or_else(|e| panic!("{e}"));
        project.stats().documents[0].counts.logical_axioms
    };
    let owl = logical("fetched/pizza/pizza.owl");
    assert_eq!(logical("pizza/pizza.ttl"), owl);
    assert!(logical("pizza/pizza.omn") > owl);
}

fn copy(from: &Utf8Path, to: &Utf8Path) {
    fs::copy(from, to).unwrap_or_else(|e| panic!("{from}: {e}"));
}

/// `format` writes the file anew; it reads back to the same model, a second run leaves it alone.
#[test]
fn format_reads_back_to_model() {
    let dir = folder();
    let cache = folder();
    for source in [
        "pizza/pizza.ttl",
        "acme-mfg/ontologies/mfg-de.ttl",
        "pizza/pizza.omn",
    ] {
        let original = corpus(source);
        let file = dir.path.join(original.file_name().unwrap_or("x"));
        copy(&original, &file);
        let open = ["--offline", "--cache", cache.path.as_str()];
        let check = noesis(&[&["format", file.as_str(), "--check"][..], &open].concat());
        assert_eq!(check.code, Some(1), "{source}: {}", check.stdout);
        assert!(
            check.stdout.ends_with(": would change\n"),
            "{}",
            check.stdout
        );
        assert_eq!(
            fs::read(&file).ok(),
            fs::read(&original).ok(),
            "--check writes nothing"
        );

        let run = noesis(&[&["format", file.as_str()][..], &open].concat());
        assert_eq!(run.code, Some(0), "{source}: {}", run.stderr);
        assert!(run.stdout.ends_with(": written\n"), "{}", run.stdout);
        let diff = noesis(&[&["diff", original.as_str(), file.as_str()][..], &open].concat());
        assert_eq!(diff.code, Some(0), "{source}:\n{}", diff.stdout);

        let again = noesis(&[&["format", file.as_str()][..], &open].concat());
        assert!(again.stdout.ends_with(": unchanged\n"), "{}", again.stdout);
        let check = noesis(&[&["format", file.as_str(), "--check"][..], &open].concat());
        assert_eq!(check.code, Some(0));
    }
}

/// `format --to` converts between the formats; the result reads back to the same model.
#[test]
fn format_converts_between_formats() {
    let dir = folder();
    let cache = folder();
    let original = corpus("pizza/pizza.ttl");
    let open = ["--offline", "--cache", cache.path.as_str()];
    for to in ["omn", "ofn", "owx", "owl", "ttl"] {
        let output = dir.path.join(format!("pizza-out.{to}"));
        let run = noesis(
            &[
                &[
                    "format",
                    original.as_str(),
                    "--to",
                    to,
                    "-o",
                    output.as_str(),
                ][..],
                &open,
            ]
            .concat(),
        );
        assert_eq!(run.code, Some(0), "{to}: {}", run.stderr);
        let diff = noesis(&[&["diff", original.as_str(), output.as_str()][..], &open].concat());
        assert_eq!(diff.code, Some(0), "{to}:\n{}", diff.stdout);
    }
    // Without `-o`, the file next to the original with the target's extension.
    let file = dir.path.join("pizza.ttl");
    copy(&original, &file);
    let run = noesis(&[&["format", file.as_str(), "--to", "ofn"][..], &open].concat());
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert!(dir.path.join("pizza.ofn").is_file());
}

/// The name `--to` alone derives may be another file of the user: only one named with `-o` is replaced.
#[test]
fn format_to_another_format_replaces_a_file_only_where_it_is_named() {
    let dir = folder();
    let cache = folder();
    let open = ["--offline", "--cache", cache.path.as_str()];
    let file = dir.path.join("x.ofn");
    let target = dir.path.join("x.ttl");
    fs::write(
        &file,
        "Prefix(:=<http://e/>)\nOntology(<http://e/o>\nDeclaration(Class(:A))\n)\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let own = "# kept by hand\n<http://e/x> a <http://www.w3.org/2002/07/owl#Ontology> .\n";
    fs::write(&target, own).unwrap_or_else(|e| panic!("{e}"));
    let format = |more: &[&str]| {
        noesis(&[&["format", file.as_str(), "--to", "ttl"][..], more, &open].concat())
    };
    let read = || fs::read_to_string(&target).unwrap_or_else(|e| panic!("{e}"));

    let run = format(&[]);
    assert_eq!(run.code, Some(2), "{}", run.stdout);
    assert!(
        run.stderr.contains("x.ttl") && run.stderr.contains("-o"),
        "{}",
        run.stderr
    );
    assert_eq!(read(), own);
    // Named, it is replaced.
    let run = format(&["-o", target.as_str()]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let written = read();
    assert!(!written.contains("kept by hand"), "{written}");
    // It holds the text already: nothing to replace.
    let run = format(&[]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert!(run.stdout.contains("unchanged"), "{}", run.stdout);
    assert_eq!(read(), written);
}

/// A `DisjointClasses` of more than two classes converts to RDF as `owl:AllDisjointClasses` (horned-owl#289 and
/// #342, fixed in our Horned-OWL variant).
#[test]
fn format_converts_nary_disjointness() {
    let dir = folder();
    let cache = folder();
    let output = dir.path.join("pizza.ttl");
    let run = noesis(&[
        "format",
        corpus("pizza/pizza.omn").as_str(),
        "--to",
        "ttl",
        "-o",
        output.as_str(),
        "--offline",
        "--cache",
        cache.path.as_str(),
    ]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let written = fs::read_to_string(&output).unwrap_or_else(|e| panic!("{output}: {e}"));
    assert!(written.contains("owl:AllDisjointClasses"), "{written}");
}

#[test]
fn cli_reports_failures_on_stderr() {
    let run = noesis(&["check", "no/such/folder"]);
    assert_eq!(run.code, Some(2));
    assert!(run.stderr.starts_with("error: "), "{}", run.stderr);
    let run = noesis(&["format", "x.ttl", "--to", "docx"]);
    assert_eq!(run.code, Some(2));
    assert!(run.stderr.contains("unknown format"), "{}", run.stderr);
}

/// RDF types a property only through its declaration: `format` into Turtle refuses an ontology that lacks them
/// unless asked to add them, and then keeps every axiom.
#[test]
fn format_to_rdf_adds_missing_declarations_only_when_asked() {
    let dir = folder();
    let cache = folder();
    let file = dir.path.join("o.ofn");
    std::fs::write(
        &file,
        "Prefix(:=<http://e/>)\nPrefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n\
         Ontology(<http://e/o>\nDeclaration(Class(:A))\nDeclaration(Class(:B))\n\
         SubClassOf(:A ObjectSomeValuesFrom(:p :B))\nSubClassOf(:B DataSomeValuesFrom(:d xsd:integer))\n)\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    // The project's setting comes before the user's, so the test does not depend on the machine.
    std::fs::create_dir_all(dir.path.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(
        dir.path.join(".noesis/settings.toml"),
        "[write]\nmissing_declarations = \"ask\"\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let open = ["--offline", "--cache", cache.path.as_str()];
    let output = dir.path.join("o.ttl");
    let run = noesis(&[&["format", file.as_str(), "--to", "ttl"][..], &open].concat());
    assert_eq!(run.code, Some(2), "{}", run.stdout);
    assert!(run.stderr.contains("--add-declarations"), "{}", run.stderr);
    assert!(!output.exists());
    let run = noesis(
        &[
            &["format", file.as_str(), "--to", "ttl", "--add-declarations"][..],
            &open,
        ]
        .concat(),
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let text = std::fs::read_to_string(&output).unwrap_or_default();
    assert_eq!(text.matches("someValuesFrom").count(), 2, "{text}");
    assert!(
        text.contains("owl#ObjectProperty") && text.contains("owl#DatatypeProperty"),
        "{text}"
    );
}

/// A literal reads back without a declaration of its datatype: `format` neither refuses one that lacks it nor adds it.
#[test]
fn format_needs_no_declaration_of_the_datatype_of_a_literal() {
    let dir = folder();
    let cache = folder();
    let file = dir.path.join("o.ofn");
    std::fs::write(
        &file,
        "Prefix(:=<http://e/>)\nOntology(<http://e/o>\nDeclaration(DataProperty(:d))\n\
         Declaration(NamedIndividual(:i))\nDataPropertyAssertion(:d :i \"5\"^^:celsius)\n)\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    for (format, extension) in [("ttl", "ttl"), ("rdf", "owl"), ("omn", "omn")] {
        for add in [&[][..], &["--add-declarations"]] {
            let output = dir.path.join(format!("o.{extension}"));
            let run = noesis(
                &[
                    &["format", file.as_str(), "--to", format][..],
                    add,
                    &["--offline", "--cache", cache.path.as_str()],
                ]
                .concat(),
            );
            assert_eq!(run.code, Some(0), "{format}: {}", run.stderr);
            let text = std::fs::read_to_string(&output).unwrap_or_default();
            assert!(text.contains("celsius"), "{format}: {text}");
            assert!(!text.contains("Datatype:"), "{format}: {text}");
            assert!(!text.contains("rdfs:Datatype"), "{format}: {text}");
            assert!(!text.contains("rdf-schema#Datatype"), "{format}: {text}");
            std::fs::remove_file(&output).unwrap_or_else(|e| panic!("{e}"));
        }
    }
}

/// A profile whose user settings are `toml`.
fn profile(toml: &str) -> Folder {
    let profile = folder();
    fs::write(profile.path.join("settings.toml"), toml).unwrap_or_else(|e| panic!("{e}"));
    profile
}

/// A rule the user turned off is off, unless the project decides otherwise or leaves the rules of its users out.
#[test]
fn check_follows_the_rules_of_the_user_as_far_as_the_project_does() {
    let project = folder();
    let ontology = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix x: <http://e/x#> .\n<http://e/o> a owl:Ontology .\n";
    fs::write(project.path.join("o.ttl"), ontology).unwrap_or_else(|e| panic!("{e}"));
    let picky = profile("[diagnostics.rules]\n\"prefix.unused\" = false\n");
    let shown = |settings: Option<&str>| {
        if let Some(text) = settings {
            fs::create_dir_all(project.path.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
            fs::write(project.path.join(".noesis/settings.toml"), text)
                .unwrap_or_else(|e| panic!("{e}"));
        }
        noesis_in(&picky.path, &["check", project.path.as_str()])
            .stdout
            .contains("prefix.unused")
    };
    assert!(
        noesis(&["check", project.path.as_str()])
            .stdout
            .contains("prefix.unused")
    );
    assert!(!shown(None));
    assert!(shown(Some(
        "[diagnostics.rules]\n\"prefix.unused\" = \"Warning\"\n"
    )));
    assert!(shown(Some("[diagnostics]\nuser_rules = false\n")));
    assert!(!shown(Some("[diagnostics]\nuser_rules = true\n")));
}

/// Whatever names the windows show, the check names entities by IRI: that is the same for everybody and can be searched
/// for in the files.
#[test]
fn check_prints_iris_whatever_the_rendering() {
    let project = folder();
    let ontology = "@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix : <http://e/o#> .
<http://e/o> a owl:Ontology .
:A a owl:Class ; rdfs:label \"apple\"@en ; rdfs:subClassOf :Gone .
:Gone rdfs:label \"pear\"@en .
";
    fs::write(project.path.join("o.ttl"), ontology).unwrap_or_else(|e| panic!("{e}"));
    let printed = |names: &str| {
        let profile = profile(&format!("[rendering]\nnames = [{names}]\n"));
        noesis_in(&profile.path, &["check", project.path.as_str()]).stdout
    };
    let by_label = printed("\"rdfs:label@en\"");
    assert!(by_label.contains("<http://e/o#Gone>"), "{by_label}");
    assert!(!by_label.contains("pear"), "{by_label}");
    assert_eq!(by_label, printed("\"fragment\""));
}

/// Every command reads the user settings of its profile: offline there, none fetches, the diff on both sides.
#[test]
fn offline_user_setting_keeps_every_command_off_the_network() {
    let server = testkit::http::Server::start(|_| {
        testkit::http::Reply::ok(
            "text/turtle",
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/web> a owl:Ontology .\n",
        )
    });
    let project = folder();
    let ontology = |iri: &str| {
        format!(
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<{iri}> a owl:Ontology ; owl:imports <{}> .\n",
            server.url("/web")
        )
    };
    let old = project.path.join("old.ttl");
    let new = project.path.join("new.ttl");
    fs::write(&old, ontology("http://e/old")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(&new, ontology("http://e/new")).unwrap_or_else(|e| panic!("{e}"));
    let cache = folder();
    let offline = profile(&format!(
        "[cache]\noffline = true\nfolder = '{}'\n",
        cache.path
    ));
    let commands: [Vec<&str>; 4] = [
        vec!["check", old.as_str()],
        vec!["stats", old.as_str()],
        vec!["format", old.as_str(), "--check"],
        vec!["diff", old.as_str(), new.as_str()],
    ];
    for command in &commands {
        let run = noesis_in(&offline.path, command);
        assert_ne!(run.code, Some(2), "{command:?}: {}", run.stderr);
        assert_eq!(server.requests().len(), 0, "{command:?} went online");
    }
    // Each command under a profile without the setting fetches: the count above is not blind.
    for command in &commands {
        let online_cache = folder();
        let online = profile(&format!("[cache]\nfolder = '{}'\n", online_cache.path));
        let before = server.requests().len();
        let run = noesis_in(&online.path, command);
        assert_ne!(run.code, Some(2), "{command:?}: {}", run.stderr);
        assert!(
            server.requests().len() > before,
            "{command:?} fetches online"
        );
    }
}

/// The settings file of the user running the tests is not read under a profile: with an offline setting there, a
/// command under an empty profile still fetches.
#[cfg(target_os = "linux")]
#[test]
fn a_profile_hides_the_settings_of_the_user() {
    let server = testkit::http::Server::start(|_| {
        testkit::http::Reply::ok(
            "text/turtle",
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/web> a owl:Ontology .\n",
        )
    });
    let project = folder();
    let file = project.path.join("a.ttl");
    fs::write(
        &file,
        format!(
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/a> a owl:Ontology ; owl:imports <{}> .\n",
            server.url("/web")
        ),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let config = folder();
    fs::create_dir_all(config.path.join("noesis")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        config.path.join("noesis/settings.toml"),
        "[cache]\noffline = true\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (cache, profile) = (folder(), folder());
    let output = Command::new(BIN)
        .env("XDG_CONFIG_HOME", &config.path)
        .args(["--profile", profile.path.as_str(), "stats", file.as_str()])
        .args(["--cache", cache.path.as_str()])
        .output()
        .unwrap_or_else(|e| panic!("noesis starts: {e}"));
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        server.requests().len(),
        1,
        "the user's offline setting leaked"
    );
}
