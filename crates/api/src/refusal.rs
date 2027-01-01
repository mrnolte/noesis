//! What the errors of the crates below say to the user: one message for each of their variants. What a parser or a
//! writer says stays in its own words, and what the system says where it is none of its usual reasons
//! ([`system_error`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;
use std::io;
use std::sync::Arc;

use analysis::Target;
use camino::Utf8Path;
use commands::save::SaveError;
use commands::{ConflictCause, InputError, Rejection, Touch, ViolationKind};
use model::LoadError;
use model::language::{NameProblem, TargetError};
use model::manchester::EntryProblem;
use model::wellformed::Malformed;
use model::{Comp, DocId, Document, ReadOnly, ReadOnlyReason, SerializeError, Snapshot};
use resolver::{LoadFailure, OpenError};
use settings::{Form, Layer, SettingsError, Unfit, Wrong};
use syntax::{
    CatalogError, CatalogProblem, EditError, EditsError, Mismatch, NoForm, NoPlace, NotWritable,
    OnlyPart, ParseError, WriteError, XmlProblem,
};

use crate::message::{Arg, Message, foreign, msg};
use crate::trash::TrashProblem;

/// The messages `items` one after the other, with `; ` between them.
pub(crate) fn joined(
    items: impl IntoIterator<Item = Message, IntoIter: DoubleEndedIterator>,
) -> Message {
    items
        .into_iter()
        .rev()
        .reduce(|rest, first| {
            msg!(
                "list-semicolon",
                first = message(first),
                rest = message(rest)
            )
        })
        .unwrap_or_else(|| foreign(""))
}

/// The IRIs of `entities` in angle brackets, separated by `, `.
fn iris(entities: &[(model::EntityKind, model::Iri)]) -> Arg {
    let iris: Vec<String> = entities.iter().map(|(_, iri)| format!("<{iri}>")).collect();
    Arg::text(iris.join(", "))
}

/// `shown` as it displays itself: ids and revisions.
fn id(shown: impl Display) -> Arg {
    Arg::text(shown.to_string())
}

/// Why the system refused something, in the language of the app: its own words are in the language of the system.
pub fn system_error(err: &io::Error) -> Message {
    use io::ErrorKind as K;
    if cfg!(windows) {
        match err.raw_os_error() {
            // Another program has the file open, or a part of it locked.
            Some(32 | 33) => return msg!("system-in-use"),
            // No such drive, network path or share; the kind would say that the file does not exist.
            Some(15 | 53 | 67) => return msg!("system-unreachable"),
            _ => {}
        }
    }
    match err.kind() {
        K::NotFound => msg!("system-not-found"),
        K::PermissionDenied => msg!("system-denied"),
        K::StorageFull => msg!("system-full"),
        K::ReadOnlyFilesystem => msg!("system-read-only"),
        K::NotADirectory => msg!("system-no-folder"),
        _ => foreign(err.to_string()),
    }
}

pub(crate) fn io(path: &Utf8Path, err: &io::Error) -> Message {
    msg!(
        "error-io",
        file = file(path),
        why = message(system_error(err))
    )
}

pub(crate) fn open(err: &OpenError) -> Message {
    match err {
        OpenError::Io { path, source } => {
            msg!(
                "error-open",
                file = file(path.clone()),
                why = message(system_error(source))
            )
        }
        OpenError::NoCacheFolder => msg!("error-no-cache-folder"),
        OpenError::Cancelled => msg!("error-cancelled"),
    }
}

pub(crate) fn settings(err: &SettingsError) -> Message {
    match err {
        SettingsError::Io { path, source } => io(path, source),
        SettingsError::Syntax { path, why } => msg!(
            "error-io",
            file = file(path.clone()),
            why = message(unfit(why))
        ),
        SettingsError::Newer { path, version } => msg!(
            "error-settings-newer",
            file = file(path.clone()),
            version = same(id(version))
        ),
    }
}

fn unfit(why: &Unfit) -> Message {
    match why {
        Unfit::Toml(said) => foreign(said.clone()),
        Unfit::Change(said) => msg!("unfit-change", why = text(said.clone())),
        Unfit::Table(key) => msg!("unfit-table", key = code(key.clone())),
        Unfit::Tables(key) => msg!("unfit-tables", key = code(key.clone())),
        Unfit::Array(key) => msg!("unfit-array", key = code(key.clone())),
        Unfit::LostEntry(key) => msg!("unfit-lost-entry", key = code(key.clone())),
    }
}

/// What is wrong in a settings file.
pub(crate) fn wrong_setting(wrong: &Wrong) -> Message {
    let named = |name: &str| Arg::code(name.to_owned());
    match wrong {
        Wrong::Unreadable(why) => msg!("setting-unreadable", why = text(why.clone())),
        Wrong::NoUtf8 => msg!("setting-no-utf8"),
        Wrong::NoToml(why) => msg!("setting-no-toml", why = text(why.clone())),
        Wrong::Newer(version) => msg!("setting-newer", version = same(id(version))),
        Wrong::Version => msg!("setting-version"),
        Wrong::Documents => msg!("setting-documents"),
        Wrong::Document(name) => msg!("setting-document", name = same(named(name))),
        Wrong::Level { key, layer } => {
            let layer = match layer {
                Layer::Default => "Default",
                Layer::User => "User",
                Layer::Project => "Project",
                Layer::ProjectLocal => "ProjectLocal",
                Layer::Document => "Document",
            };
            msg!("setting-level", key = same(named(key)), layer = case(layer))
        }
        Wrong::NoSetting(key) => msg!("setting-none", key = same(named(key))),
        Wrong::Form { key, form } => msg!(
            "setting-form",
            key = same(named(key)),
            form = message(setting_form(form))
        ),
        Wrong::Entries(key) => msg!("setting-entries", key = same(named(key))),
        Wrong::Entry { key, name, form } => msg!(
            "setting-entry",
            name = same(named(name)),
            key = same(named(key)),
            form = message(setting_form(form))
        ),
        Wrong::NoFile(key) => msg!("setting-no-file", key = same(named(key))),
        Wrong::SecondFile { key, file } => msg!(
            "setting-second-file",
            key = same(named(key)),
            file = same(named(file))
        ),
        Wrong::RelativeCacheFolder => msg!(
            "setting-relative-cache-folder",
            key = same(named(settings::options::CACHE_FOLDER.key()))
        ),
        Wrong::NoNameSource(entry) => {
            msg!(
                "setting-no-name-source",
                entry = same(named(entry)),
                key = same(named(settings::options::RENDERING_NAMES.key()))
            )
        }
        Wrong::NoProperty { key, property } => msg!(
            "setting-names-no-property",
            property = same(named(property)),
            key = same(named(key))
        ),
        Wrong::NoLanguage { key, tag } => msg!(
            "setting-no-language",
            tag = same(named(tag)),
            key = same(named(key))
        ),
        Wrong::NoNamespace { key, namespace } => msg!(
            "setting-no-namespace",
            namespace = same(named(namespace)),
            key = same(named(key))
        ),
        Wrong::NoIri { key, iri } => msg!(
            "setting-no-iri",
            iri = same(named(iri)),
            key = same(named(key))
        ),
        Wrong::NoFirstId { key, id } => msg!(
            "setting-no-first-id",
            text = same(named(id)),
            key = same(named(key))
        ),
        Wrong::NoRange { key, range } => msg!(
            "setting-no-range",
            text = same(named(range)),
            key = same(named(key))
        ),
        Wrong::NoKind { key, name } => msg!(
            "setting-no-kind",
            name = same(named(name)),
            key = same(named(key))
        ),
        Wrong::NoRule(rule) => msg!("setting-no-rule", rule = same(named(rule))),
        Wrong::NoGroup(group) => msg!("setting-no-group", group = same(named(group))),
    }
}

/// The form a value of the settings takes.
fn setting_form(form: &Form) -> Message {
    // The names but the last, and the last.
    let names = |names: &[&str]| {
        let mut quoted: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
        let last = quoted.pop().unwrap_or_default();
        (Arg::text(quoted.join(", ")), Arg::text(last))
    };
    match form {
        Form::Bool => msg!("form-bool"),
        Form::Int { min, max, millis } => msg!(
            "form-int",
            min = same(id(min)),
            max = same(id(max)),
            unit = case(if *millis { "Millis" } else { "None" })
        ),
        Form::Choice(choices) => {
            let (names, last) = names(choices);
            msg!("form-choice", names = same(names), last = same(last))
        }
        Form::Text => msg!("form-text"),
        Form::Texts => msg!("form-texts"),
        Form::TextList => msg!("form-text-list"),
        Form::Table => msg!("form-table"),
        Form::Tables => msg!("form-tables"),
        Form::Rule(severities) => {
            let (names, last) = names(severities);
            msg!("form-rule", names = same(names), last = same(last))
        }
    }
}

pub(crate) fn save(err: &SaveError) -> Message {
    match err {
        SaveError::UnknownDocument(doc) => msg!("save-unknown", doc = same(id(doc))),
        SaveError::ReadOnly(err) => read_only(err),
        SaveError::RewriteNeedsConfirmation { doc, format } => {
            msg!(
                "save-rewrite",
                doc = same(id(doc)),
                format = same(id(format))
            )
        }
        SaveError::UnsupportedEncoding { doc, encoding } => {
            msg!(
                "save-encoding",
                doc = same(id(doc)),
                encoding = same(id(encoding))
            )
        }
        SaveError::NotInEncoding {
            path,
            encoding,
            character,
        } => msg!(
            "save-character",
            file = file(path.clone()),
            encoding = same(id(encoding)),
            character = same(id(character))
        ),
        SaveError::Serialize(err) => serialize(err),
        SaveError::MissingDeclarations(err) => write(err),
        SaveError::NotWritable(err) => not_writable(err),
        SaveError::ExternallyChanged { path, .. } => {
            msg!("save-changed", file = file(path.clone()))
        }
        SaveError::ExternallyDeleted { path } => msg!("save-deleted", file = file(path.clone())),
        SaveError::Io { path, source } => {
            msg!(
                "save-io",
                file = file(path.clone()),
                why = message(system_error(source))
            )
        }
    }
}

pub(crate) fn serialize(err: &SerializeError) -> Message {
    match err {
        SerializeError::NoWriter(format) => msg!("save-no-writer", format = same(id(format))),
        SerializeError::Write { format, message } => msg!(
            "save-writer-failed",
            format = same(id(format)),
            why = text(message.clone())
        ),
        SerializeError::NotWritable {
            format,
            component,
            reason,
        } => msg!(
            "save-malformed",
            component = text(component.clone()),
            format = same(id(format)),
            why = message(malformed(reason))
        ),
        SerializeError::Lost {
            format,
            components,
            more,
        } => msg!(
            "save-lost",
            format = same(id(format)),
            components = same(some(components.join(", "), *more))
        ),
        SerializeError::Unreadable { format, why } => msg!(
            "save-unreadable",
            format = same(id(format)),
            why = message(load(why))
        ),
    }
}

/// `names`, and how many `more` there are.
pub(crate) fn some(names: String, more: usize) -> Arg {
    Arg::list_and_more([Arg::text(names)], more)
}

pub(crate) fn write(err: &WriteError) -> Message {
    match err {
        WriteError::NotWritable(err) => not_writable(err),
        WriteError::Serialize(err) => serialize(err),
        WriteError::MissingDeclarations { format, entities } => {
            const NAMED: usize = 3;
            let named: Vec<String> = entities
                .iter()
                .take(NAMED)
                .map(|(_, iri)| format!("<{iri}>"))
                .collect();
            msg!(
                "error-missing-declarations",
                format = same(id(format)),
                iris = same(some(named.join(", "), entities.len().saturating_sub(NAMED)))
            )
        }
    }
}

fn read_only(err: &ReadOnly) -> Message {
    let reasons = err.reasons.iter().map(|reason| {
        let reason = match reason {
            ReadOnlyReason::OutsideProject => "OutsideProject",
            ReadOnlyReason::WriteProtected => "WriteProtected",
            ReadOnlyReason::LockedBySetting => "LockedBySetting",
        };
        Arg::message(msg!("read-only-reason", reason = case(reason)))
    });
    msg!(
        "refused-read-only",
        doc = same(id(err.doc)),
        reasons = list(reasons)
    )
}

/// Why the writer refused a change with these `targets`; what else changed as `snapshot` holds it, never as it was.
pub(crate) fn rejection(err: &Rejection, snapshot: &Snapshot, targets: &[Vec<Target>]) -> Message {
    match err {
        Rejection::ReadOnly(documents) => msg!(
            "refused-read-only-documents",
            documents = message(joined(documents.iter().map(read_only)))
        ),
        Rejection::Conflict { cause, .. } => match cause {
            ConflictCause::Overlap(touches) => msg!(
                "refused-conflict",
                changes = message(joined(changes(touches, snapshot)))
            ),
            ConflictCause::HistoryExpired => {
                let docs: BTreeSet<_> = targets.iter().flatten().map(Target::doc).collect();
                let files: Vec<_> = docs
                    .into_iter()
                    .filter_map(|doc| Some(file_of(snapshot.document(doc)?)))
                    .collect();
                if files.is_empty() {
                    msg!("refused-history")
                } else {
                    msg!("refused-history-in", files = list(files))
                }
            }
        },
        Rejection::UnknownRevision { .. } => msg!("refused-revision"),
        Rejection::SourcePending(doc) => msg!("refused-source-pending", doc = same(id(doc))),
        Rejection::Invalid(violations) => msg!(
            "refused-invalid",
            why = message(joined(violations.iter().map(|v| violation(&v.kind))))
        ),
    }
}

fn file_of(document: &Document) -> Arg {
    Arg::file(document.path().to_owned())
}

/// What `touches` are in `snapshot`: the first few one by one, what is gone counted for each file.
fn changes(touches: &[Touch], snapshot: &Snapshot) -> Vec<Message> {
    const NAMED: usize = 3;
    let mut gone: BTreeMap<DocId, usize> = BTreeMap::new();
    let mut out = Vec::new();
    let mut more = 0;
    for touch in touches {
        let Some(document) = snapshot.document(touch.doc()) else {
            let closed = msg!("conflict-file-closed");
            if !out.contains(&closed) {
                out.push(closed);
            }
            continue;
        };
        match change(touch, document) {
            None => *gone.entry(touch.doc()).or_default() += 1,
            Some(change) if out.len() < NAMED => out.push(change),
            Some(_) => more += 1,
        }
    }
    out.extend(gone.into_iter().filter_map(|(doc, count)| {
        let document = snapshot.document(doc)?;
        Some(msg!(
            "conflict-entries-removed",
            count = number(count),
            file = same(file_of(document))
        ))
    }));
    if more > 0 {
        out.push(msg!("conflict-more", count = number(more)));
    }
    out
}

/// What `touch` is now in its `document`; `None` for a component that is gone.
fn change(touch: &Touch, document: &Document) -> Option<Message> {
    let file = file_of(document);
    Some(match touch {
        Touch::Component(at) => {
            let component = document.store().get(at.key)?;
            let tokens = model::tokens::component(component, document.prefixes());
            let shown = Arg::beginning(&tokens, crate::diagnostic::telling::LONGEST_TITLE);
            msg!("conflict-entry", entry = same(shown), file = same(file))
        }
        Touch::Header(_) => {
            let id = document.store().ontology_ids().next().map(|(_, id)| id);
            let iri = id.and_then(|id| id.iri.as_ref());
            let version = id.and_then(|id| id.viri.as_ref());
            match (iri, version) {
                (Some(iri), Some(version)) => msg!(
                    "conflict-header-version",
                    file = same(file),
                    iri = text(iri.to_string()),
                    version = text(version.to_string())
                ),
                (Some(iri), None) => msg!(
                    "conflict-header",
                    file = same(file),
                    iri = text(iri.to_string())
                ),
                (None, _) => msg!("conflict-header-none", file = same(file)),
            }
        }
        Touch::Prefix(_, prefix) => {
            let name = Arg::code(format!("{prefix}:"));
            match document.prefixes().get(prefix) {
                Some(namespace) => msg!(
                    "conflict-prefix",
                    prefix = same(name),
                    file = same(file),
                    namespace = text(namespace.to_owned())
                ),
                None => msg!(
                    "conflict-prefix-removed",
                    prefix = same(name),
                    file = same(file)
                ),
            }
        }
        Touch::Text(_) => msg!("conflict-text", file = same(file)),
    })
}

pub(crate) fn violation(kind: &ViolationKind) -> Message {
    use ViolationKind as V;
    let component = |at: &model::AxiomId| Arg::text(format!("{at:?}"));
    match kind {
        V::UnknownDocument(doc) => msg!("invalid-no-document", doc = same(id(doc))),
        V::UnknownComponent(at) => msg!("invalid-no-component", id = same(component(at))),
        V::KeyInUse(at) => msg!("invalid-key-in-use", id = same(component(at))),
        V::KeyNotIssued(at) => msg!("invalid-key-not-issued", id = same(component(at))),
        V::Duplicate { existing } => msg!("invalid-duplicate", id = same(component(existing))),
        V::Malformed(rule) => malformed(rule),
        V::SeveralOntologyIds { existing } => {
            msg!(
                "invalid-several-ontology-ids",
                id = same(component(existing))
            )
        }
        V::OntologyIdNotMovable(at) => {
            msg!("invalid-ontology-id-stays", id = same(component(at)))
        }
        V::SameDocument(at) => msg!("invalid-same-document", id = same(component(at))),
        V::InvalidPrefixName(prefix) => {
            msg!("invalid-prefix-name", prefix = code(prefix.clone()))
        }
        V::InvalidNamespace(namespace) => msg!("invalid-iri", iri = text(namespace.clone())),
        V::NotWritable { doc, reason } => msg!(
            "invalid-not-writable",
            doc = same(id(doc)),
            why = message(not_writable(reason))
        ),
        V::NoSourceText(doc) => msg!("invalid-no-source", doc = same(id(doc))),
        V::InputNotSupported { doc, language } => msg!(
            "invalid-input-language",
            language = same(id(language)),
            doc = same(id(doc))
        ),
        V::InvalidTextEdits { doc, reason } => msg!(
            "invalid-text-edits",
            doc = same(id(doc)),
            why = message(edits(reason))
        ),
        V::MissingDeclarations {
            doc,
            format,
            entities,
        } => msg!(
            "invalid-missing-declarations",
            format = same(id(format)),
            iris = same(iris(entities)),
            doc = same(id(doc))
        ),
        V::DeclarationStillUsed {
            doc,
            format,
            entities,
        } => msg!(
            "invalid-declaration-used",
            format = same(id(format)),
            iris = same(iris(entities)),
            doc = same(id(doc))
        ),
        V::UnknownPrefix { doc, prefix } => msg!(
            "invalid-unknown-prefix",
            doc = same(id(doc)),
            prefix = code(format!("{prefix}:"))
        ),
    }
}

pub(crate) fn malformed(rule: &Malformed) -> Message {
    match rule {
        Malformed::TooFewOperands {
            construct,
            min,
            found,
        } => msg!(
            "malformed-operands",
            construct = text(*construct),
            min = same(id(min)),
            found = same(id(found))
        ),
        Malformed::NotAbsoluteIri(iri) => msg!("invalid-iri", iri = same(id(iri))),
        Malformed::VersionWithoutOntologyIri => msg!("malformed-version"),
        Malformed::NotAnnotatable(construct) => {
            msg!("malformed-annotated", construct = text(*construct))
        }
    }
}

pub(crate) fn not_writable(err: &NotWritable) -> Message {
    let components = |comps: &[Arc<Comp>]| match comps {
        [] => Arg::message(msg!("text-reads-nothing")),
        comps => {
            let shown: Vec<String> = comps.iter().map(|comp| syntax::describe(comp)).collect();
            Arg::text(shown.join("; "))
        }
    };
    match err {
        NotWritable::SyntaxError { line } => msg!("text-syntax", line = same(id(line))),
        NotWritable::NotLocated(what) => {
            msg!("text-not-located", why = message(no_place(what)))
        }
        NotWritable::NoForm(what) => msg!("text-no-form", why = message(no_form(what))),
        NotWritable::NoOwnOrder(err) => msg!("text-no-order", format = same(id(err.format))),
        NotWritable::NeedsDeclaration(entity) => {
            msg!("text-needs-declaration", entity = text(entity.clone()))
        }
        NotWritable::AmbiguousPrefix(prefix) => {
            msg!("text-ambiguous-prefix", prefix = code(format!("{prefix}:")))
        }
        NotWritable::Partial(what) => msg!("text-partial", why = message(only_part(what))),
        NotWritable::Check(what) => msg!("text-check", why = message(mismatch(what))),
        NotWritable::ReadsDifferently {
            components: held,
            reads_as,
        } => msg!(
            "text-reads-differently",
            components = same(components(held)),
            read = same(components(reads_as))
        ),
        NotWritable::ChangesElsewhere { line } => {
            msg!("text-changes-elsewhere", line = same(id(line)))
        }
        NotWritable::UsedElsewhere {
            entity,
            used_as,
            line,
        } => msg!(
            "text-used-elsewhere",
            entity = code(entity.clone()),
            kind = case(crate::message::kind_case(*used_as)),
            line = same(id(line))
        ),
    }
}

fn no_place(what: &NoPlace) -> Message {
    match what {
        NoPlace::Named(name) => foreign(name.clone()),
        NoPlace::Block(line) => msg!("place-block", line = same(id(line))),
        NoPlace::Header => msg!("place-header"),
        NoPlace::Entry => msg!("place-entry"),
    }
}

fn no_form(what: &NoForm) -> Message {
    match what {
        NoForm::Component(component) => foreign(component.clone()),
        NoForm::Rejected { component, why } => msg!(
            "form-rejected",
            component = text(component.clone()),
            why = text(why.clone())
        ),
        NoForm::Rdf(why) => msg!("form-rdf", why = text(why.clone())),
        NoForm::NoSource => msg!("form-no-source"),
        NoForm::NoSourceIn(format) => msg!("form-no-source-in", format = same(id(format))),
        NoForm::NoHeader => msg!("form-no-header"),
        NoForm::NTriplesPrefix => msg!("form-n-triples-prefix"),
        NoForm::RdfXmlPrefix => msg!("form-rdf-xml-prefix"),
        NoForm::NoRdfElement => msg!("form-no-rdf-element"),
        NoForm::Character(character) => {
            msg!("form-character", character = text(code_point(*character)))
        }
        NoForm::ElementName(iri) => msg!("form-element-name", iri = text(iri.clone())),
    }
}

/// `character` as `U+0001`: one that has no place in a text may not show either.
fn code_point(character: char) -> String {
    format!("U+{:04X}", u32::from(character))
}

fn only_part(what: &OnlyPart) -> Message {
    match what {
        OnlyPart::Line(line) => msg!("part-line", line = same(id(line))),
        OnlyPart::MoveWithInput => msg!("part-move-with-input"),
        OnlyPart::OtherGroup => msg!("part-other-group"),
        OnlyPart::OtherPlace => msg!("part-other-place"),
        OnlyPart::NoEntry(item) => msg!("part-no-entry", item = text(item.clone())),
        OnlyPart::NotInHeader(item) => msg!("part-not-in-header", item = text(item.clone())),
        OnlyPart::EmptyEntry => msg!("part-empty-entry"),
        OnlyPart::TextAfterObjects => msg!("part-text-after-objects"),
    }
}

fn mismatch(what: &Mismatch) -> Message {
    match what {
        Mismatch::Edits(err) => edits(err),
        Mismatch::Tree(err) => edit(err),
        Mismatch::Parse(err) => parse(err),
        Mismatch::Load(err) => load(err),
        Mismatch::RdfXmlInput => msg!("mismatch-rdf-xml-input"),
        Mismatch::NoRejectedStatement => msg!("mismatch-no-rejected-statement"),
        Mismatch::NoStatement(line) => msg!("mismatch-no-statement", line = same(id(line))),
        Mismatch::NotRdfXml => msg!("mismatch-not-rdf-xml"),
        Mismatch::Xml(problem) => xml(problem),
        Mismatch::Missing(component) => {
            msg!("mismatch-missing", component = text(component.clone()))
        }
        Mismatch::Unknown(component) => {
            msg!("mismatch-unknown", component = text(component.clone()))
        }
        Mismatch::StillThere(component) => {
            msg!("mismatch-still-there", component = text(component.clone()))
        }
    }
}

/// Why several edits do not make one.
pub(crate) fn edits(err: &EditsError) -> Message {
    let span = |range: &std::ops::Range<usize>| format!("{}..{}", range.start, range.end);
    match err {
        EditsError::Outside(range) => msg!("edits-outside", range = text(span(range))),
        EditsError::OutOfOrder(range) => msg!("edits-out-of-order", range = text(span(range))),
        EditsError::NotComposed => msg!("edits-not-composed"),
    }
}

fn edit(err: &EditError) -> Message {
    match err {
        EditError::OutOfBounds { start, end, .. } => {
            msg!("edits-outside", range = text(format!("{start}..{end}")))
        }
        EditError::NotCharBoundary { offset } => {
            msg!("edit-in-character", offset = same(id(offset)))
        }
        EditError::Parse(err) => parse(err),
    }
}

fn parse(err: &ParseError) -> Message {
    match err {
        ParseError::IncompatibleGrammar { language, message } => msg!(
            "parser-grammar",
            language = same(id(language)),
            why = text(message.clone())
        ),
        ParseError::NoTree { language } => msg!("parser-no-tree", language = same(id(language))),
    }
}

fn load(err: &LoadError) -> Message {
    match err {
        LoadError::UnknownFormat => msg!("load-unknown-format"),
        LoadError::Parse {
            format, message, ..
        } => msg!(
            "load-parse",
            format = same(id(format)),
            why = text(message.clone())
        ),
        LoadError::ParserPanic { format, message } => msg!(
            "load-panic",
            format = same(id(format)),
            why = text(message.clone())
        ),
    }
}

pub(crate) fn load_failure(err: &LoadFailure) -> Message {
    match err {
        LoadFailure::Unreadable(why) | LoadFailure::Task(why) => foreign(why.clone()),
        LoadFailure::Load(err) => load(err),
        LoadFailure::Parse(err) => parse(err),
    }
}

fn xml(problem: &XmlProblem) -> Message {
    match problem {
        XmlProblem::NoRoot => msg!("xml-no-root"),
        XmlProblem::BeforeRoot => msg!("xml-before-root"),
        XmlProblem::AfterRoot => msg!("xml-after-root"),
        XmlProblem::RootCut => msg!("xml-root-cut"),
        XmlProblem::RootNotClosed => msg!("xml-root-not-closed"),
        XmlProblem::NotClosed => msg!("xml-not-closed"),
        XmlProblem::EndTag => msg!("xml-end-tag"),
        XmlProblem::TextInRdf => msg!("xml-text-in-rdf"),
        XmlProblem::Declaration => msg!("xml-declaration"),
        XmlProblem::NoValue => msg!("xml-no-value"),
        XmlProblem::NoQuotes => msg!("xml-no-quotes"),
        XmlProblem::ValueNotClosed => msg!("xml-value-not-closed"),
        XmlProblem::LessThan => msg!("xml-less-than", sign = code("<")),
        XmlProblem::DuplicateAttribute => msg!("xml-duplicate-attribute"),
        XmlProblem::Language(tag) => msg!("xml-language", tag = code(tag.clone())),
        XmlProblem::UndeclaredPrefix(prefix) => {
            msg!("xml-undeclared-prefix", prefix = code(prefix.clone()))
        }
        XmlProblem::Character(character) => {
            msg!("xml-character", character = text(code_point(*character)))
        }
        XmlProblem::Ampersand => {
            msg!("xml-ampersand", start = code("&"), end = code(";"))
        }
        XmlProblem::CharacterReference(name) => {
            msg!(
                "xml-character-reference",
                reference = code(format!("&{name};"))
            )
        }
        XmlProblem::Entity(name) => msg!("xml-entity", reference = code(format!("&{name};"))),
        XmlProblem::Reader(said) => foreign(said.clone()),
    }
}

pub(crate) fn catalog(problem: &CatalogProblem) -> Message {
    match problem {
        CatalogProblem::Xml(problem) => xml(problem),
        CatalogProblem::Root { name, namespace } => msg!(
            "catalog-root",
            expected = code("catalog"),
            name = code(name.clone()),
            namespace = code(namespace.clone())
        ),
        CatalogProblem::NoAttribute { element, attribute } => msg!(
            "catalog-no-attribute",
            element = code(element.clone()),
            attribute = code(attribute.clone())
        ),
        CatalogProblem::Reference(reference) => {
            msg!("catalog-reference", reference = code(reference.clone()))
        }
        CatalogProblem::Stale => msg!("catalog-stale"),
    }
}

pub(crate) fn catalog_error(err: &CatalogError) -> Message {
    msg!(
        "in-line",
        line = same(id(err.line)),
        why = message(catalog(&err.problem))
    )
}

/// Why a text is no language target.
pub(crate) fn target(err: &TargetError) -> Message {
    let problem = match err.problem {
        NameProblem::Empty => msg!("name-empty"),
        NameProblem::Start => msg!("name-start"),
        NameProblem::Parentheses => msg!("name-parentheses"),
        NameProblem::Letter => msg!("name-letter"),
        NameProblem::Twice => msg!("name-twice"),
    };
    msg!("name-at", problem = message(problem), at = same(id(err.at)))
}

pub(crate) fn trash(problem: &TrashProblem) -> Message {
    match problem {
        TrashProblem::System(said) => foreign(said.clone()),
        TrashProblem::NotShown(why) => msg!("trash-not-shown", why = text(why.clone())),
        TrashProblem::NoPlace(path) => msg!("trash-no-place", path = text(path.clone())),
        TrashProblem::Several(path) => msg!("trash-several", path = text(path.clone())),
        TrashProblem::Missing(path) => msg!("trash-missing", path = text(path.clone())),
        TrashProblem::Changed => msg!("trash-changed"),
        TrashProblem::FromElsewhere(path) => {
            msg!("trash-from-elsewhere", path = text(path.clone()))
        }
    }
}

pub(crate) fn external(err: &commands::ExternalRejection) -> Message {
    match err {
        commands::ExternalRejection::Stale(doc) => {
            msg!("refused-stale", doc = same(id(doc)))
        }
    }
}

pub(crate) fn input(err: &InputError) -> Message {
    match err {
        InputError::Revisions { model, sources } => msg!(
            "input-revisions",
            sources = same(id(sources)),
            model = same(id(model))
        ),
        InputError::UnknownDocument(doc) => msg!("invalid-no-document", doc = same(id(doc))),
        InputError::NoSourceText(doc) => msg!("invalid-no-source", doc = same(id(doc))),
        InputError::InvalidTextEdits(why) => msg!("input-edits", why = message(edits(why))),
        InputError::Reparse(err) => match err {
            syntax::ReparseError::Edit(err) => edit(err),
            syntax::ReparseError::Unreadable(why) => {
                msg!("input-unreadable", why = text(why.clone()))
            }
            syntax::ReparseError::Unsupported(language) => {
                msg!("input-language", language = same(id(language)))
            }
        },
    }
}

pub(crate) fn entry(problem: &EntryProblem) -> Message {
    match problem {
        EntryProblem::NoForm => msg!("entry-no-form"),
        EntryProblem::Empty => msg!("entry-empty"),
        EntryProblem::Annotations => msg!("entry-annotations"),
        EntryProblem::OtherFrames => msg!("entry-other-frames"),
        EntryProblem::Nothing => msg!("entry-nothing"),
        EntryProblem::Several => msg!("entry-several"),
        EntryProblem::OtherGroup => msg!("entry-other-group"),
        EntryProblem::NoClassExpression => msg!("entry-no-class-expression"),
        EntryProblem::NoOperator => msg!("entry-no-operator"),
        EntryProblem::NotCompound => msg!("entry-not-compound"),
        EntryProblem::Token(token) => msg!("entry-syntax", token = code(token.clone())),
        EntryProblem::Incomplete => msg!("entry-incomplete"),
        EntryProblem::UndefinedPrefix(prefix) => {
            msg!(
                "entry-undefined-prefix",
                prefix = code(format!("{prefix}:"))
            )
        }
        EntryProblem::Reader(said) => foreign(said.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Language;

    /// The German words of `message`; not the English ones, none is missing.
    fn german(message: &Message) -> String {
        let german = message.plain(Language::German, |path| path.to_string());
        assert_ne!(german, message.english(), "{message:?}");
        german
    }

    #[test]
    fn a_change_a_text_does_not_take_is_refused_in_one_language() {
        let refused = |err: NotWritable| german(&not_writable(&err));
        for (err, words) in [
            (
                NotWritable::NoForm(NoForm::NTriplesPrefix),
                "N-Triples kennt keine Präfixe",
            ),
            (
                NotWritable::Partial(OnlyPart::OtherGroup),
                "die beiden Einträge gehören zu verschiedenen Gruppen",
            ),
            (
                NotWritable::NotLocated(NoPlace::Block(3)),
                "der Block in Zeile 3",
            ),
            (
                NotWritable::Check(EditsError::OutOfOrder(1..4).into()),
                "die Änderung 1..4 überlappt die vorige",
            ),
            (
                NotWritable::Check(XmlProblem::Entity("x".to_owned()).into()),
                "nicht definierte Entität `&x;`",
            ),
        ] {
            let shown = refused(err);
            assert!(shown.contains(words), "{shown}");
        }
    }

    #[test]
    fn a_project_that_is_gone_says_so_in_the_language_of_the_app() {
        let open = |source: io::Error| {
            super::open(&OpenError::Io {
                path: "/p/gone".into(),
                source,
            })
        };
        // As the system reports it, with words of its own.
        let gone = open(io::Error::from_raw_os_error(2));
        assert_eq!(gone.english(), "Cannot open /p/gone: it does not exist");
        assert_eq!(
            german(&gone),
            "/p/gone lässt sich nicht öffnen: das gibt es nicht"
        );
        #[cfg(windows)]
        for (code, why) in [
            (3, "it does not exist"),
            (15, "the drive or network folder cannot be reached"),
            (32, "another program is using it"),
            (53, "the drive or network folder cannot be reached"),
            (67, "the drive or network folder cannot be reached"),
        ] {
            assert_eq!(
                open(io::Error::from_raw_os_error(code)).english(),
                format!("Cannot open /p/gone: {why}")
            );
        }
        // What has no words here keeps those of the system.
        let other = open(io::Error::other("the drive hums"));
        assert_eq!(other.english(), "Cannot open /p/gone: the drive hums");
    }

    #[test]
    fn a_catalog_that_does_not_read_says_why_in_the_language() {
        let shown = german(&catalog_error(&CatalogError {
            line: 7,
            problem: CatalogProblem::NoAttribute {
                element: "uri".to_owned(),
                attribute: "name".to_owned(),
            },
        }));
        assert_eq!(shown, "Zeile 7: `uri` ohne das Attribut `name`");
    }

    #[test]
    fn a_bad_language_target_says_why_in_the_language() {
        let shown = german(&target(&TargetError {
            at: 0,
            problem: NameProblem::Start,
        }));
        assert_eq!(shown, "ein Name beginnt mit AL oder S (Stelle 0)");
    }

    #[test]
    fn a_reader_keeps_its_own_words_within_the_message() {
        let shown = german(&load(&LoadError::ParserPanic {
            format: model::Format::Turtle,
            message: "index out of bounds".to_owned(),
        }));
        assert!(
            shown.ends_with("unerwartet ab: index out of bounds"),
            "{shown}"
        );
    }
}
