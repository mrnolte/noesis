//! Writing a document anew or in another format (`noesis format`).

mod common;

use std::fs;

use api::{Format, FormatOutcome, FormatRequest, OpenOptions, Project};
use camino::Utf8PathBuf;

const BOM: &str = "\u{feff}";

/// `text` written to `name` in a new folder, opened as a project; the folder lives as long as it is kept.
fn project_with(name: &str, text: &str) -> (common::Folder, Project, Utf8PathBuf) {
    let folder = common::folder();
    let file = folder.path.join(name);
    fs::write(&file, text).unwrap_or_else(|e| panic!("{e}"));
    let project =
        Project::open(&folder.path, &OpenOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    (folder, project, file)
}

/// The text `format` writes for `file`, into the format `to`.
fn formatted(project: &Project, file: &Utf8PathBuf, to: Option<Format>) -> String {
    let request = FormatRequest {
        to,
        ..FormatRequest::default()
    };
    match project.format(file, &request) {
        Ok(FormatOutcome::Written(path) | FormatOutcome::Unchanged(path)) => {
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("{e}"))
        }
        other => panic!("{other:?}"),
    }
}

/// Every line break of `text` is `\r\n`.
fn assert_crlf(text: &str) {
    assert!(text.contains("\r\n"), "{text:?}");
    assert_eq!(
        text.matches('\n').count(),
        text.matches("\r\n").count(),
        "{text:?}"
    );
}

/// A Turtle file with byte order mark and `\r\n`; the comment of `:A` is `comment`.
fn turtle(comment: &str) -> String {
    format!(
        "{BOM}@prefix : <http://example.org/o#> .\r\n\
         @prefix owl: <http://www.w3.org/2002/07/owl#> .\r\n\
         @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\r\n\
         \r\n\
         <http://example.org/o> a owl:Ontology .\r\n\
         \r\n\
         :A a owl:Class ;\r\n    rdfs:comment \"\"\"{comment}\"\"\" .\r\n"
    )
}

#[test]
fn format_keeps_crlf_for_turtle_and_manchester() {
    // In place; the line break inside the literal is part of its value, not a line end of the file.
    let (_folder, project, file) = project_with("o.ttl", &turtle("one\ntwo"));
    let text = formatted(&project, &file, None);
    assert!(text.starts_with(BOM));
    assert!(text.contains("one\\ntwo"), "{text:?}");
    assert_crlf(&text);
    // Into other formats; the literal keeps its line break as written there (raw, as the file's line end, escaped or
    // as a reference).
    for to in [
        Format::Manchester,
        Format::Turtle,
        Format::NTriples,
        Format::RdfXml,
        Format::Functional,
        Format::OwlXml,
    ] {
        let (_folder, project, file) = project_with("o.ttl", &turtle("one\ntwo"));
        let text = formatted(&project, &file, Some(to));
        assert!(text.starts_with(BOM), "{to:?}");
        let forms = ["one\ntwo", "one\r\ntwo", "one\\ntwo", "one&#10;two"];
        assert!(forms.iter().any(|f| text.contains(f)), "{to:?}: {text:?}");
        let outside = forms.iter().fold(text.clone(), |t, f| t.replace(f, "one"));
        assert_crlf(&outside);
    }
}

/// RDF reads language tags in small letters; the other formats keep them.
#[test]
fn a_language_tag_with_capitals_converts_to_every_format() {
    let source = "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<http://example.org/o>\n\
         Annotation(rdfs:label \"Colour\"@en-GB)\n)\n";
    for (to, tag) in [
        (Format::Turtle, "en-gb"),
        (Format::NTriples, "en-gb"),
        (Format::RdfXml, "en-gb"),
        (Format::Manchester, "en-GB"),
        (Format::OwlXml, "en-GB"),
    ] {
        let (_folder, project, file) = project_with("o.ofn", source);
        let text = formatted(&project, &file, Some(to));
        assert!(text.contains(tag), "{to:?}: {text}");
    }
}

#[test]
fn n_triples_is_a_project_file_and_converts_both_ways() {
    let (folder, project, file) = project_with("o.ttl", &turtle("one"));
    let nt = formatted(&project, &file, Some(Format::NTriples));
    assert!(
        !nt.contains("@prefix")
            && nt
                .trim_start_matches(BOM)
                .lines()
                .all(|l| l.starts_with('<') || l.starts_with("_:")),
        "{nt}"
    );
    // The written file is a document of the project, read as N-Triples, and converts back to Turtle.
    let project =
        Project::open(&folder.path, &OpenOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    let path = folder.path.join("o.nt");
    let info = project
        .document(&path)
        .unwrap_or_else(|| panic!("o.nt is not in the project"));
    let snapshot = project.snapshots().latest();
    let document = snapshot
        .document(info.id)
        .unwrap_or_else(|| panic!("no document"));
    assert_eq!(document.format(), Format::NTriples);
    // The Turtle file is there already: it is named.
    let request = FormatRequest {
        to: Some(Format::Turtle),
        output: Some(file.clone()),
        ..FormatRequest::default()
    };
    let outcome = project
        .format(&path, &request)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(outcome, FormatOutcome::Written(file.clone()));
    let back = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}"));
    // Turtle abbreviates where N-Triples cannot: `a` and statements of several triples.
    assert!(back.contains(" a ") && back.contains(" ;"), "{back}");
    // Formatting it in place keeps N-Triples.
    assert_eq!(formatted(&project, &path, None), nt);
}

/// `write.read_back` comes from the project settings before the user's, as they were when the project opened; a
/// settings file that does not read counts as empty, and the text is read back.
#[test]
fn read_back_follows_the_project_setting() {
    let (folder, project, _) = project_with("o.ttl", &turtle("c"));
    assert_eq!(project.read_back_setting(), api::ReadBack::Check);
    let settings = folder.path.join(".noesis/settings.toml");
    fs::create_dir_all(folder.path.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    let opened =
        || Project::open(&folder.path, &OpenOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    fs::write(&settings, "[write]\nread_back = false\n").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        project.read_back_setting(),
        api::ReadBack::Check,
        "read when opened"
    );
    assert_eq!(opened().read_back_setting(), api::ReadBack::Skip);
    let user = folder.path.join("user.toml");
    fs::write(&user, "[write]\nread_back = true\n").unwrap_or_else(|e| panic!("{e}"));
    let with_user = Project::open_with(
        &folder.path,
        &OpenOptions::default(),
        &api::UserSettings::at(user),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        with_user.read_back_setting(),
        api::ReadBack::Skip,
        "the project's first"
    );
    fs::write(&settings, "[write\nread_back = false\n").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(opened().read_back_setting(), api::ReadBack::Check);
}

#[test]
fn format_errors_are_reported() {
    use api::ApiError;
    let (folder, project, file) = project_with(
        "o.ofn",
        "Prefix(:=<http://example.org/o#>)\nOntology(<http://example.org/o>\nSubObjectPropertyOf(:p :q)\n)\n",
    );
    let before = fs::read(&file).unwrap_or_else(|e| panic!("{e}"));
    // A file the project did not load.
    let other = folder.path.join("other.ttl");
    assert!(matches!(
        project.format(&other, &FormatRequest::default()),
        Err(ApiError::NotLoaded(path)) if path == other
    ));
    // Into a format that needs the declarations the file lacks.
    let request = FormatRequest {
        to: Some(Format::Turtle),
        ..FormatRequest::default()
    };
    let missing = project.format(&file, &request);
    assert!(
        matches!(&missing, Err(ApiError::MissingDeclarations { iris, .. }) if !iris.is_empty()),
        "{missing:?}"
    );
    // Nothing was written.
    assert_eq!(fs::read(&file).unwrap_or_else(|e| panic!("{e}")), before);
}

/// Another name for `file` in its folder: a link where the system makes one without rights, else the name in
/// capitals on a volume that ignores case. `None` where neither is at hand.
fn alias_of(file: &Utf8PathBuf) -> Option<Utf8PathBuf> {
    #[cfg(unix)]
    {
        let alias = file.with_file_name("alias.ttl");
        std::os::unix::fs::symlink(file, &alias).ok()?;
        Some(alias)
    }
    #[cfg(not(unix))]
    {
        let alias = file.with_file_name(file.file_name()?.to_uppercase());
        alias.exists().then_some(alias)
    }
}

#[test]
fn another_name_for_the_source_gets_the_same_protection() {
    use api::ApiError;
    let messy = "@prefix : <http://example.org/o#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://example.org/o> a owl:Ontology .\n:A   a    owl:Class .\n";
    for locked in [true, false] {
        let folder = common::folder();
        let file = folder.path.join("o.ttl");
        fs::write(&file, messy).unwrap_or_else(|e| panic!("{e}"));
        if locked {
            fs::create_dir(folder.path.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
            fs::write(
                folder.path.join(".noesis/settings.toml"),
                "[project]\nlocked = [\"o.ttl\"]\n",
            )
            .unwrap_or_else(|e| panic!("{e}"));
        }
        let project =
            Project::open(&folder.path, &OpenOptions::default()).unwrap_or_else(|e| panic!("{e}"));
        let Some(alias) = alias_of(&file) else {
            return;
        };
        let request = FormatRequest {
            output: Some(alias.clone()),
            ..FormatRequest::default()
        };
        if locked {
            let result = project.format(&file, &request);
            assert!(matches!(result, Err(ApiError::ReadOnly(_))), "{result:?}");
            assert_eq!(fs::read_to_string(&file).unwrap_or_default(), messy);
            continue;
        }
        // Changed after loading: not overwritten through the other name either.
        let theirs = format!("{messy}:B a owl:Class .\n");
        fs::write(&file, &theirs).unwrap_or_else(|e| panic!("{e}"));
        let result = project.format(&file, &request);
        assert!(matches!(result, Err(ApiError::Save(_))), "{result:?}");
        assert_eq!(fs::read_to_string(&file).unwrap_or_default(), theirs);
    }
}

#[test]
fn documents_with_anonymous_individuals_are_written_in_each_format_that_holds_them() {
    // Without label, with one, in an annotation, alike among themselves, and in a chain.
    let text = "@prefix : <http://example.org/o#> .\n\
                @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                <http://example.org/o> a owl:Ontology .\n\
                :A a owl:Class ; rdfs:seeAlso _:x .\n\
                :p a owl:ObjectProperty .\n\
                :i a owl:NamedIndividual ; :p [ a :A ] , [ a :A ] .\n\
                _:x a :A ; :p _:y , :i .\n\
                _:y :p _:z .\n\
                _:z a :A .\n";
    let contents = |project: &Project, path: &Utf8PathBuf| {
        let info = project
            .document(path)
            .unwrap_or_else(|| panic!("{path} is not in the project"));
        let snapshot = project.snapshots().latest();
        let document = snapshot
            .document(info.id)
            .unwrap_or_else(|| panic!("no document"));
        let comps: Vec<model::Comp> = document.store().iter().map(|(_, c)| c.clone()).collect();
        let mut comps = model::rdf::with_canonical_anonymous_names(&comps);
        comps.sort();
        comps
    };
    // Manchester Syntax has no frame for an anonymous individual here.
    for to in [
        Format::Turtle,
        Format::NTriples,
        Format::RdfXml,
        Format::Functional,
        Format::OwlXml,
    ] {
        let (folder, project, file) = project_with("o.ttl", text);
        let before = contents(&project, &file);
        let request = FormatRequest {
            to: Some(to),
            ..FormatRequest::default()
        };
        let written = match project.format(&file, &request) {
            Ok(FormatOutcome::Written(path) | FormatOutcome::Unchanged(path)) => path,
            other => panic!("{to:?}: {other:?}"),
        };
        let again =
            Project::open(&folder.path, &OpenOptions::default()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(contents(&again, &written), before, "{to:?}");
    }
}
