//! Quick fixes in relevance order, planned when they are asked for: a problem holds where it comes from, and the
//! fixes shown and the fix applied are planned from that alike ([`Fixer`]).

use std::sync::Arc;

use analysis::{Finding, FindingKind, Target, ids, names};
use commands::Command;
use model::facts::build;
use model::{AxiomId, Comp, Component, DocId, EntityKind, Iri, Snapshot};
use serde::Serialize;
use specta::Type;

use crate::ApiError;
use crate::diagnostic::locate::Locator;
use crate::diagnostic::{Diagnostic, Location, Origin, RichText};
use crate::dto::SharedStr;
use crate::view::TokenDto;

/// What a fix needs before it can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum InputKind {
    /// A local ontology file.
    FilePath,
    /// An IRI.
    Iri,
    /// A text.
    Text,
}

/// What a quick fix does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum QuickFixKind {
    /// Changes the model in one transaction; with more than one axiom the UI shows the preview first.
    Change {
        /// How many components it changes, if known before planning.
        components: u32,
    },
    /// Jumps to a place.
    Navigate {
        /// Where.
        location: Location,
    },
    /// Asks for a value first, then changes the model.
    Input {
        /// What to ask for.
        input: InputKind,
        /// What the field starts with.
        initial: String,
        /// The label of the field.
        prompt: String,
    },
    /// Applies the refused change the core keeps under `token`, with the components RDF reads back
    /// (`Core::accept_read_back`). Only at the diagnostics of a refusal.
    AcceptReadBack {
        /// The change.
        token: u64,
    },
}

/// A quick fix as the UI offers it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct QuickFix {
    /// What it does, e.g. „Remove Import“.
    pub title: RichText,
    /// How.
    pub kind: QuickFixKind,
    /// The fix with what it does as planned: a fix of the problem planned to do something else has another key, and
    /// is not the one that was offered.
    pub key: String,
}

impl QuickFix {
    /// The fix `title` that does `kind`, keyed by both. [`Fixer::plan`] keys each fix it plans by the action instead:
    /// that key is the one applying a fix looks for, so a fix made here and not planned (a jump at a refusal, keeping
    /// what RDF reads) is never applied by its key.
    pub(crate) fn new(title: RichText, kind: QuickFixKind) -> QuickFix {
        let key = key_of(&title, &kind);
        QuickFix { title, kind, key }
    }
}

/// The key of a fix or a preview: its title and what it does.
pub(super) fn key_of(title: &RichText, does: &dyn std::fmt::Debug) -> String {
    let text = format!("{}\u{1f}{does:?}", title.plain(|p| p.to_string()));
    crate::refactor::preview_key(&text)
}

/// What a quick fix would change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct QuickFixPreview {
    /// Exactly this change: applying the fix with this key does it or nothing.
    pub key: String,
    /// Absolute paths of all affected files.
    pub files: Vec<camino::Utf8PathBuf>,
    /// The label of the transaction (the undo menu).
    pub label: String,
    /// Components it adds or that replace others, as the rows show them.
    pub added: Vec<Vec<TokenDto>>,
    /// Components it removes or replaces.
    pub removed: Vec<Vec<TokenDto>>,
    /// Other changes in words: prefixes, ontology and version IRI.
    pub other: Vec<String>,
    /// Whether the UI asks before applying: more than one component changes.
    pub confirm: bool,
}

/// What a fix does, for planning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// An undoable change to project files.
    External(super::external::Operation),
    /// These commands.
    Commands(Vec<Command>),
    /// Jump to a target.
    Navigate(Target),
    /// Jump to a place found with the problem.
    Go(Location),
    /// Ask for a value, then run `then` with it.
    Input {
        input: InputKind,
        initial: String,
        prompt: String,
        then: Then,
    },
}

/// What a fix with input does with the value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Then {
    OntologyIri(DocId),
    VersionIri(DocId),
    Annotation {
        doc: DocId,
        subject: Option<Iri>,
        property: &'static str,
        lang: Option<String>,
        iri: bool,
    },
    Domain {
        doc: DocId,
        kind: EntityKind,
        property: Iri,
        range: bool,
    },
}

/// One fix: title and action.
pub(crate) type Fix = (RichText, Action);

/// A fix as the UI shows it, with what applying it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Planned {
    pub(crate) fix: QuickFix,
    pub(crate) action: Action,
}

impl Planned {
    /// A jump to `location`, titled `title`.
    pub(crate) fn go(title: &'static str, location: Location) -> Planned {
        Planned {
            fix: QuickFix::new(
                RichText::new().text(title),
                QuickFixKind::Navigate {
                    location: location.clone(),
                },
            ),
            action: Action::Go(location),
        }
    }
}

/// Plans the quick fixes of problems in one revision, for showing them and for applying one: the only way to
/// them, so that what is shown is what is applied.
pub(crate) struct Fixer<'a> {
    state: &'a crate::project::ProjectState,
    locator: Locator<'a>,
    cx: FixContext<'a>,
}

impl<'a> Fixer<'a> {
    /// The fixes in `snapshot` with its source texts, with the imports of its documents.
    pub(crate) fn new(
        state: &'a crate::project::ProjectState,
        snapshot: &'a Snapshot,
        sources: &'a syntax::Sources,
        context: Imports<'a>,
    ) -> Fixer<'a> {
        Fixer {
            state,
            locator: Locator { snapshot, sources },
            cx: FixContext {
                snapshot,
                context,
                languages: &state.project_languages,
            },
        }
    }

    /// The fixes of `d`, the most relevant first: changes to project files, then those of its origin; a problem
    /// of the resolver, the catalogs or the syntax without any jumps to its place.
    pub(crate) fn plan(&self, d: &Diagnostic) -> Vec<Planned> {
        let mut out: Vec<Planned> = super::external::choices(self.state, self.cx.snapshot, d)
            .into_iter()
            .map(|choice| Planned {
                fix: choice.fix,
                action: Action::External(choice.operation),
            })
            .collect();
        match &d.origin {
            Origin::Finding(finding) => {
                out.extend(fixes(finding, &self.cx).into_iter().map(|fix| Planned {
                    fix: dto(&fix, |t| self.locator.locate(t)),
                    action: fix.1,
                }));
            }
            Origin::Fixed(fixed) => out.extend(fixed.iter().cloned()),
            Origin::Place => {
                if d.rule == ids::IMPORT_UNRESOLVED
                    && let Some(id) = d.location().and_then(|l| l.axiom)
                {
                    out.push(Planned {
                        fix: QuickFix::new(
                            RichText::new().text("Remove Import"),
                            QuickFixKind::Change { components: 1 },
                        ),
                        action: Action::Commands(vec![Command::RemoveComponent { id }]),
                    });
                }
                if out.is_empty()
                    && let Some(main) = d.location()
                {
                    // The text of the file at the place, not a row of a view.
                    let location = Location {
                        anchor: None,
                        view: None,
                        ..main.clone()
                    };
                    let title = match d.rule {
                        ids::IMPORT_UNRESOLVED => "Go to Import",
                        ids::PROJECT_UNREADABLE
                        | ids::PROJECT_TARGET_UNUSABLE
                        | ids::PROJECT_LANGUAGE_CHECK_FAILED => "Go to File",
                        ids::SETTINGS_INVALID | ids::SETTINGS_UNKNOWN => "Go to Setting",
                        ids::SYNTAX_PARSE_ERROR => "Go to Error",
                        _ => "Go to Catalog Entry",
                    };
                    out.push(Planned::go(title, location));
                }
            }
        }
        for planned in &mut out {
            planned.fix.key = key_of(&planned.fix.title, &planned.action);
        }
        out
    }

    /// Sets the fixes of every problem of `diagnostics`.
    pub(crate) fn fill(&self, diagnostics: &mut [Diagnostic]) {
        for d in diagnostics {
            let planned = self.plan(d);
            // A list of its own: collecting in place would keep the larger buffer of the plans.
            let mut fixes = Vec::with_capacity(planned.len());
            fixes.extend(planned.into_iter().map(|p| p.fix));
            d.fixes = fixes;
        }
    }
}

/// A new axiom that replaces none; one that does goes through [`rewrite`], which keeps their annotations.
fn add(doc: DocId, component: Component) -> Command {
    Command::AddComponent {
        doc,
        component: Arc::new(model::annotation::annotated(
            component,
            model::Annotations::new(),
        )),
    }
}

fn remove(id: AxiomId) -> Command {
    Command::RemoveComponent { id }
}

fn replace(id: AxiomId, comp: Comp) -> Command {
    Command::ReplaceComponent {
        id,
        component: Arc::new(comp),
    }
}

/// The axioms `from` of one finding, possibly of several documents, rewritten as `component`. Each document that holds
/// some of them keeps its own: its first becomes `component` with the annotations of all of its axioms (equal ones
/// once), the others go; nothing moves between documents. `None` if `component` names an entity that one of these
/// documents does not know and its axioms did not name: there it would be undeclared, and every other importer of
/// that document would get the change.
fn rewrite(cx: &FixContext<'_>, from: &[AxiomId], component: &Component) -> Option<Vec<Command>> {
    let bare = |c: &Component| {
        model::component_iris(&model::annotation::annotated(
            c.clone(),
            model::Annotations::new(),
        ))
    };
    let names = bare(component);
    let mut docs: Vec<DocId> = Vec::new();
    for id in from {
        if !docs.contains(&id.doc) {
            docs.push(id.doc);
        }
    }
    let mut out = Vec::new();
    for doc in docs {
        let own: Vec<(AxiomId, &Comp)> = from
            .iter()
            .filter(|id| id.doc == doc)
            .map(|id| Some((*id, cx.comp(*id)?)))
            .collect::<Option<_>>()?;
        let named: std::collections::HashSet<Iri> = own
            .iter()
            .flat_map(|(_, comp)| bare(&comp.component))
            .collect();
        if names.iter().any(|iri| {
            !named.contains(iri) && !cx.context.of(cx.snapshot).knows(cx.snapshot, doc, iri)
        }) {
            return None;
        }
        let annotations: model::Annotations = own
            .iter()
            .flat_map(|(_, comp)| comp.ann.iter().cloned())
            .collect();
        let ((first, _), rest) = own.split_first()?;
        out.push(replace(
            *first,
            model::annotation::annotated(component.clone(), annotations),
        ));
        out.extend(rest.iter().map(|(id, _)| remove(*id)));
    }
    Some(out)
}

fn text(t: impl Into<SharedStr>) -> RichText {
    RichText::new().text(t)
}

/// The imports of the documents, for the few fixes that ask which entities a document knows.
pub(crate) enum Imports<'a> {
    /// Those an analysis was made with.
    Known(&'a analysis::Context),
    /// Made from the project when a fix first asks: most problems handed out need none, and making them reads the
    /// project's settings.
    Later {
        state: &'a crate::project::ProjectState,
        made: std::cell::OnceCell<analysis::Context>,
    },
}

impl<'a> Imports<'a> {
    /// Imports made from `state` when they are first asked for.
    pub(crate) fn later(state: &'a crate::project::ProjectState) -> Imports<'a> {
        Imports::Later {
            state,
            made: std::cell::OnceCell::new(),
        }
    }

    fn of(&self, snapshot: &Snapshot) -> &analysis::Context {
        match self {
            Imports::Known(context) => context,
            Imports::Later { state, made } => {
                made.get_or_init(|| super::context::context(state, snapshot))
            }
        }
    }
}

/// What the fixes of a finding need to know besides the finding.
pub(crate) struct FixContext<'a> {
    pub(crate) snapshot: &'a Snapshot,
    pub(crate) context: Imports<'a>,
    /// The content languages, the first is the default.
    pub(crate) languages: &'a [String],
}

impl FixContext<'_> {
    fn comp(&self, id: AxiomId) -> Option<&Comp> {
        self.snapshot.component(id)
    }

    fn languages(&self) -> Vec<String> {
        if self.languages.is_empty() {
            vec!["en".to_owned()]
        } else {
            self.languages.to_vec()
        }
    }

    /// The components of `doc` that contain `iri`.
    fn mentioning(&self, doc: DocId, iri: &Iri) -> Vec<AxiomId> {
        self.snapshot
            .document(doc)
            .map(|d| {
                d.store()
                    .by_iri(iri)
                    .map(|key| AxiomId { doc, key })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Replaces `old` by `new` in `axioms`.
    fn replace_iri(&self, axioms: &[AxiomId], old: &Iri, new: &Iri) -> Vec<Command> {
        axioms
            .iter()
            .filter_map(|id| {
                let comp = self.comp(*id)?;
                Some(replace(*id, model::manchester::replace_iri(comp, old, new)))
            })
            .collect()
    }
}

fn component_ids(targets: &[Target]) -> Vec<AxiomId> {
    targets
        .iter()
        .filter_map(|t| match t {
            Target::Component { id, .. } | Target::Literal { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

fn kind_name(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Class => "Class",
        EntityKind::ObjectProperty => "Object Property",
        EntityKind::DataProperty => "Data Property",
        EntityKind::AnnotationProperty => "Annotation Property",
        EntityKind::NamedIndividual => "Individual",
        EntityKind::Datatype => "Datatype",
    }
}

/// Local-name words with the first word and acronyms retained, subsequent words lowercased.
fn label_of(iri: &str) -> String {
    let words = model::names::words(names::local_name(iri));
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if i == 0 || model::names::is_acronym(w) {
                (*w).to_owned()
            } else {
                w.to_lowercase()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A name for the inverse of the property `iri`: `hasPart` → `isPartOf`, `isPartOf` → `hasPart`, else `inverseOf…`.
fn inverse_name(iri: &str) -> String {
    let namespace = names::namespace(iri);
    let local = names::local_name(iri);
    let name = if let Some(rest) = local.strip_prefix("has")
        && rest.starts_with(char::is_uppercase)
    {
        format!("is{rest}Of")
    } else if let Some(rest) = local.strip_prefix("is").and_then(|r| r.strip_suffix("Of"))
        && rest.starts_with(char::is_uppercase)
    {
        format!("has{rest}")
    } else {
        let mut chars = local.chars();
        let first: String = chars
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default();
        format!("inverseOf{first}{}", chars.as_str())
    };
    format!("{namespace}{name}")
}

/// The fixes of `finding`, the most relevant first.
pub(crate) fn fixes(finding: &Finding, cx: &FixContext<'_>) -> Vec<Fix> {
    let mut out: Vec<Fix> = Vec::new();
    let main_doc = finding.targets.first().map(Target::doc);
    let comps = component_ids(&finding.targets);
    match &finding.kind {
        FindingKind::VersionMismatch {
            version,
            span,
            info,
            annotation,
            version_iri,
        } => {
            if let Some(comp) = cx.comp(*annotation)
                && let Some(new) = build::with_text(comp, version)
            {
                out.push((
                    text(format!("Set owl:versionInfo to \u{201c}{version}\u{201d}")),
                    Action::Commands(vec![replace(*annotation, new)]),
                ));
            }
            if let Some(doc) = main_doc
                && let Some(before) = version_iri.get(..span.start)
                && let Some(after) = version_iri.get(span.end..)
            {
                // The span leaves out a leading `v`, so the info goes in without one.
                let info = info.trim_start_matches(['v', 'V']);
                let iri = format!("{before}{info}{after}");
                out.push((
                    text("Set the version IRI to ").entity(iri.clone()),
                    Action::Commands(vec![Command::SetVersionIri {
                        doc,
                        iri: Some(model::iri(&iri)),
                    }]),
                ));
            }
        }
        FindingKind::NoLicense => {
            if let Some(doc) = main_doc {
                out.push((
                    text("Add License…"),
                    Action::Input {
                        input: InputKind::Iri,
                        initial: "https://creativecommons.org/licenses/by/4.0/".to_owned(),
                        prompt: "License IRI".to_owned(),
                        then: Then::Annotation {
                            doc,
                            subject: None,
                            property: "http://purl.org/dc/terms/license",
                            lang: None,
                            iri: true,
                        },
                    },
                ));
            }
        }
        FindingKind::NoLanguage { .. } => {
            if let Some(id) = comps.first()
                && let Some(comp) = cx.comp(*id)
            {
                for lang in cx.languages() {
                    if let Some(new) = build::with_language(comp, &lang) {
                        out.push((
                            text(format!("Tag as @{lang}")),
                            Action::Commands(vec![replace(*id, new)]),
                        ));
                    }
                }
            }
        }
        FindingKind::LabelMissingLanguage { iri, languages } => {
            if let Some(doc) = main_doc {
                for lang in languages {
                    out.push((
                        text(format!("Add Label @{lang}…")),
                        Action::Input {
                            input: InputKind::Text,
                            initial: label_of(iri),
                            prompt: format!("Label @{lang}"),
                            then: Then::Annotation {
                                doc,
                                subject: Some(iri.clone()),
                                property: model::rdfs!("label"),
                                lang: Some(lang.clone()),
                                iri: false,
                            },
                        },
                    ));
                }
            }
        }
        FindingKind::UnusedImport { component, .. } => {
            out.push((
                text("Remove Import"),
                Action::Commands(vec![remove(*component)]),
            ));
        }
        FindingKind::UnusedPrefix { name, unused, .. } => {
            if let Some(doc) = main_doc {
                out.push((
                    text("Remove Prefix ").code(format!("{name}:")),
                    Action::Commands(vec![Command::RemovePrefix {
                        doc,
                        prefix: name.clone(),
                    }]),
                ));
                if unused.len() > 1 {
                    out.push((
                        text(format!("Remove All {} Unused Prefixes", unused.len())),
                        Action::Commands(
                            unused
                                .iter()
                                .map(|prefix| Command::RemovePrefix {
                                    doc,
                                    prefix: prefix.clone(),
                                })
                                .collect(),
                        ),
                    ));
                }
            }
        }
        FindingKind::DuplicateNamespace { name, other, .. } => {
            if let Some(doc) = main_doc {
                out.push((
                    text("Merge into ").code(format!("{other}:")),
                    Action::Commands(vec![Command::RemovePrefix {
                        doc,
                        prefix: name.clone(),
                    }]),
                ));
                out.push((
                    text("Merge into ").code(format!("{name}:")),
                    Action::Commands(vec![Command::RemovePrefix {
                        doc,
                        prefix: other.clone(),
                    }]),
                ));
            }
        }
        FindingKind::PrefixOfUnresolvedImport {
            name,
            import,
            unused,
            ..
        } => {
            if let Some(doc) = main_doc {
                out.push((
                    text("Go to Import"),
                    Action::Navigate(Target::Import {
                        doc,
                        iri: import.clone(),
                    }),
                ));
                if *unused {
                    out.push((
                        text("Remove Prefix ").code(format!("{name}:")),
                        Action::Commands(vec![Command::RemovePrefix {
                            doc,
                            prefix: name.clone(),
                        }]),
                    ));
                }
            }
        }
        FindingKind::Undeclared {
            iri,
            kind,
            similar,
            doc,
        } => {
            let file = crate::names::doc_label(cx.snapshot, *doc);
            out.push((
                text(format!("Declare as {} in {file}", kind_name(*kind))),
                Action::Commands(vec![add(*doc, model::hierarchy::declaration(*kind, iri))]),
            ));
            for candidate in similar {
                out.push((
                    text("Replace with ").entity(candidate),
                    Action::Commands(cx.replace_iri(&comps, iri, candidate)),
                ));
            }
            for alternative in [
                EntityKind::Class,
                EntityKind::ObjectProperty,
                EntityKind::DataProperty,
                EntityKind::AnnotationProperty,
                EntityKind::NamedIndividual,
                EntityKind::Datatype,
            ] {
                if alternative != *kind {
                    out.push((
                        text(format!("Declare as {} Instead", kind_name(alternative))),
                        Action::Commands(vec![add(
                            *doc,
                            model::hierarchy::declaration(alternative, iri),
                        )]),
                    ));
                }
            }
        }
        FindingKind::Deprecated {
            iri,
            replacement: Some(replacement),
        } => {
            if comps.len() > 1
                && let Some(first) = comps.first()
            {
                out.push((
                    text("Replace with ").entity(replacement).text(" here"),
                    Action::Commands(cx.replace_iri(&[*first], iri, replacement)),
                ));
            }
            out.push((
                text("Replace with ")
                    .entity(replacement)
                    .text(if comps.len() > 1 {
                        format!(" in all {} axioms", comps.len())
                    } else {
                        String::new()
                    }),
                Action::Commands(cx.replace_iri(&comps, iri, replacement)),
            ));
        }
        FindingKind::Deprecated { .. } => {
            if let Some(Target::Component { id, .. }) = finding.targets.first() {
                out.push((text("Remove Axiom"), Action::Commands(vec![remove(*id)])));
            }
        }
        FindingKind::Punning { kinds, .. } => {
            for (kind, id) in kinds {
                out.push((
                    text(format!("Remove Declaration as {}", kind_name(*kind))),
                    Action::Commands(vec![remove(*id)]),
                ));
            }
        }
        FindingKind::MissingAnnotation { iri, .. } => {
            let Some(doc) = main_doc else {
                return out;
            };
            if finding.rule == ids::ANNOTATION_MISSING_LABEL {
                let lang = cx.languages().into_iter().next().unwrap_or_default();
                let label = label_of(iri);
                out.push((
                    text(format!("Add Label \u{201c}{label}\u{201d}@{lang}")),
                    Action::Commands(vec![add(
                        doc,
                        model::annotation::assertion(
                            iri,
                            model::annotation::build(
                                model::rdfs!("label"),
                                &label,
                                &model::annotation::ValueType::Language(lang),
                            ),
                        ),
                    )]),
                ));
            } else {
                out.push((
                    text("Add Comment…"),
                    Action::Input {
                        input: InputKind::Text,
                        initial: String::new(),
                        prompt: "Comment".to_owned(),
                        then: Then::Annotation {
                            doc,
                            subject: Some(iri.clone()),
                            property: model::rdfs!("comment"),
                            lang: cx.languages().into_iter().next(),
                            iri: false,
                        },
                    },
                ));
            }
        }
        FindingKind::Entity {
            iri,
            kind,
            axioms,
            missing,
        } => entity_fixes(finding, cx, main_doc, iri, *kind, axioms, missing, &mut out),
        FindingKind::Entities { iris, axioms } => {
            entities_fixes(finding, cx, iris, axioms, &mut out)
        }
        FindingKind::MultipleDomains {
            domains, ranges, ..
        } => {
            for (list, what) in [(domains, "Domains"), (ranges, "Ranges")] {
                if list.len() < 2 {
                    continue;
                }
                let found: Vec<&Comp> = list.iter().filter_map(|id| cx.comp(*id)).collect();
                for (union, how) in [(true, "Union"), (false, "Intersection")] {
                    if let Some(component) = build::combined(&found, union)
                        && let Some(commands) = rewrite(cx, list, &component)
                    {
                        out.push((
                            text(format!("Combine {what} into {how}")),
                            Action::Commands(commands),
                        ));
                    }
                }
            }
        }
        FindingKind::Cycle { classes, axioms } => {
            for (at, id) in axioms.iter().enumerate() {
                let sub = &classes[at];
                let sup = &classes[(at + 1) % classes.len()];
                out.push((
                    text("Remove ").entity(sub).text(" SubClassOf ").entity(sup),
                    Action::Commands(vec![remove(*id)]),
                ));
            }
            let all: Vec<&str> = classes.iter().map(|c| &**c).collect();
            if let Some(commands) = rewrite(cx, axioms, &build::equivalent_all(&all)) {
                out.push((
                    text("Make the Classes Equivalent"),
                    Action::Commands(commands),
                ));
            }
        }
        FindingKind::MisusedAnnotation { label, comment, .. } => {
            if let (Some(l), Some(c)) = (cx.comp(*label), cx.comp(*comment))
                && let Some((new_label, new_comment)) = build::swapped_values(l, c)
            {
                out.push((
                    text("Swap Label and Comment"),
                    Action::Commands(vec![
                        replace(*label, new_label),
                        replace(*comment, new_comment),
                    ]),
                ));
            }
        }
        FindingKind::NamingConvention { iris, .. } => {
            if let (Some(doc), Some(first)) = (main_doc, iris.first()) {
                out.push((
                    text("Go to ").entity(first),
                    Action::Navigate(Target::Entity {
                        doc,
                        iri: first.clone(),
                    }),
                ));
            }
        }
        FindingKind::AnnotationValues { values, lang, .. } => {
            if lang.is_none() {
                // The same annotation in several documents: remove it from all but one.
                for id in values.iter().flatten().skip(1) {
                    let file = crate::names::doc_label(cx.snapshot, id.doc);
                    out.push((
                        text(format!("Remove Duplicate in {file}")),
                        Action::Commands(vec![remove(*id)]),
                    ));
                }
            } else {
                // One value stays with every assertion of it; equal assertions in several documents are the other
                // rule's question.
                for (at, group) in values.iter().enumerate() {
                    let Some(keep) = group.first() else {
                        continue;
                    };
                    // The value as the group has it: without surrounding space; none, no fix.
                    let Some(value) =
                        cx.comp(*keep)
                            .and_then(|c| match model::facts::shape(&c.component) {
                                model::facts::Shape::AnnotationAssertion { value, .. }
                                | model::facts::Shape::OntologyAnnotation { value, .. } => {
                                    value.text().map(|text| text.trim().to_owned())
                                }
                                _ => None,
                            })
                    else {
                        continue;
                    };
                    out.push((
                        text(format!("Keep \u{201c}{value}\u{201d}")),
                        Action::Commands(
                            values
                                .iter()
                                .enumerate()
                                .filter(|(other, _)| *other != at)
                                .flat_map(|(_, group)| group.iter().map(|id| remove(*id)))
                                .collect(),
                        ),
                    ));
                }
            }
        }
        FindingKind::MissingOntologyIri => {
            if let Some(doc) = main_doc {
                let initial = cx
                    .snapshot
                    .document(doc)
                    .map(|d| {
                        let stem = d.path().file_stem().unwrap_or("ontology").to_owned();
                        match d.prefixes().get("") {
                            Some(ns) => ns.trim_end_matches(['#', '/']).to_owned(),
                            None => format!("http://example.org/{stem}"),
                        }
                    })
                    .unwrap_or_default();
                out.push((
                    text("Set Ontology IRI…"),
                    Action::Input {
                        input: InputKind::Iri,
                        initial,
                        prompt: "Ontology IRI".to_owned(),
                        then: Then::OntologyIri(doc),
                    },
                ));
            }
        }
        FindingKind::Document => {
            if finding.rule == ids::MODELING_IRI_FILE_EXTENSION
                && let Some(doc) = main_doc
            {
                let initial = cx
                    .snapshot
                    .document(doc)
                    .and_then(|d| {
                        d.store()
                            .ontology_ids()
                            .next()
                            .and_then(|(_, id)| id.iri.clone())
                    })
                    .map(|iri| {
                        let iri: &str = &iri;
                        match iri.rfind('.') {
                            Some(dot) if dot > iri.rfind('/').unwrap_or(0) => iri[..dot].to_owned(),
                            _ => iri.to_owned(),
                        }
                    })
                    .unwrap_or_default();
                out.push((
                    text("Change Ontology IRI…"),
                    Action::Input {
                        input: InputKind::Iri,
                        initial,
                        prompt: "Ontology IRI".to_owned(),
                        then: Then::OntologyIri(doc),
                    },
                ));
            } else if let Some(target) = finding.targets.first() {
                out.push((
                    text("Go to Ontology Header"),
                    Action::Navigate(target.clone()),
                ));
            }
        }
    }
    // A closure may contain read-only assertions. Offer only fixes that can actually be
    // applied; keeping an imported value can still remove conflicting writable assertions.
    let editable = |doc| {
        cx.snapshot
            .document(doc)
            .is_some_and(|d| d.editable().is_editable())
    };
    out.retain(|(_, action)| match action {
        Action::Commands(commands) => {
            !commands.is_empty()
                && commands
                    .iter()
                    .flat_map(super::rejection::targets)
                    .all(|target| editable(target.doc()))
        }
        Action::Input { then, .. } => {
            let doc = match then {
                Then::OntologyIri(doc)
                | Then::VersionIri(doc)
                | Then::Annotation { doc, .. }
                | Then::Domain { doc, .. } => *doc,
            };
            editable(doc)
        }
        _ => true,
    });
    if out.is_empty()
        && let Some(target) = finding.targets.first()
    {
        out.push((text("Go to Problem"), Action::Navigate(target.clone())));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn entity_fixes(
    finding: &Finding,
    cx: &FixContext<'_>,
    main_doc: Option<DocId>,
    iri: &Iri,
    kind: EntityKind,
    axioms: &[AxiomId],
    missing: &[&'static str],
    out: &mut Vec<Fix>,
) {
    let Some(doc) = main_doc else {
        return;
    };
    let delete = |cx: &FixContext<'_>| -> Action {
        Action::Commands(cx.mentioning(doc, iri).into_iter().map(remove).collect())
    };
    let go = || {
        (
            text("Go to ").entity(iri),
            Action::Navigate(Target::Entity {
                doc,
                iri: iri.clone(),
            }),
        )
    };
    match finding.rule {
        ids::MODELING_IS_RELATIONSHIP => {
            let mut conversion = Vec::new();
            let mut converted = false;
            let mut supported = true;
            for id in cx.mentioning(doc, iri) {
                let Some(comp) = cx.comp(id) else { continue };
                match model::facts::shape(&comp.component) {
                    model::facts::Shape::Declaration
                    | model::facts::Shape::AnnotationAssertion { .. } => {
                        conversion.push(remove(id))
                    }
                    _ => match build::relationship_as_subclass(comp, iri) {
                        Some(comp) => {
                            converted = true;
                            conversion.push(replace(id, comp));
                        }
                        None => {
                            supported = false;
                            break;
                        }
                    },
                }
            }
            if supported && converted {
                out.push((
                    text("Replace with SubClassOf"),
                    Action::Commands(conversion),
                ));
            }
            out.push((text("Delete ").entity(iri), delete(cx)));
        }
        ids::MODELING_UNCONNECTED => {
            out.push((text("Delete ").entity(iri), delete(cx)));
        }
        ids::MODELING_MISSING_DOMAIN_RANGE => {
            for what in missing {
                let range = *what == "range";
                out.push((
                    text(if range {
                        "Add Range…"
                    } else {
                        "Add Domain…"
                    }),
                    Action::Input {
                        input: InputKind::Iri,
                        initial: String::new(),
                        prompt: if range && kind == EntityKind::DataProperty {
                            "Datatype".to_owned()
                        } else {
                            "Class".to_owned()
                        },
                        then: Then::Domain {
                            doc,
                            kind,
                            property: iri.clone(),
                            range,
                        },
                    },
                ));
            }
        }
        ids::MODELING_MISSING_INVERSE => {
            let inverse = inverse_name(iri);
            out.push((
                text("Create Inverse ").entity(inverse.clone()),
                Action::Commands(vec![
                    add(
                        doc,
                        model::hierarchy::declaration(EntityKind::ObjectProperty, &inverse),
                    ),
                    add(doc, build::inverse(iri, &inverse)),
                ]),
            ));
        }
        ids::MODELING_RECURSIVE_DEFINITION
        | ids::MODELING_WRONG_SYMMETRIC
        | ids::MODELING_WRONG_TRANSITIVE => {
            let what = match finding.rule {
                ids::MODELING_WRONG_SYMMETRIC => "Remove Symmetric",
                ids::MODELING_WRONG_TRANSITIVE => "Remove Transitive",
                _ => "Remove Axiom",
            };
            out.push((
                text(what),
                Action::Commands(axioms.iter().map(|id| remove(*id)).collect()),
            ));
        }
        ids::MODELING_SELF_INVERSE => {
            if let Some(id) = axioms.first() {
                if let Some(commands) = rewrite(cx, &[*id], &build::symmetric(iri)) {
                    out.push((text("Make Symmetric"), Action::Commands(commands)));
                }
                out.push((text("Remove Axiom"), Action::Commands(vec![remove(*id)])));
            }
        }
        ids::MODELING_SINGLE_PROPERTY_CHAIN => {
            if let Some(id) = axioms.first()
                && let Some(comp) = cx.comp(*id)
                && let Some(sub) = build::chain_as_sub_property(comp)
                && let Some(commands) = rewrite(cx, &[*id], &sub)
            {
                out.push((
                    text("Replace with SubPropertyOf"),
                    Action::Commands(commands),
                ));
            }
        }
        _ => out.push(go()),
    }
}

fn entities_fixes(
    finding: &Finding,
    cx: &FixContext<'_>,
    iris: &[Iri],
    axioms: &[AxiomId],
    out: &mut Vec<Fix>,
) {
    match finding.rule {
        ids::MODELING_SYNONYM_CLASSES
        | ids::MODELING_WRONG_INVERSE
        | ids::MODELING_INVERSE_OF_SYMMETRIC
        | ids::MODELING_WRONG_EQUIVALENT_PROPERTIES => {
            let what = match finding.rule {
                ids::MODELING_WRONG_INVERSE | ids::MODELING_INVERSE_OF_SYMMETRIC => {
                    "Remove InverseOf"
                }
                _ => "Remove Equivalence",
            };
            out.push((
                text(what),
                Action::Commands(axioms.iter().map(|id| remove(*id)).collect()),
            ));
        }
        ids::MODELING_SAME_LABEL
        | ids::MODELING_EQUIVALENT_CLASSES_MISSING
        | ids::MODELING_EQUIVALENT_PROPERTIES_MISSING => {
            let doc = finding.targets.first().map(Target::doc);
            if let (Some(doc), [a, b, ..]) = (doc, iris) {
                let component = if finding.rule == ids::MODELING_EQUIVALENT_PROPERTIES_MISSING {
                    let kind = cx
                        .snapshot
                        .documents()
                        .flat_map(|d| {
                            d.store()
                                .declarations(a)
                                .map(|(k, _)| k)
                                .collect::<Vec<_>>()
                        })
                        .find(|k| {
                            matches!(k, EntityKind::ObjectProperty | EntityKind::DataProperty)
                        });
                    kind.and_then(|k| build::equivalent_properties(k, a, b))
                } else {
                    Some(build::equivalent_classes(a, b))
                };
                if let Some(component) = component {
                    out.push((
                        text("Declare ")
                            .entity(a)
                            .text(" and ")
                            .entity(b)
                            .text(" Equivalent"),
                        Action::Commands(vec![add(doc, component)]),
                    ));
                }
            }
            for target in finding.targets.iter().skip(1).chain(&finding.related) {
                if let Target::Entity { iri, .. } = target {
                    out.push((text("Go to ").entity(iri), Action::Navigate(target.clone())));
                }
            }
        }
        ids::PROJECT_DUPLICATE_ONTOLOGY_IRI | ids::PROJECT_DUPLICATE_VERSION_IRI => {
            let (Some(doc), Some(iri)) = (finding.targets.first().map(Target::doc), iris.first())
            else {
                return;
            };
            let ontology = finding.rule == ids::PROJECT_DUPLICATE_ONTOLOGY_IRI;
            out.push((
                text(if ontology {
                    "Change Ontology IRI…"
                } else {
                    "Change Version IRI…"
                }),
                Action::Input {
                    input: InputKind::Iri,
                    initial: iri.to_string(),
                    prompt: if ontology {
                        "Ontology IRI"
                    } else {
                        "Version IRI"
                    }
                    .to_owned(),
                    then: if ontology {
                        Then::OntologyIri(doc)
                    } else {
                        Then::VersionIri(doc)
                    },
                },
            ));
            for other in &finding.related {
                out.push((
                    text("Go to the Other File"),
                    Action::Navigate(other.clone()),
                ));
            }
        }
        ids::MODELING_NAMESPACE_HIJACKING => {
            let (Some(iri), Some(Target::Document(owner))) =
                (iris.first(), finding.related.first())
            else {
                return;
            };
            let doc = finding.targets.first().map(Target::doc);
            if let (Some(doc), Some(document)) = (doc, cx.snapshot.document(*owner)) {
                let name = names::local_name(iri);
                let mut candidates: Vec<(usize, Iri)> = document
                    .store()
                    .declared_iris()
                    .filter_map(|(_, c)| {
                        names::similar(name, names::local_name(c)).map(|s| (s, c.clone()))
                    })
                    .collect();
                candidates.sort();
                candidates.dedup_by(|a, b| a.1 == b.1);
                for (_, candidate) in candidates.into_iter().take(3) {
                    out.push((
                        text("Replace with ").entity(&candidate),
                        Action::Commands(cx.replace_iri(&cx.mentioning(doc, iri), iri, &candidate)),
                    ));
                }
            }
            out.push((
                text("Go to Imported Ontology"),
                Action::Navigate(Target::Document(*owner)),
            ));
        }
        _ => {}
    }
}

/// The commands of `then` with the value `value`, an IRI as the fields of the views read it, with the prefixes of the
/// document in `snapshot`.
pub(crate) fn plan_input(
    snapshot: &Snapshot,
    then: &Then,
    value: &str,
) -> Result<Vec<Command>, ApiError> {
    let value = value.trim();
    let needed = || ApiError::Invalid("the quick fix needs a value".to_owned());
    if value.is_empty() {
        return Err(needed());
    }
    let named = |doc: &DocId| {
        snapshot
            .document(*doc)
            .and_then(|document| crate::edit::iri_text(value, document.prefixes()))
            .ok_or_else(|| {
                ApiError::Invalid(format!(
                    "`{value}` is neither an IRI nor a name with a known prefix"
                ))
            })
    };
    Ok(match then {
        Then::OntologyIri(doc) => vec![Command::SetOntologyIri {
            doc: *doc,
            iri: Some(model::iri(&crate::edit::import_iri(value)?)),
        }],
        Then::VersionIri(doc) => vec![Command::SetVersionIri {
            doc: *doc,
            iri: Some(model::iri(&crate::edit::import_iri(value)?)),
        }],
        Then::Annotation {
            doc,
            subject,
            property,
            lang,
            iri,
        } => {
            let (value, value_type) = match lang {
                _ if *iri => (named(doc)?, model::annotation::ValueType::Iri),
                Some(lang) => (
                    value.to_owned(),
                    model::annotation::ValueType::Language(lang.clone()),
                ),
                None => (value.to_owned(), model::annotation::ValueType::Plain),
            };
            let annotation = model::annotation::build(property, &value, &value_type);
            let component = match subject {
                Some(subject) => model::annotation::assertion(subject, annotation),
                None => model::annotation::ontology_annotation(annotation),
            };
            vec![add(*doc, component)]
        }
        Then::Domain {
            doc,
            kind,
            property,
            range,
        } => {
            let value = named(doc)?;
            let component = if *range {
                build::range(*kind, property, &value)
            } else {
                build::domain(*kind, property, &value)
            }
            .ok_or_else(needed)?;
            vec![add(*doc, component)]
        }
    })
}

/// What `commands` would change in `snapshot`.
pub(crate) fn preview(snapshot: &Snapshot, label: String, commands: &[Command]) -> QuickFixPreview {
    let tokens = |doc: DocId, comp: &Comp| -> Vec<TokenDto> {
        let prefixes = snapshot
            .document(doc)
            .map(|d| d.prefixes().clone())
            .unwrap_or_default();
        crate::view::token_dtos(model::tokens::component(comp, &prefixes))
    };
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut other = Vec::new();
    let mut components = 0;
    for command in commands {
        match command {
            Command::AddComponent { doc, component } => {
                components += 1;
                added.push(tokens(*doc, component));
            }
            Command::RemoveComponent { id } => {
                components += 1;
                if let Some(comp) = snapshot.component(*id) {
                    removed.push(tokens(id.doc, comp));
                }
            }
            Command::ReplaceComponent { id, component } => {
                components += 1;
                if let Some(comp) = snapshot.component(*id) {
                    removed.push(tokens(id.doc, comp));
                }
                added.push(tokens(id.doc, component));
            }
            Command::SetVersionIri { iri, .. } => other.push(format!(
                "Version IRI: {}",
                iri.as_ref().map_or("none".to_owned(), |i| format!("<{i}>"))
            )),
            Command::SetOntologyIri { iri, .. } => other.push(format!(
                "Ontology IRI: {}",
                iri.as_ref().map_or("none".to_owned(), |i| format!("<{i}>"))
            )),
            Command::RemovePrefix { prefix, .. } => other.push(format!("Remove prefix {prefix}:")),
            Command::SetPrefix {
                prefix, namespace, ..
            } => other.push(format!("Prefix {prefix}: <{namespace}>")),
            _ => {}
        }
    }
    QuickFixPreview {
        files: commands
            .iter()
            .flat_map(super::rejection::targets)
            .filter_map(|target| {
                snapshot
                    .document(target.doc())
                    .map(|doc| doc.path().to_owned())
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
        key: change_key(snapshot, &label, commands),
        label,
        added,
        removed,
        other,
        confirm: components > 1,
    }
}

/// The key of the preview of `commands` labelled `label` in `snapshot`: the commands and what the components they
/// touch hold, as a component keeps its id when it changes.
pub(crate) fn change_key(snapshot: &Snapshot, label: &str, commands: &[Command]) -> String {
    let touched: Vec<Option<&Comp>> = commands
        .iter()
        .flat_map(super::rejection::targets)
        .filter_map(|target| match target {
            Target::Component { id, .. } => Some(snapshot.component(id)),
            _ => None,
        })
        .collect();
    key_of(
        &RichText::new().text(label.to_owned()),
        &(commands, touched),
    )
}

/// The quick fix the UI shows for `fix`.
pub(crate) fn dto(fix: &Fix, locate: impl Fn(&Target) -> Location) -> QuickFix {
    let (title, action) = fix;
    QuickFix::new(
        title.clone(),
        match action {
            Action::External(_) => QuickFixKind::Change { components: 0 },
            Action::Commands(commands) => QuickFixKind::Change {
                components: u32::try_from(commands.len()).unwrap_or(u32::MAX),
            },
            Action::Navigate(target) => QuickFixKind::Navigate {
                location: locate(target),
            },
            Action::Go(location) => QuickFixKind::Navigate {
                location: location.clone(),
            },
            Action::Input {
                input,
                initial,
                prompt,
                ..
            } => QuickFixKind::Input {
                input: *input,
                initial: initial.clone(),
                prompt: prompt.clone(),
            },
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_from_a_name_keeps_the_first_word_and_acronyms() {
        assert_eq!(label_of("http://e/o#HTTP2Server"), "HTTP2 server");
        assert_eq!(
            label_of("http://e/o#cuttingToolHolder"),
            "cutting tool holder"
        );
        assert_eq!(label_of("http://e/o#Dr.Smith"), "Dr smith");
    }
}
