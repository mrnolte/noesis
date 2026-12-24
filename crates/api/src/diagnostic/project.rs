//! The problems of the project from loading and reading it, with those of the analysis and the languages: what
//! `noesis check` and the Problems window list.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use camino::Utf8Path;
use model::{AxiomId, DocId};
use resolver::{Attempt, Obtained, ProblemKind};
use syntax::{Broken, SourceText};

use crate::diagnostic::{Diagnostic, Location, RichText, Severity, rules};
use crate::project::{DocumentRecord, ProjectState};

impl ProjectState {
    /// The problems of `snapshot`: resolver, syntax and the findings of `analysis`, as the settings
    /// want them; sorted by the file, line and column of their main place.
    pub(crate) fn check_with(
        &self,
        snapshot: &model::Snapshot,
        sources: &syntax::Sources,
        analysis: &analysis::Analysis,
    ) -> Vec<Diagnostic> {
        let _span = tracing::info_span!("check_with").entered();
        let settings = self.diagnostic_settings();
        let mut out = Vec::new();
        out.extend(self.web.diagnostics(self, snapshot, sources));
        out.extend(self.language_findings.diagnostics(self, snapshot, sources));
        out.extend(crate::diagnostic::settings::problems(&self.settings()));
        for problem in &self.problems {
            if let ProblemKind::CatalogIriMismatch { iri, target, .. } = &problem.kind
                && self
                    .doc_of(target)
                    .and_then(|doc| snapshot.document(doc))
                    .is_some_and(|doc| {
                        doc.store().ontology_ids().any(|(_, id)| {
                            [id.iri.as_ref(), id.viri.as_ref()]
                                .into_iter()
                                .flatten()
                                .any(|i| i.as_ref() == iri)
                        })
                    })
            {
                continue;
            }
            if let ProblemKind::ImportUnresolved { iri, .. } = &problem.kind
                && !self
                    .doc_of(&problem.file)
                    .and_then(|doc| snapshot.document(doc))
                    .is_some_and(|doc| doc.store().import_of(iri).is_some())
            {
                continue;
            }
            out.push(self.diagnostic(problem, snapshot, sources));
        }
        let duplicates_wanted = crate::diagnostic::settings::effective(
            &settings,
            rules::SYNTAX_DUPLICATE_STATEMENT,
            Severity::Warning,
        )
        .is_some();
        for info in &self.documents {
            if let Some(source) = sources.get(info.id) {
                // The document's path when it is the same file: shared with the other places in it.
                let file = snapshot
                    .document(info.id)
                    .map(|d| d.shared_path())
                    .filter(|path| path.as_ref() == info.path.as_path())
                    .map_or_else(|| Arc::from(info.path.as_path()), Arc::clone);
                for broken in source.broken() {
                    out.push(parse_error(info, &file, source, broken));
                }
                // Looked for only while the rule is on: the search evaluates the statements of equal text again.
                if duplicates_wanted {
                    for duplicate in source.duplicate_statements() {
                        out.push(duplicate_statement(info, &file, source, duplicate));
                    }
                }
            }
        }
        let locator = crate::diagnostic::locate::Locator { snapshot, sources };
        let cx = crate::diagnostic::fixes::FixContext {
            snapshot,
            context: crate::diagnostic::fixes::Imports::Known(analysis.context()),
            languages: &self.project_languages,
        };
        for finding in analysis.findings() {
            if !crate::diagnostic::render::shown(finding) {
                continue;
            }
            let default =
                analysis::rule_info(finding.rule).map_or(Severity::Warning, |r| r.severity.into());
            let Some(severity) =
                crate::diagnostic::settings::effective(&settings, finding.rule, default)
            else {
                continue;
            };
            out.push(crate::diagnostic::render::diagnostic(
                finding, severity, &locator, &cx,
            ));
        }
        for (finding, locations) in crate::diagnostic::residual::findings(self, snapshot, sources) {
            let mut diagnostic = crate::diagnostic::render::diagnostic(
                &Arc::new(finding),
                Severity::Warning,
                &locator,
                &cx,
            );
            diagnostic.locations = locations;
            out.push(diagnostic);
        }
        // The same problem seen from two documents (a property of an import both load) is one problem.
        crate::diagnostic::dedupe(&mut out);
        self.settle(snapshot, &settings, out)
    }

    /// The language problems of `snapshot` alone, settled like [`ProjectState::check_with`] settles all: they
    /// replace their rules' problems in the index while the rest stays.
    pub(crate) fn language_diagnostics(
        &self,
        snapshot: &model::Snapshot,
        sources: &syntax::Sources,
    ) -> Vec<Diagnostic> {
        let mut out = self.language_findings.diagnostics(self, snapshot, sources);
        crate::diagnostic::dedupe(&mut out);
        self.settle(snapshot, &self.diagnostic_settings(), out)
    }

    /// Marks, anchors, severities and suppressions of the problems `out`, sorted by file, line and column.
    fn settle(
        &self,
        snapshot: &model::Snapshot,
        settings: &settings::DiagnosticSettings,
        mut out: Vec<Diagnostic>,
    ) -> Vec<Diagnostic> {
        // Only a place with a model target has a name `suppressions.toml` can hold.
        for d in &mut out {
            d.suppressible = d.location().is_some_and(|l| l.anchor.is_some());
        }
        // Places without a model target that lie in a document: the document as a whole.
        for l in out
            .iter_mut()
            .flat_map(|d| d.locations.iter_mut().chain(d.related.iter_mut()))
        {
            if l.anchor.is_none()
                && let Some(doc) = l.doc
            {
                // A place with an axiom (an import of the document) is its row; else the document as a whole.
                l.anchor = Some(match l.axiom {
                    Some(axiom) => crate::diagnostic::Anchor::Row {
                        axiom: axiom.into(),
                        iri: None,
                        literal: None,
                    },
                    None => crate::diagnostic::Anchor::Document { doc: doc.into() },
                });
                l.view = Some(crate::view::ViewRef::Ontology { doc: doc.into() });
            }
        }
        // Rules and severities as the settings want them.
        out = out
            .into_iter()
            .filter_map(|mut d| {
                d.severity = crate::diagnostic::settings::effective(settings, d.rule, d.severity)?;
                Some(d)
            })
            .collect();
        if let Some(root) = self.settings_root() {
            match settings::read_suppressions(root) {
                Ok(entries) => {
                    crate::diagnostic::suppress::retain_unsuppressed(
                        self, snapshot, &mut out, &entries,
                    );
                }
                Err(err) => tracing::warn!(%err, "cannot read the suppressions"),
            }
        }
        crate::diagnostic::sort(&mut out);
        out
    }

    fn diagnostic(
        &self,
        problem: &resolver::Problem,
        snapshot: &model::Snapshot,
        sources: &syntax::Sources,
    ) -> Diagnostic {
        let cx = Problem {
            state: self,
            problem,
        };
        match &problem.kind {
            ProblemKind::CatalogRepeated {
                iri,
                other_line,
                other_range,
            } => cx.catalog_repeated(iri, *other_line, other_range),
            ProblemKind::CatalogDuplicate {
                iri,
                other_line,
                other_range,
                targets,
            } => cx.mapped_twice(iri, &problem.file, *other_line, other_range, targets),
            ProblemKind::CatalogConflict {
                iri,
                other,
                other_line,
                other_range,
                targets,
            } => cx.mapped_twice(iri, other, *other_line, other_range, targets),
            ProblemKind::CatalogIriMismatch {
                iri,
                declared,
                target,
            } => cx.iri_mismatch(iri, declared, target, snapshot, sources),
            ProblemKind::LoadFailed {
                message,
                unreadable: true,
            } => cx.unreadable(message),
            ProblemKind::LoadFailed { message, .. } => cx.load_failed(message),
            ProblemKind::CatalogUnreadable { message } => cx.catalog_unreadable(message),
            ProblemKind::CatalogTargetMissing { name, target } => {
                cx.target_missing(name.as_deref(), target)
            }
            ProblemKind::CatalogRewriteTargetMissing { start, folder } => {
                cx.rewrite_target_missing(start, folder)
            }
            ProblemKind::CatalogShadowed { iri, by, by_line } => cx.shadowed(iri, by, *by_line),
            ProblemKind::ImportUnresolved { iri, attempts } => Diagnostic::new(
                rules::IMPORT_UNRESOLVED,
                Severity::Error,
                self.import_location(&problem.file, iri, snapshot, sources),
                RichText::new()
                    .text("The import ")
                    .ontology(iri.clone())
                    .text(" does not resolve"),
                describe_attempts(attempts),
            ),
            ProblemKind::NoLocalCopy {
                iri,
                importers,
                source,
            } => cx.no_local_copy(iri, importers, source),
        }
    }

    fn doc_of(&self, path: &Utf8Path) -> Option<DocId> {
        self.documents.iter().find(|d| d.path == path).map(|d| d.id)
    }

    /// The import of `iri` in the document `file`: the IRI in the text if the document has a source text.
    fn import_location(
        &self,
        file: &Utf8Path,
        iri: &str,
        snapshot: &model::Snapshot,
        sources: &syntax::Sources,
    ) -> Location {
        let Some(doc) = self.doc_of(file) else {
            return Location::file(file);
        };
        let Some(document) = snapshot.document(doc) else {
            let mut location = Location::file(file);
            location.doc = Some(doc);
            return location;
        };
        let shared = if **document.shared_path() == *file {
            Arc::clone(document.shared_path())
        } else {
            Arc::from(file)
        };
        let mut location = Location::file(Arc::clone(&shared));
        location.doc = Some(doc);
        let Some(key) = document.store().import_of(iri) else {
            return location;
        };
        location.axiom = Some(AxiomId { doc, key });
        if let Some(source) = sources.get(doc)
            && let Some(range) = source
                .spans(key)
                .iter()
                .flat_map(|span| span.ranges.iter())
                .max_by_key(|range| range.start)
        {
            // Turtle and RDF/XML: the object of `owl:imports`, the IRI itself.
            let line = location.axiom;
            location = Location::in_source(shared, source.text(), range.clone());
            location.doc = Some(doc);
            location.axiom = line;
        }
        location
    }
}

/// One problem of loading or resolving, with the project it is in: what each kind needs to become a diagnostic.
struct Problem<'a> {
    state: &'a ProjectState,
    problem: &'a resolver::Problem,
}

impl Problem<'_> {
    /// The place of the problem in its file: the range in the catalog's text if it has one, else the file at `line`.
    fn at(&self, line: Option<usize>) -> Location {
        let problem = self.problem;
        let mut location = match (&problem.range, self.state.catalogs.get(&problem.file)) {
            (Some(range), Some(text)) => {
                Location::in_text(problem.file.as_path(), text, range.clone())
            }
            _ => Location::file(problem.file.as_path()),
        };
        if location.line.is_none() {
            location.line = line;
            location.column = problem.column;
        }
        location.doc = self.state.doc_of(&problem.file);
        location
    }

    /// The entry of the catalog at the problem's place as the key of its diagnostic: the file, the kind of entry and
    /// how many entries of that kind come before it.
    fn catalog_entry_key(&self) -> Option<String> {
        let (kind, before) = self.catalog_entry()?;
        Some(format!("{}|{kind:?}|{before}", self.problem.file))
    }

    /// The catalog entry the problem is at, and how many alike are before it.
    fn catalog_entry(&self) -> Option<(syntax::CatalogEntryKind, usize)> {
        let problem = self.problem;
        let raw = self.state.catalogs.get(&problem.file)?;
        let catalog = syntax::read_catalog(raw, &resolver::file_iri(&problem.file)).ok()?;
        let offset = problem.range.as_ref()?.start;
        let index = catalog
            .entries
            .iter()
            .position(|entry| entry.range.contains(&offset))?;
        let kind = catalog.entries[index].kind.clone();
        let before = catalog.entries[..index]
            .iter()
            .filter(|previous| previous.kind == kind)
            .count();
        Some((kind, before))
    }

    /// The place `range` (line `line`) in the catalog `file`.
    fn in_catalog(&self, file: &Utf8Path, line: usize, range: &std::ops::Range<usize>) -> Location {
        let mut location = Location::file(file);
        location.line = Some(line);
        if let Some(text) = self.state.catalogs.get(file) {
            location = Location::in_text(file, text, range.clone());
        }
        location
    }

    fn catalog_repeated(
        &self,
        iri: &str,
        other_line: usize,
        other_range: &std::ops::Range<usize>,
    ) -> Diagnostic {
        let problem = self.problem;
        let mut first = self.in_catalog(&problem.file, other_line, other_range);
        first.doc = self.state.doc_of(&problem.file);
        let mut diagnostic = Diagnostic::new(
            rules::PROJECT_CATALOG_REPEATED,
            Severity::Warning,
            self.at(problem.line),
            RichText::new().ontology(iri.to_owned()).text(format!(
                " is mapped again to the same file as in line {other_line}"
            )),
            RichText::new().text(
                "Within one catalog the first entry wins; this one has no effect and can go.",
            ),
        );
        // The entry and how many equal ones come before it: repetitions on one line are distinct problems, and a
        // line added above keeps the id.
        diagnostic.set_stable_key(&self.catalog_entry_key().unwrap_or_else(|| {
            format!(
                "{}|{iri}|{}",
                problem.file,
                problem.line.unwrap_or_default()
            )
        }));
        diagnostic.related.push(first);
        diagnostic
    }

    /// `iri` mapped to two targets: in the same catalog (`other_file` is the problem's file) or in another one.
    fn mapped_twice(
        &self,
        iri: &str,
        other_file: &Utf8Path,
        other_line: usize,
        other_range: &std::ops::Range<usize>,
        targets: &[String; 2],
    ) -> Diagnostic {
        let problem = self.problem;
        let other = self.in_catalog(other_file, other_line, other_range);
        let mut diagnostic = Diagnostic::new(
            if other_file == problem.file {
                rules::PROJECT_CATALOG_DUPLICATE
            } else {
                rules::PROJECT_CATALOG_CONFLICT
            },
            Severity::Error,
            self.at(problem.line),
            RichText::new()
                .ontology(iri.to_owned())
                .text(" is mapped to different targets"),
            RichText::new()
                .text("The nearest catalog wins; within one catalog the first entry wins."),
        );
        let mut mappings = [
            format!("{}|{}", problem.file, targets[0]),
            format!("{other_file}|{}", targets[1]),
        ];
        mappings.sort();
        // An entry written again says the same as the one before it, and is a problem of its own.
        let again = self.catalog_entry().map_or(0, |(_, before)| before);
        let again = if again > 0 {
            format!("|{again}")
        } else {
            String::new()
        };
        diagnostic.set_stable_key(&format!("{iri}|{mappings:?}{again}"));
        diagnostic.locations.push(other);
        diagnostic
    }

    fn iri_mismatch(
        &self,
        iri: &str,
        declared: &str,
        target: &Utf8Path,
        snapshot: &model::Snapshot,
        sources: &syntax::Sources,
    ) -> Diagnostic {
        let doc = self.state.doc_of(target);
        let declared = doc
            .and_then(|doc| snapshot.document(doc))
            .and_then(|doc| {
                doc.store()
                    .ontology_ids()
                    .find_map(|(_, id)| id.iri.as_ref().map(ToString::to_string))
            })
            .unwrap_or_else(|| declared.to_owned());
        let mut diagnostic = Diagnostic::new(
            rules::PROJECT_CATALOG_IRI_MISMATCH,
            Severity::Error,
            self.at(self.problem.line),
            RichText::new()
                .text("The catalog maps ")
                .ontology(iri.to_owned())
                .text(" to ")
                .file(target.to_owned())
                .text(", which declares ")
                .ontology(declared),
            RichText::new().text("The target is loaded despite the mismatch."),
        );
        if let Some(doc) = doc {
            let (input, prompt) = (crate::diagnostic::InputKind::Iri, "Ontology IRI");
            diagnostic.origin =
                crate::diagnostic::Origin::Fixed(vec![crate::diagnostic::fixes::Planned {
                    fix: crate::diagnostic::QuickFix::new(
                        RichText::new().text("Change Ontology IRI…"),
                        crate::diagnostic::QuickFixKind::Input {
                            input,
                            initial: iri.to_owned(),
                            prompt: prompt.to_owned(),
                        },
                    ),
                    action: crate::diagnostic::fixes::Action::Input {
                        input,
                        initial: iri.to_owned(),
                        prompt: prompt.to_owned(),
                        then: crate::diagnostic::fixes::Then::OntologyIri(doc),
                    },
                }]);
            diagnostic.locations.push(
                crate::diagnostic::locate::Locator { snapshot, sources }.locate(
                    &analysis::Target::Header {
                        doc,
                        part: analysis::HeaderPart::OntologyIri,
                    },
                ),
            );
        }
        diagnostic
    }

    fn unreadable(&self, message: &str) -> Diagnostic {
        Diagnostic::new(
            rules::PROJECT_UNREADABLE,
            Severity::Error,
            self.at(self.problem.line),
            RichText::new()
                .text("The file cannot be read: ")
                .text(message.to_owned()),
            RichText::new().text("The last version that loaded stays loaded."),
        )
    }

    fn load_failed(&self, message: &str) -> Diagnostic {
        // A reader's message may span lines (pest draws the place); the first is the message.
        let (first, rest) = message.split_once('\n').unwrap_or((message, ""));
        let rest = rest.trim_end();
        Diagnostic::new(
            rules::SYNTAX_PARSE_ERROR,
            Severity::Error,
            self.at(self.problem.line),
            RichText::new()
                .text("The file does not load: ")
                .text(first.trim_end().to_owned()),
            if rest.is_empty() {
                RichText::new()
            } else {
                RichText::new().code(rest.to_owned())
            },
        )
    }

    fn catalog_unreadable(&self, message: &str) -> Diagnostic {
        Diagnostic::new(
            rules::SYNTAX_PARSE_ERROR,
            Severity::Error,
            self.at(self.problem.line),
            RichText::new()
                .text("The catalog is not a well-formed XML catalog: ")
                .text(message.to_owned()),
            RichText::new(),
        )
    }

    /// An entry whose target does not exist: `name` mapped to `target`, or without a name the next catalog `target`.
    fn target_missing(&self, name: Option<&str>, target: &Utf8Path) -> Diagnostic {
        let message = match name {
            Some(iri) => RichText::new()
                .text("The catalog maps ")
                .ontology(iri.to_owned())
                .text(" to ")
                .file(target.to_owned())
                .text(", which does not exist"),
            None => RichText::new()
                .text("The next catalog ")
                .file(target.to_owned())
                .text(" does not exist"),
        };
        let mut diagnostic = Diagnostic::new(
            rules::CATALOG_TARGET_MISSING,
            Severity::Error,
            self.at(self.problem.line),
            message,
            RichText::new(),
        );
        diagnostic.set_stable_key(
            &self
                .catalog_entry_key()
                .unwrap_or_else(|| format!("{}|{name:?}|{target}", self.problem.file)),
        );
        diagnostic
    }

    fn rewrite_target_missing(&self, start: &str, folder: &Utf8Path) -> Diagnostic {
        let mut diagnostic = Diagnostic::new(
            rules::CATALOG_REWRITE_TARGET_MISSING,
            Severity::Warning,
            self.at(self.problem.line),
            RichText::new()
                .text("IRIs starting with ")
                .code(start.to_owned())
                .text(" are rewritten to the folder ")
                .file(folder.to_owned())
                .text(", which does not exist"),
            RichText::new(),
        );
        diagnostic.set_stable_key(
            &self
                .catalog_entry_key()
                .unwrap_or_else(|| format!("{}|{start}|{folder}", self.problem.file)),
        );
        diagnostic
    }

    fn shadowed(&self, iri: &str, by: &Utf8Path, by_line: usize) -> Diagnostic {
        let mut related = Location::file(by);
        related.line = Some(by_line);
        let mut diagnostic = Diagnostic {
            related: vec![related],
            ..Diagnostic::new(
                rules::CATALOG_SHADOWED,
                Severity::WeakWarning,
                self.at(self.problem.line),
                RichText::new()
                    .ontology(iri.to_owned())
                    .text(" is mapped to the same file before, in ")
                    .file(by.to_owned())
                    .text(format!(" line {by_line}; this entry is never used")),
                RichText::new(),
            )
        };
        diagnostic.set_stable_key(
            &self
                .catalog_entry_key()
                .unwrap_or_else(|| format!("{}|{iri}|{by}", self.problem.file)),
        );
        diagnostic
    }

    fn no_local_copy(
        &self,
        iri: &str,
        importers: &[camino::Utf8PathBuf],
        source: &resolver::WebSource,
    ) -> Diagnostic {
        let mut message = RichText::new()
            .text("The import ")
            .ontology(iri.to_owned())
            .text(" of ");
        for (i, importer) in importers.iter().enumerate() {
            if i > 0 {
                message = message.text(", ");
            }
            message = message.file(importer.clone());
        }
        let how = how(source, SystemTime::now());
        Diagnostic::new(
            rules::CATALOG_NO_LOCAL_COPY,
            Severity::WeakWarning,
            self.at(self.problem.line),
            message.text(" resolves only from the web"),
            RichText::new().text(format!("Resolved from the web, {how}.")),
        )
    }
}

fn describe_attempts(attempts: &[Attempt]) -> RichText {
    let mut text = RichText::new();
    for (i, attempt) in attempts.iter().enumerate() {
        let first = i == 0;
        if !first {
            text = text.text("; ");
        }
        let start = |capital: &str, lower: &str| if first { capital } else { lower }.to_owned();
        text = match attempt {
            Attempt::CatalogTargetMissing {
                catalog,
                line,
                target,
            } => text
                .text(start("The catalog ", "the catalog "))
                .file(catalog.clone())
                .text(format!(" line {line} maps it to "))
                .file(target.clone())
                .text(", which does not exist"),
            Attempt::NotHttp => text.text(start("It", "it") + " is neither a file nor a web IRI"),
            Attempt::Offline => {
                text.text(start("Offline", "offline") + ", and the cache has no copy")
            }
            Attempt::Http { status } => {
                text.text(start("The", "the") + &format!(" web returns HTTP {status}"))
            }
            Attempt::Network { message } => {
                text.text(start("The", "the") + &format!(" request fails: {message}"))
            }
        };
    }
    if text.is_empty() {
        text
    } else {
        text.text(".")
    }
}

/// How the content of `source` was obtained, in words, seen at `now`. A cached version past its validity says only
/// that: the source does not tell whether the server was asked in vain or not at all.
fn how(source: &resolver::WebSource, now: SystemTime) -> String {
    let age = age(now.duration_since(source.fetched).unwrap_or_default());
    match source.how {
        Obtained::Fetched => "fetched now".to_owned(),
        Obtained::Revalidated => format!("cached {age}, confirmed by the server"),
        Obtained::Cached { stale: false } => format!("cached {age}"),
        Obtained::Cached { stale: true } => {
            format!("cached {age}, which may be out of date")
        }
    }
}

/// How long ago something `age` old was, coarsely („cached 2 h ago“).
fn age(age: Duration) -> String {
    let seconds = age.as_secs();
    match seconds {
        0..60 => "less than a minute ago".to_owned(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86_400 => format!("{} h ago", seconds / 3600),
        86_400..172_800 => "1 day ago".to_owned(),
        _ => format!("{} days ago", seconds / 86_400),
    }
}

fn duplicate_statement(
    info: &DocumentRecord,
    file: &Arc<Utf8Path>,
    source: &SourceText,
    duplicate: &syntax::DuplicateStatement,
) -> Diagnostic {
    let text = source.text();
    let at = |range: std::ops::Range<usize>| {
        let mut location = Location::in_source(Arc::clone(file), text, range);
        location.doc = Some(info.id);
        location
    };
    let first = at(duplicate.first.clone());
    let mut diagnostic = Diagnostic::new(
        rules::SYNTAX_DUPLICATE_STATEMENT,
        Severity::Warning,
        at(duplicate.range.clone()),
        RichText::new().text(format!(
            "This statement is the same as the one in line {}",
            text.line_number(duplicate.first.start)
        )),
        RichText::new().text(
            "Both read as the same triples, except that a blank node without a label is a fresh one in each: the \
             second may make another anonymous individual.",
        ),
    );
    // Block ids survive moving an unchanged block, unlike line and column.
    let block = |range: std::ops::Range<usize>| {
        source.stable_block_id(range.clone()).map_or_else(
            || text.slice(range).trim().to_owned(),
            |id| format!("block:{id}"),
        )
    };
    diagnostic.set_stable_key(&format!(
        "{}|{}|{}",
        info.path,
        block(duplicate.range.clone()),
        block(duplicate.first.clone())
    ));
    diagnostic.related.push(first.clone());
    diagnostic.origin =
        crate::diagnostic::Origin::Fixed(vec![crate::diagnostic::fixes::Planned::go(
            "Go to First Statement",
            first,
        )]);
    diagnostic
}

fn parse_error(
    info: &DocumentRecord,
    file: &Arc<Utf8Path>,
    source: &SourceText,
    broken: &Broken,
) -> Diagnostic {
    let (range, message) = crate::source::broken_message(source, broken);
    let mut location = Location::in_source(Arc::clone(file), source.text(), range);
    location.doc = Some(info.id);
    let mut diagnostic = Diagnostic::new(
        rules::SYNTAX_PARSE_ERROR,
        Severity::Error,
        location,
        RichText::new().text(message),
        RichText::new().text(format!(
            "Only the block from line {} is left out; the rest of the document is loaded.",
            broken.line(source.text())
        )),
    );
    // Block ids survive moving an unchanged block, unlike line and column. Keep the text as a fallback for regions
    // outside the syntax block table.
    let key = source
        .stable_block_id(broken.range.clone())
        .map(|id| format!("{}|block:{id}", info.path))
        .unwrap_or_else(|| {
            let block = source.text().slice(broken.range.clone());
            format!("{}|{}", info.path, block.trim())
        });
    diagnostic.set_stable_key(&key);
    diagnostic
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text for content fetched `seconds` ago.
    fn text(seconds: u64, obtained: Obtained) -> String {
        let fetched = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let source = resolver::WebSource {
            iri: "http://e/o".to_owned(),
            fetched,
            how: obtained,
        };
        how(&source, fetched + Duration::from_secs(seconds))
    }

    #[test]
    fn the_age_of_cached_content_changes_its_unit_at_the_limit() {
        const DAY: u64 = 24 * 60 * 60;
        for (seconds, expected) in [
            (0, "less than a minute ago"),
            (59, "less than a minute ago"),
            (60, "1 min ago"),
            (3_599, "59 min ago"),
            (3_600, "1 h ago"),
            (DAY - 1, "23 h ago"),
            (DAY, "1 day ago"),
            (2 * DAY - 1, "1 day ago"),
            (2 * DAY, "2 days ago"),
        ] {
            assert_eq!(
                text(seconds, Obtained::Cached { stale: false }),
                format!("cached {expected}")
            );
            assert_eq!(
                text(seconds, Obtained::Revalidated),
                format!("cached {expected}, confirmed by the server")
            );
            assert_eq!(
                text(seconds, Obtained::Cached { stale: true }),
                format!("cached {expected}, which may be out of date")
            );
        }
    }
}
