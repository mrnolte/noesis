//! Quick fixes in relevance order, planned when they are asked for: a problem holds where it comes from, and the
//! fixes shown and the fix applied are planned from that alike ([`Fixer`]).

use std::sync::Arc;

use analysis::{Target, ids, names};
use commands::Command;
use model::facts::build;
use model::{AxiomId, Comp, Component, DocId, EntityKind, Iri, Snapshot};
use serde::Serialize;
use specta::Type;

use crate::ApiError;
use crate::diagnostic::locate::Locator;
use crate::diagnostic::{Diagnostic, Location, Origin};
use crate::message::{Arg, Message, msg};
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
        prompt: Message,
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
    pub title: Message,
    /// How.
    pub kind: QuickFixKind,
    /// The fix with what it does as planned: a fix of the problem planned to do something else has another key, and
    /// is not the one that was offered.
    pub key: String,
    /// Which fix of the problem it is, whatever it does in detail and however its title words it now: the fix of the
    /// same name is offered in its place once this one is not planned any more.
    pub name: String,
}

impl QuickFix {
    /// The fix `title` that does `kind`, keyed by both, the only one of its problem titled with that message; of
    /// several, each says what it is [`about`](Self::about). [`Fixer::plan`] keys each fix it plans by the action
    /// instead: that key is the one applying a fix looks for, so a fix made here and not planned (a jump at a refusal,
    /// keeping what RDF reads) is never applied by its key.
    pub(crate) fn new(title: Message, kind: QuickFixKind) -> QuickFix {
        let key = key_of(&title, &kind);
        let name = crate::refactor::preview_key(&title.id);
        QuickFix {
            title,
            kind,
            key,
            name,
        }
    }

    /// This fix as the one about `what` among those of its problem that are titled with the same message. What its
    /// title says otherwise, such as a count or a line, is no part of it: that changes while the fix stays the same.
    pub(crate) fn about(mut self, what: &dyn std::fmt::Debug) -> QuickFix {
        self.name = crate::refactor::preview_key(&format!("{}\u{1f}{what:?}", self.title.id));
        self
    }
}

/// The key of a fix or a preview: its title and what it does.
pub(super) fn key_of(title: &Message, does: &dyn std::fmt::Debug) -> String {
    let text = format!("{}\u{1f}{does:?}", title.key());
    crate::refactor::preview_key(&text)
}

/// A row of a preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ChangeRow {
    /// What it shows.
    pub tokens: Vec<TokenDto>,
    /// How deep it lies below the statement shown before it: 0 for a statement, 1 for an annotation of it, 2 for an
    /// annotation of that one.
    pub depth: u32,
}

impl From<Vec<TokenDto>> for ChangeRow {
    fn from(tokens: Vec<TokenDto>) -> ChangeRow {
        ChangeRow { tokens, depth: 0 }
    }
}

/// What a quick fix would change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct QuickFixPreview {
    /// Exactly this change: applying the fix with this key does it or nothing.
    pub key: String,
    /// Absolute paths of all affected files.
    pub files: Vec<camino::Utf8PathBuf>,
    /// The label of the transaction (the undo menu).
    pub label: Message,
    /// Components it adds or that replace others, as the rows show them, each with the annotations it gains.
    pub added: Vec<ChangeRow>,
    /// Components it removes or replaces, each with the annotations that go with it.
    pub removed: Vec<ChangeRow>,
    /// Other changes in words: prefixes, ontology and version IRI.
    pub other: Vec<Message>,
    /// What the user should know before applying it, such as another IRI than usual.
    pub warnings: Vec<Message>,
    /// Whether the UI asks before applying: more than one component changes, or it warns.
    pub confirm: bool,
}

/// What a fix does, for planning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// An undoable change to project files.
    External(super::external::Operation),
    /// These commands, as meant: a statement that becomes one with another is replaced by that one, a statement that
    /// is removed goes with its annotations ([`lost_annotations`]). [`once_each`] makes them what the writer takes.
    Commands(Vec<Command>),
    /// Makes a new object property as the settings make new entities, and says that it is the inverse of `property`
    /// ([`plan_inverse`]).
    Inverse {
        /// The ontology of `property`, which gets both: another one need not know `property`.
        doc: DocId,
        property: Iri,
    },
    /// Jump to a target.
    Navigate(Target),
    /// Jump to a place found with the problem.
    Go(Location),
    /// Ask for a value, then run `then` with it.
    Input {
        input: InputKind,
        initial: String,
        prompt: Message,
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

/// One fix.
#[derive(Clone, Debug)]
pub(crate) struct Fix {
    pub(crate) title: Message,
    pub(crate) action: Action,
    /// What it is about among fixes titled with the same message ([`QuickFix::about`]).
    about: Option<String>,
}

impl Fix {
    /// The fix `title` about `what` among fixes titled with the same message.
    pub(super) fn about(what: &dyn std::fmt::Debug, title: Message, action: Action) -> Fix {
        Fix {
            title,
            action,
            about: Some(format!("{what:?}")),
        }
    }
}

impl From<(Message, Action)> for Fix {
    fn from((title, action): (Message, Action)) -> Fix {
        Fix {
            title,
            action,
            about: None,
        }
    }
}

/// The fixes of a finding, the most relevant first.
#[derive(Default)]
pub(crate) struct Fixes(pub(super) Vec<Fix>);

impl Fixes {
    pub(super) fn push(&mut self, fix: impl Into<Fix>) {
        self.0.push(fix.into());
    }
}

/// A fix as the UI shows it, with what applying it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Planned {
    pub(crate) fix: QuickFix,
    pub(crate) action: Action,
}

impl Planned {
    /// A change of project files as `operation` says, titled `title`.
    pub(crate) fn files(title: Message, operation: super::external::Operation) -> Planned {
        Planned {
            fix: QuickFix::new(title, QuickFixKind::Change { components: 0 }),
            action: Action::External(operation),
        }
    }

    /// A jump to `location`, titled `title`.
    pub(crate) fn go(title: Message, location: Location) -> Planned {
        Planned {
            fix: QuickFix::new(
                title,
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
                state,
            },
        }
    }

    /// The fixes of `d`, the most relevant first: changes to project files, then those of its origin; a problem
    /// of the resolver, the catalogs or the syntax without any jumps to its place.
    pub(crate) fn plan(&self, d: &Diagnostic) -> Vec<Planned> {
        #[cfg(test)]
        PLANNED.with(|planned| planned.set(planned.get() + 1));
        let mut out: Vec<Planned> = super::external::choices(self.state, self.cx.snapshot, d)
            .into_iter()
            .map(|choice| Planned {
                fix: choice.fix,
                action: Action::External(choice.operation),
            })
            .collect();
        match &d.origin {
            Origin::Finding(finding) => {
                out.extend(
                    super::telling::fixes(finding, &self.cx)
                        .into_iter()
                        .map(|fix| Planned {
                            fix: dto(&fix, |t| self.locator.locate(t)),
                            action: fix.action,
                        }),
                );
            }
            Origin::Fixed(fixed) => out.extend(fixed.iter().cloned()),
            Origin::Place => {
                if d.rule == ids::IMPORT_UNRESOLVED
                    && let Some(id) = d.location().and_then(|l| l.axiom)
                {
                    out.push(Planned {
                        fix: QuickFix::new(
                            msg!("fix-remove-import"),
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
                        ids::IMPORT_UNRESOLVED => msg!("fix-go-to-import"),
                        ids::PROJECT_UNREADABLE | ids::PROJECT_LANGUAGE_CHECK_FAILED => {
                            msg!("fix-go-to-file")
                        }
                        ids::SETTINGS_INVALID | ids::SETTINGS_UNKNOWN => msg!("fix-go-to-setting"),
                        ids::SYNTAX_PARSE_ERROR => msg!("fix-go-to-error"),
                        _ => msg!("fix-go-to-catalog-entry"),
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
pub(super) fn add(doc: DocId, component: Component) -> Command {
    Command::AddComponent {
        doc,
        component: Arc::new(model::annotation::annotated(
            component,
            model::Annotations::new(),
        )),
    }
}

pub(super) fn remove(id: AxiomId) -> Command {
    Command::RemoveComponent { id }
}

pub(super) fn replace(id: AxiomId, comp: Comp) -> Command {
    Command::ReplaceComponent {
        id,
        component: Arc::new(comp),
    }
}

/// `commands` where they would write a component the document has already, or write one twice, also with the
/// annotations they give one: it stays once, and what was to become it goes. A document holds each component once.
pub(crate) fn once_each(snapshot: &Snapshot, commands: Vec<Command>) -> Vec<Command> {
    let touched: std::collections::HashSet<AxiomId> = commands
        .iter()
        .filter_map(|command| match command {
            Command::RemoveComponent { id }
            | Command::ReplaceComponent { id, .. }
            | Command::SetAxiomAnnotations { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    let mut written: Vec<(DocId, Arc<Comp>)> = Vec::new();
    let mut there = |doc: DocId, component: &Arc<Comp>| {
        let stays = snapshot
            .document(doc)
            .and_then(|document| document.store().find(component))
            .is_some_and(|key| !touched.contains(&AxiomId { doc, key }));
        let new = (doc, Arc::clone(component));
        let again = written.contains(&new);
        written.push(new);
        stays || again
    };
    commands
        .into_iter()
        .filter_map(|command| match &command {
            Command::AddComponent { doc, component } => {
                (!there(*doc, component)).then_some(command)
            }
            Command::ReplaceComponent { id, component } if there(id.doc, component) => {
                Some(remove(*id))
            }
            Command::SetAxiomAnnotations { id, annotations }
                if snapshot.component(*id).is_some_and(|comp| {
                    let becomes =
                        model::annotation::annotated(comp.component.clone(), annotations.clone());
                    there(id.doc, &Arc::new(becomes))
                }) =>
            {
                Some(remove(*id))
            }
            _ => Some(command),
        })
        .collect()
}

/// The components of `doc` that state `bare`, a component without the annotations of its row, whatever theirs are.
pub(super) fn same_statements<'a>(
    snapshot: &'a Snapshot,
    doc: DocId,
    bare: &Component,
) -> Vec<(AxiomId, &'a Comp)> {
    let Some(document) = snapshot.document(doc) else {
        return Vec::new();
    };
    let store = document.store();
    let keys: Vec<_> = match bare {
        // Its annotations are part of what it states.
        Component::OntologyAnnotation(_) => store
            .by_kind(model::ComponentKind::OntologyAnnotation)
            .collect(),
        _ => store.logically_equal(bare).collect(),
    };
    keys.into_iter()
        .filter_map(|key| Some((AxiomId { doc, key }, store.get(key)?)))
        .filter(|(_, other)| model::annotation::without_row_annotations(&other.component) == *bare)
        .collect()
}

/// How many of the lost annotations a warning names.
const NAMED: usize = 3;

/// The warning that `commands`, as meant ([`Action::Commands`]), lose annotations: those of a statement they remove,
/// unless the same statement stays somewhere with them. `None` if nothing is lost.
pub(crate) fn lost_annotations(snapshot: &Snapshot, commands: &[Command]) -> Option<Message> {
    let removed: std::collections::HashSet<AxiomId> = commands
        .iter()
        .filter_map(|command| match command {
            Command::RemoveComponent { id } => Some(*id),
            _ => None,
        })
        .collect();
    let changed: std::collections::HashSet<AxiomId> = commands
        .iter()
        .filter_map(|command| match command {
            Command::ReplaceComponent { id, .. } | Command::SetAxiomAnnotations { id, .. } => {
                Some(*id)
            }
            _ => None,
        })
        .collect();
    let mut lost: Vec<Arg> = Vec::new();
    for command in commands {
        let Command::RemoveComponent { id } = command else {
            continue;
        };
        let (Some(comp), Some(document)) = (snapshot.component(*id), snapshot.document(id.doc))
        else {
            continue;
        };
        let own = model::annotation::row_annotations(comp);
        if own.is_empty() {
            continue;
        }
        let bare = model::annotation::without_row_annotations(&comp.component);
        // The annotation of an ontology and a statement about an anonymous individual are of one document only.
        let within = matches!(bare, Component::OntologyAnnotation(_))
            || !model::rdf::anonymous_names(comp).is_empty();
        let missing = snapshot
            .documents()
            .map(|document| document.id())
            .filter(|doc| !within || *doc == id.doc)
            .flat_map(|doc| same_statements(snapshot, doc, &bare))
            .filter(|(other, _)| !removed.contains(other) && !changed.contains(other))
            .map(|(_, other)| missing_in(own, model::annotation::row_annotations(other)))
            .min_by_key(Vec::len)
            .unwrap_or_else(|| missing_in(own, &model::Annotations::new()));
        lost.extend(missing.iter().map(|annotation| {
            let tokens = model::tokens::annotation(annotation, document.prefixes());
            Arg::beginning(&tokens, super::telling::LONGEST_TITLE)
        }));
    }
    let count = lost.len();
    let mut named: Vec<Arg> = Vec::new();
    for text in lost {
        if named.len() < NAMED && !named.contains(&text) {
            named.push(text);
        }
    }
    let more = count - named.len();
    (count > 0).then(|| {
        msg!(
            "fix-loses-annotations",
            count = number(count),
            annotations = same(Arg::list_and_more(named, more))
        )
    })
}

/// Those of the annotations `own`, the ones on annotations included, that are not among `others`; if only which
/// belongs to which differs, those on the statement itself.
fn missing_in(own: &model::Annotations, others: &model::Annotations) -> Vec<model::Annotation> {
    fn all(set: &model::Annotations, out: &mut Vec<model::Annotation>) {
        for item in set {
            out.push(model::annotation::with_nested(item, Default::default()));
            all(model::annotation::nested(item), out);
        }
    }
    if own.is_subset(others) {
        return Vec::new();
    }
    let (mut mine, mut theirs) = (Vec::new(), Vec::new());
    all(own, &mut mine);
    all(others, &mut theirs);
    mine.retain(|item| !theirs.contains(item));
    if mine.is_empty() {
        mine = own.difference(others).cloned().collect();
    }
    mine
}

/// Declare only entities the change introduces. A rewrite keeps existing undeclared uses as they
/// were, and an inverse can already include the declaration it needs. Keep the order stable across
/// preview and apply, even if several new axioms use the same name.
pub(crate) fn declare_new_uses(
    snapshot: &Snapshot,
    context: &analysis::Context,
    commands: &mut Vec<Command>,
) {
    use std::collections::{BTreeMap, BTreeSet};

    let mut existing = BTreeSet::new();
    let mut needed = BTreeMap::new();
    for command in commands.iter() {
        let (doc, component) = match command {
            Command::AddComponent { doc, component } => (*doc, component),
            Command::ReplaceComponent { id, component } => {
                if let Some(old) = snapshot.component(*id) {
                    existing.extend(
                        model::facts::facts(old)
                            .uses
                            .into_iter()
                            .map(|(_, iri)| (id.doc, iri)),
                    );
                }
                (id.doc, component)
            }
            _ => continue,
        };
        let facts = model::facts::facts(component);
        if let Some((_, iri)) = facts.declares {
            existing.insert((doc, iri));
        }
        for (kind, iri) in facts.uses {
            needed.entry((doc, iri)).or_insert(kind);
        }
    }
    for ((doc, iri), kind) in needed {
        if !context.knows(snapshot, doc, &iri) && !existing.contains(&(doc, iri.clone())) {
            commands.push(add(doc, model::hierarchy::declaration(kind, &iri)));
        }
    }
}

/// The axioms `from` of one finding, possibly of several documents, rewritten as `component`. Each document that holds
/// some of them keeps its own: its first becomes `component` with the annotations of all of its axioms (equal ones
/// once), and the others become one with it; nothing moves between documents. `None` if `component` names an entity
/// that one of these documents does not know and its axioms did not name: there it would be undeclared, and every other
/// importer of that document would get the change.
pub(super) fn rewrite(
    cx: &FixContext<'_>,
    from: &[AxiomId],
    component: &Component,
) -> Option<Vec<Command>> {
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
        let becomes = model::annotation::annotated(component.clone(), annotations);
        out.push(replace(*first, becomes.clone()));
        out.extend(rest.iter().map(|(id, _)| replace(*id, becomes.clone())));
    }
    Some(out)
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
    pub(crate) state: &'a crate::project::ProjectState,
}

impl FixContext<'_> {
    pub(super) fn comp(&self, id: AxiomId) -> Option<&Comp> {
        self.snapshot.component(id)
    }

    /// The content languages, the first is the default.
    pub(super) fn languages(&self) -> Vec<String> {
        match &self.state.project_languages[..] {
            [] => vec!["en".to_owned()],
            languages => languages.to_vec(),
        }
    }

    /// The file of `doc` as the project shows it: its path, which tells files of one name apart.
    pub(super) fn file(&self, doc: DocId) -> String {
        self.snapshot.document(doc).map_or_else(
            || doc.to_string(),
            |document| self.state.shown(document.path()).text().to_owned(),
        )
    }

    /// The components of `doc` that contain `iri`.
    pub(super) fn mentioning(&self, doc: DocId, iri: &Iri) -> Vec<AxiomId> {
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
    pub(super) fn replace_iri(&self, axioms: &[AxiomId], old: &Iri, new: &Iri) -> Vec<Command> {
        axioms
            .iter()
            .filter_map(|id| {
                let comp = self.comp(*id)?;
                Some(replace(*id, model::manchester::replace_iri(comp, old, new)))
            })
            .collect()
    }
}

#[cfg(test)]
thread_local! {
    /// For how many problems this thread planned the fixes.
    pub(crate) static PLANNED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The words of `name` for a label: a capital right after a digit stays with it, unless a word begins there (`H2O`).
fn label_words(name: &str) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    let mut end = 0;
    for word in model::names::words(name) {
        let at = end + name[end..].find(word).unwrap_or_default();
        let one_letter = word.chars().filter(|c| c.is_alphabetic()).count() == 1;
        match out.last_mut() {
            Some(before) if at == end && one_letter && before.ends_with(char::is_numeric) => {
                *before = &name[at - before.len()..at + word.len()];
            }
            _ => out.push(word),
        }
        end = at + word.len();
    }
    out
}

/// The words of the name of `iri` as a label in `language`: the first word and acronyms as they are, the others in
/// small letters, except in German, whose nouns have capitals.
pub(super) fn label_of(iri: &str, language: Option<&str>) -> String {
    let german = language.is_some_and(|tag| primary(tag) == "de");
    let name = names::readable_name(iri);
    label_words(&name)
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if i == 0 || german || model::names::is_acronym(w) {
                (*w).to_owned()
            } else {
                w.to_lowercase()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// [`label_of`] `iri`, unless its name keeps escapes, which are nothing for a reader.
pub(super) fn label_without_escapes(iri: &str, language: Option<&str>) -> Option<String> {
    (!names::has_escapes(&names::readable_name(iri))).then(|| label_of(iri, language))
}

/// [`label_without_escapes`] `iri` if its name says something; `None` for one of numbers or a code, or an IRI without a
/// name of its own.
pub(super) fn label_in_words(iri: &str, language: Option<&str>) -> Option<String> {
    let name = names::readable_name(iri);
    let named = !names::namespace(iri).is_empty()
        && !names::is_code(&name)
        && label_words(&name).into_iter().any(is_word);
    named.then(|| label_without_escapes(iri, language))?
}

/// The language of the tag `tag` without its region and script, in small letters.
fn primary(tag: &str) -> String {
    tag.split('-').next().unwrap_or_default().to_lowercase()
}

/// A name for the inverse of the property `iri`: `hasPart` → `isPartOf`, `isPartOf` → `hasPart`, else `inverseOf…`.
pub(super) fn inverse_name(iri: &str) -> String {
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

/// The commands of `then` with the value `value`, an IRI as the fields of the views read it, with the prefixes of the
/// document in `snapshot`.
pub(crate) fn plan_input(
    snapshot: &Snapshot,
    then: &Then,
    value: &str,
) -> Result<Vec<Command>, ApiError> {
    let value = value.trim();
    let needed = || ApiError::Invalid(msg!("error-fix-needs-value"));
    if value.is_empty() {
        return Err(needed());
    }
    let named = |doc: &DocId| {
        snapshot
            .document(*doc)
            .and_then(|document| crate::edit::iri_text(value, document.prefixes()))
            .ok_or_else(|| {
                ApiError::Invalid(msg!(
                    "error-no-iri-nor-name",
                    value = code(value.to_owned())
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

/// The label of the inverse of a property labelled `label`, as [`inverse_name`] names it: `has part` → `is part of`,
/// `is part of` → `has part`, else `inverse of …`.
fn inverse_label(label: &str) -> String {
    let capital = label.starts_with(char::is_uppercase);
    let is = if capital { "Is" } else { "is" };
    let has = if capital { "Has" } else { "has" };
    let after = |start: &str| {
        let (first, rest) = label.split_once(' ')?;
        (first == start && !rest.trim().is_empty()).then(|| rest.trim())
    };
    if let Some(rest) = after(has) {
        format!("{is} {rest} of")
    } else if let Some(rest) = after(is)
        .and_then(|rest| rest.strip_suffix(" of").or(rest.strip_suffix(" Of")))
        .filter(|rest| !rest.trim().is_empty())
    {
        format!("{has} {}", rest.trim())
    } else {
        format!("inverse of {label}")
    }
}

/// The label of `iri` that one in `language` is made from: one in that language, else in another variant of it, else
/// without a language. One in another language only if the name of `iri` has no words the new label could be made from
/// instead (`BFO_0000051`): the one its name comes from, whatever the interface speaks. Without a `language` none is another language: one without a
/// language, else in English, as the words added to it are, else the one its name comes from. `None` without any.
fn label_for(
    state: &crate::project::ProjectState,
    snapshot: &Snapshot,
    iri: &Iri,
    language: Option<&str>,
) -> Option<String> {
    let mut properties = state.names.properties();
    if !properties.contains(&model::vocab::RDFS_LABEL) {
        properties.push(model::vocab::RDFS_LABEL);
    }
    let labels: Vec<(String, Option<String>)> = snapshot
        .documents()
        .flat_map(|document| model::label::labels_of(document.store(), iri, &properties))
        .filter(|label| !label.text.trim().is_empty())
        .map(|label| (label.text.trim().to_owned(), label.lang.map(str::to_owned)))
        .collect();
    // Smaller is closer; `None` in another language.
    let distance = |lang: Option<&str>| match (lang, language) {
        (Some(lang), Some(language)) if lang.eq_ignore_ascii_case(language) => Some(0),
        (Some(lang), Some(language)) if primary(lang) == primary(language) => Some(1),
        (Some(lang), None) if primary(lang) == "en" => Some(3),
        (None, _) => Some(2),
        _ => None,
    };
    labels
        .iter()
        .filter_map(|(text, lang)| Some((distance(lang.as_deref())?, text.as_str())))
        .min()
        .map(|(_, text)| text.to_owned())
        .or_else(|| {
            let any = language.is_none() || !has_words(&names::readable_name(iri));
            any.then(|| {
                crate::project::names_for_content(state)
                    .pick(&labels)
                    .map(str::to_owned)
            })
            .flatten()
        })
}

/// Whether `name` says something, unlike the ones numbers make (`BFO_0000051`, `P31`).
fn has_words(name: &str) -> bool {
    !names::is_identifier(name) && model::names::words(name).into_iter().any(is_word)
}

/// Whether `word` has more than one letter.
fn is_word(word: &str) -> bool {
    word.chars().filter(|c| c.is_alphabetic()).count() > 1
}

/// What [`Action::Inverse`] makes, the inverse axiom among the commands; made at `created`, or now. The label comes from
/// the one of `property`, if it has one, else from its name as it reads; the IRI from that name as it is written, with
/// its escapes. An error if the property cannot be made.
pub(crate) fn plan_inverse(
    state: &crate::project::ProjectState,
    snapshot: &Snapshot,
    sources: &syntax::Sources,
    (doc, property): (DocId, &Iri),
    created: Option<String>,
) -> Result<crate::refactor::Made, ApiError> {
    let inverse = inverse_name(property);
    let request = crate::refactor::NewEntityDto {
        kind: crate::view::EntityKindDto::ObjectProperty,
        name: model::names::words(names::local_name(&inverse)).join(" "),
        iri: None,
        parent: None,
        doc: Some(doc.into()),
        created,
    };
    let mut made = crate::refactor::make(state, snapshot, sources, &request, |language, case| {
        label_for(state, snapshot, property, language).map_or_else(
            || crate::refactor::label(&label_of(&inverse, None), case),
            |label| inverse_label(&label),
        )
    })?;
    let inverse = build::inverse(property, &made.iri);
    made.commands.push(add(doc, inverse));
    Ok(made)
}

/// The rows of `annotations` and of those on them, from `depth` on: the tokens of a statement omit them.
fn annotation_rows(
    annotations: &model::Annotations,
    prefixes: &model::Prefixes,
    depth: u32,
    rows: &mut Vec<ChangeRow>,
) {
    for item in annotations {
        rows.push(ChangeRow {
            tokens: crate::view::token_dtos(model::tokens::annotation(item, prefixes)),
            depth,
        });
        annotation_rows(model::annotation::nested(item), prefixes, depth + 1, rows);
    }
}

/// The rows at `depth` of what differs between the annotations `before` and `after` of one statement. Counts each
/// visible property/value pair separately so a change deep in a branch does not repeat all its unchanged ancestors.
fn annotation_changes(
    (before, after): (&model::Annotations, &model::Annotations),
    prefixes: &model::Prefixes,
    depth: u32,
    removed: &mut Vec<ChangeRow>,
    added: &mut Vec<ChangeRow>,
) {
    use std::collections::BTreeMap;
    fn count(set: &model::Annotations, delta: i32, counts: &mut BTreeMap<model::Annotation, i32>) {
        for item in set {
            let flat = model::annotation::with_nested(item, Default::default());
            *counts.entry(flat).or_default() += delta;
            count(model::annotation::nested(item), delta, counts);
        }
    }
    let mut counts = BTreeMap::new();
    count(before, -1, &mut counts);
    count(after, 1, &mut counts);
    for (item, delta) in counts {
        for _ in 0..delta.unsigned_abs() {
            let row = ChangeRow {
                tokens: crate::view::token_dtos(model::tokens::annotation(&item, prefixes)),
                depth,
            };
            if delta < 0 {
                removed.push(row);
            } else {
                added.push(row);
            }
        }
    }
}

/// What `commands` would change in `snapshot`.
pub(crate) fn preview(
    snapshot: &Snapshot,
    label: Message,
    commands: &[Command],
) -> QuickFixPreview {
    let tokens = |doc: DocId, comp: &Comp| -> Vec<TokenDto> {
        let Some(document) = snapshot.document(doc) else {
            let prefixes = model::Prefixes::default();
            return crate::view::token_dtos(model::tokens::component(comp, &prefixes));
        };
        let comp = model::reading::read_as(document.format(), comp);
        crate::view::token_dtos(model::tokens::component(&comp, document.prefixes()))
    };
    // A whole statement with its annotations.
    let rows = |doc: DocId, comp: &Comp, out: &mut Vec<ChangeRow>| {
        out.push(tokens(doc, comp).into());
        let none = model::Prefixes::default();
        let prefixes = snapshot
            .document(doc)
            .map_or(&none, |document| document.prefixes());
        annotation_rows(model::annotation::row_annotations(comp), prefixes, 1, out);
    };
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut other = Vec::new();
    let mut components = 0;
    for command in commands {
        match command {
            Command::AddComponent { doc, component } => {
                components += 1;
                rows(*doc, component, &mut added);
            }
            Command::RemoveComponent { id } => {
                components += 1;
                if let Some(comp) = snapshot.component(*id) {
                    rows(id.doc, comp, &mut removed);
                }
            }
            Command::ReplaceComponent { id, component } => {
                components += 1;
                if let (Some(comp), Some(document)) =
                    (snapshot.component(*id), snapshot.document(id.doc))
                {
                    let before = model::annotation::row_annotations(comp);
                    let after = model::annotation::row_annotations(component);
                    let (old, new) = (tokens(id.doc, comp), tokens(id.doc, component));
                    // The statement shows unless only its annotations change.
                    let shown = old != new || before == after;
                    if shown {
                        removed.push(old.into());
                        added.push(new.into());
                    }
                    annotation_changes(
                        (before, after),
                        document.prefixes(),
                        u32::from(shown),
                        &mut removed,
                        &mut added,
                    );
                }
            }
            Command::SetAxiomAnnotations { id, annotations } => {
                components += 1;
                if let (Some(comp), Some(document)) =
                    (snapshot.component(*id), snapshot.document(id.doc))
                {
                    annotation_changes(
                        (model::annotation::row_annotations(comp), annotations),
                        document.prefixes(),
                        0,
                        &mut removed,
                        &mut added,
                    );
                }
            }
            Command::SetVersionIri { iri, .. } => other.push(match iri {
                Some(iri) => msg!("change-version-iri", iri = entity(iri)),
                None => msg!("change-version-iri-none"),
            }),
            Command::SetOntologyIri { iri, .. } => other.push(match iri {
                Some(iri) => msg!("change-ontology-iri", iri = entity(iri)),
                None => msg!("change-ontology-iri-none"),
            }),
            Command::RemovePrefix { prefix, .. } => other.push(msg!(
                "change-remove-prefix",
                prefix = text(format!("{prefix}:"))
            )),
            Command::SetPrefix {
                prefix, namespace, ..
            } => other.push(msg!(
                "change-set-prefix",
                prefix = text(format!("{prefix}:")),
                namespace = text(format!("<{namespace}>"))
            )),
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
        warnings: Vec::new(),
        confirm: components > 1,
    }
}

/// The key of the preview of `commands` labelled `label` in `snapshot`: the commands and what the components they
/// touch hold, as a component keeps its id when it changes.
pub(crate) fn change_key(snapshot: &Snapshot, label: &Message, commands: &[Command]) -> String {
    let touched: Vec<Option<&Comp>> = commands
        .iter()
        .flat_map(super::rejection::targets)
        .filter_map(|target| match target {
            Target::Component { id, .. } => Some(snapshot.component(id)),
            _ => None,
        })
        .collect();
    key_of(label, &(commands, touched))
}

/// The quick fix the UI shows for `fix`.
pub(crate) fn dto(fix: &Fix, locate: impl Fn(&Target) -> Location) -> QuickFix {
    let shown = QuickFix::new(
        fix.title.clone(),
        match &fix.action {
            Action::External(_) | Action::Inverse { .. } => QuickFixKind::Change { components: 0 },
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
    );
    match &fix.about {
        Some(what) => shown.about(what),
        None => shown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_from_a_name_keeps_the_first_word_and_acronyms() {
        for (name, label) in [
            ("HTTP2Server", "HTTP2 server"),
            ("cuttingToolHolder", "cutting tool holder"),
            ("Dr.Smith", "Dr smith"),
            ("H2OContent", "H2O content"),
            ("Tool2AHolder", "Tool2A holder"),
            ("a1_B", "a1 b"),
            ("Tool2Holder", "Tool2 holder"),
        ] {
            assert_eq!(label_of(&format!("http://e/o#{name}"), None), label);
        }
    }
}
