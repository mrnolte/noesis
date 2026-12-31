//! What the core says to the user: messages with an id and arguments instead of sentences. The windows word them when
//! they show them, so a change of the language needs no new answer of the core; the CLI words them in English, and so
//! does the log, without what may be content. The words are in `locales/<language>/core.ftl`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use camino::{Utf8Path, Utf8PathBuf};
use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use logging::{HIDDEN, LogValue};
use model::tokens::Token;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use specta::Type;

use crate::diagnostic::telling::beginning;
use crate::dto::SharedStr;

/// A language the app speaks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub enum Language {
    /// English, also where a text of another language is missing.
    #[default]
    English,
    /// German.
    German,
}

impl Language {
    /// Every language.
    pub const ALL: [Language; 2] = [Language::English, Language::German];

    /// Its language tag, the name of its folder in `locales/`.
    pub fn tag(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::German => "de",
        }
    }

    /// The messages of the core in this language.
    fn source(self) -> &'static str {
        match self {
            Language::English => include_str!("../../../locales/en/core.ftl"),
            Language::German => include_str!("../../../locales/de/core.ftl"),
        }
    }

    fn bundle(self) -> &'static FluentBundle<FluentResource> {
        // Each on its first use: most of the time only one of them words anything here.
        static ENGLISH: LazyLock<FluentBundle<FluentResource>> =
            LazyLock::new(|| bundle(Language::English));
        static GERMAN: LazyLock<FluentBundle<FluentResource>> =
            LazyLock::new(|| bundle(Language::German));
        match self {
            Language::English => &ENGLISH,
            Language::German => &GERMAN,
        }
    }
}

fn bundle(language: Language) -> FluentBundle<FluentResource> {
    let id = language.tag().parse().unwrap_or_default();
    let mut bundle = FluentBundle::new_concurrent(vec![id]);
    bundle.set_formatter(Some(place_number));
    // The marks around arguments of another direction would end up in logs and in what is copied.
    bundle.set_use_isolating(false);
    let resource =
        FluentResource::try_new(language.source().to_owned()).unwrap_or_else(|(rest, errors)| {
            logging::error!(
                "a message resource does not parse",
                language = language.tag(),
                errors = errors.len()
            );
            rest
        });
    if let Err(errors) = bundle.add_resource(resource) {
        logging::error!(
            "a message resource names a message twice",
            language = language.tag(),
            errors = errors.len()
        );
    }
    bundle
}

/// A message to the user.
///
/// Compared, sorted and hashed by id and arguments, never by words: what depends on a message does not depend on the
/// language.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type)]
pub struct Message {
    /// The id of its words.
    pub id: SharedStr,
    /// What the words name, by the name the words use.
    #[specta(type = std::collections::HashMap<String, Arg>)]
    pub args: Args,
}

/// The arguments of a message, ordered by name; an object in JSON. A list of its exact length, as problems hold many
/// messages.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Args(Box<[(SharedStr, Arg)]>);

impl Args {
    fn of(args: impl IntoIterator<Item = (SharedStr, Arg)>) -> Args {
        let mut args: Vec<_> = args.into_iter().collect();
        args.sort_by(|a, b| a.0.cmp(&b.0));
        Args(args.into())
    }

    /// The argument `name`.
    pub fn get(&self, name: &str) -> Option<&Arg> {
        self.0
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, arg)| arg)
    }
}

impl Serialize for Args {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(name, arg)| (name, arg)))
    }
}

impl<'de> Deserialize<'de> for Args {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Args, D::Error> {
        BTreeMap::<SharedStr, Arg>::deserialize(deserializer).map(Args::of)
    }
}

/// What a message names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "value")]
pub enum Arg {
    /// A name, a value or the words of someone else (the system, a parser), shown as they are.
    Text(SharedStr),
    /// A count: chooses between singular and plural.
    Number(u64),
    /// One of the cases the words tell apart, e.g. the kind of an entity.
    Case(SharedStr),
    /// An entity, by IRI.
    Entity(SharedStr),
    /// An ontology, by IRI.
    Ontology(SharedStr),
    /// A file.
    File(Utf8PathBuf),
    /// Code: a keyword, a prefix, an IRI start.
    Code(SharedStr),
    /// Several, worded as an enumeration.
    List(Vec<Arg>),
    /// Pieces that read as one, with nothing between them: an axiom with its entities.
    Line(Vec<Arg>),
    /// A message within the message.
    Message(Box<Message>),
}

#[allow(missing_docs)]
impl Arg {
    pub fn text(text: impl Into<SharedStr>) -> Arg {
        Arg::Text(text.into())
    }

    pub fn number(number: impl TryInto<u64>) -> Arg {
        Arg::Number(number.try_into().unwrap_or(u64::MAX))
    }

    pub fn case(case: impl Into<SharedStr>) -> Arg {
        Arg::Case(case.into())
    }

    pub fn entity(iri: impl Into<SharedStr>) -> Arg {
        Arg::Entity(iri.into())
    }

    pub fn ontology(iri: impl Into<SharedStr>) -> Arg {
        Arg::Ontology(iri.into())
    }

    pub fn file(path: impl Into<Utf8PathBuf>) -> Arg {
        Arg::File(path.into())
    }

    pub fn code(code: impl Into<SharedStr>) -> Arg {
        Arg::Code(code.into())
    }

    /// An argument made before.
    pub fn same(arg: Arg) -> Arg {
        arg
    }

    pub fn list(items: impl IntoIterator<Item = Arg>) -> Arg {
        Arg::List(items.into_iter().collect())
    }

    /// The first of several and how many `more` there are: „a, b and 3 more“.
    pub(crate) fn list_and_more(items: impl IntoIterator<Item = Arg>, more: usize) -> Arg {
        let more = (more > 0).then(|| Arg::message(msg!("names-more", count = number(more))));
        Arg::list(items.into_iter().chain(more))
    }

    pub fn message(message: Message) -> Arg {
        Arg::Message(Box::new(message))
    }

    /// The axiom or annotation of `tokens`, its entities by IRI.
    pub(crate) fn line(tokens: &[Token]) -> Arg {
        let mut out: Vec<Arg> = Vec::new();
        for token in tokens {
            match token {
                Token::Entity { iri, .. } | Token::Iri { iri, .. } => {
                    out.push(Arg::entity(iri.clone()));
                }
                token => push_words(&mut out, &token.text()),
            }
        }
        Arg::Line(out)
    }

    /// The beginning of the axiom or annotation of `tokens` on one line, as a title has room for it: up to `most`
    /// characters as it is written, entities whole.
    pub(crate) fn beginning(tokens: &[Token], most: usize) -> Arg {
        let one_line = |text: String| text.split(['\n', '\r', '\t']).collect::<Vec<_>>().join(" ");
        let mut out: Vec<Arg> = Vec::new();
        let mut room = most;
        for token in tokens {
            let text = one_line(token.text());
            let length = text.chars().count();
            let entity = match token {
                Token::Entity { iri, .. } | Token::Iri { iri, .. } => Some(iri),
                _ => None,
            };
            match entity {
                Some(iri) if length <= room => out.push(Arg::entity(iri.clone())),
                None if length <= room => push_words(&mut out, &text),
                Some(_) => {
                    push_words(&mut out, "…");
                    break;
                }
                None => {
                    push_words(&mut out, &beginning(&text, room));
                    break;
                }
            }
            room -= length;
        }
        Arg::Line(out)
    }
}

/// Appends `text` to `pieces`, to the text before it if there is one.
fn push_words(pieces: &mut Vec<Arg>, text: &str) {
    match pieces.last_mut() {
        Some(Arg::Text(last)) => *last = format!("{last}{text}").into(),
        _ => pieces.push(Arg::text(text.to_owned())),
    }
}

/// Makes a [`Message`]: its id, then its arguments as `name = kind(value)` with the kinds of [`Arg`]. Every id and its
/// arguments stand literally in the code, so that a test can compare them with the words.
#[macro_export]
macro_rules! msg {
    ($id:literal $(, $name:ident = $kind:ident($value:expr))* $(,)?) => {
        $crate::message::Message::new($id, [$((stringify!($name), $crate::message::Arg::$kind($value))),*])
    };
}
pub(crate) use msg;

/// The words of someone else (the system, a parser, a test) as a message: the same in every language.
pub fn foreign(text: impl Into<SharedStr>) -> Message {
    msg!("foreign", text = text(text))
}

/// The case by which words tell the kinds of entities apart.
pub(crate) fn kind_case(kind: model::EntityKind) -> &'static str {
    use model::EntityKind;
    match kind {
        EntityKind::Class => "Class",
        EntityKind::ObjectProperty => "ObjectProperty",
        EntityKind::DataProperty => "DataProperty",
        EntityKind::AnnotationProperty => "AnnotationProperty",
        EntityKind::NamedIndividual => "NamedIndividual",
        EntityKind::Datatype => "Datatype",
    }
}

impl From<Message> for tasks::Words {
    fn from(message: Message) -> tasks::Words {
        tasks::Words::with_origin(message.english(), message)
    }
}

impl From<Message> for commands::Label {
    fn from(message: Message) -> commands::Label {
        commands::Label::with_origin(message.english(), message)
    }
}

impl From<&tasks::Words> for Message {
    fn from(words: &tasks::Words) -> Message {
        if let Some(message) = words.origin::<Message>() {
            return message.clone();
        }
        match words.origin::<resolver::Doing>() {
            Some(resolver::Doing::Load(name)) => msg!("task-load", file = text(name.clone())),
            Some(resolver::Doing::Fetch(iri)) => msg!("task-fetch", iri = text(iri.clone())),
            None => foreign(words.to_string()),
        }
    }
}

impl From<&commands::Label> for Message {
    fn from(label: &commands::Label) -> Message {
        match label.origin::<Message>() {
            Some(message) => message.clone(),
            None if *label == commands::merge::LABEL => msg!("undo-merge"),
            None => foreign(label.to_string()),
        }
    }
}

/// A piece of a worded message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    /// Plain text.
    Text(String),
    /// An entity, by IRI.
    Entity(SharedStr),
    /// An ontology, by IRI.
    Ontology(SharedStr),
    /// A file.
    File(Utf8PathBuf),
    /// Code.
    Code(SharedStr),
}

/// Around the number of an argument in what Fluent formats: arguments are put in afterwards, so that nothing in them is
/// taken for a part of the message, and references stay references. No text of the resources has these characters.
const OPEN: char = '\u{E000}';
const CLOSE: char = '\u{E001}';
/// Before the digits of a number between those marks, which Fluent formats itself to choose its plural.
const NUMBER: char = '#';

fn place_number<M>(value: &FluentValue<'_>, _: &M) -> Option<String> {
    match value {
        FluentValue::Number(number) => Some(format!("{OPEN}{NUMBER}{}{CLOSE}", number.as_string())),
        _ => None,
    }
}

/// How the digits of numbers are written.
#[derive(Clone, Copy)]
enum Digits {
    /// In groups of three, as the language separates them: what the windows show.
    Grouped,
    /// As they are, for the CLI and the log.
    Plain,
}

impl Digits {
    fn write(self, digits: &str, language: Language, out: &mut Vec<Segment>) {
        let separator = match (self, language) {
            (Digits::Plain, _) => return push_text(out, digits),
            (Digits::Grouped, Language::English) => ',',
            (Digits::Grouped, Language::German) => '.',
        };
        let mut grouped = String::new();
        for (at, digit) in digits.chars().enumerate() {
            if at > 0 && (digits.len() - at).is_multiple_of(3) {
                grouped.push(separator);
            }
            grouped.push(digit);
        }
        push_text(out, &grouped);
    }
}

impl Message {
    /// The message `id` with `args`; made with [`msg!`].
    pub fn new<const N: usize>(
        id: impl Into<SharedStr>,
        args: [(&'static str, Arg); N],
    ) -> Message {
        Message {
            id: id.into(),
            args: Args::of(args.into_iter().map(|(name, arg)| (name.into(), arg))),
        }
    }

    /// Id and arguments as text: equal for equal messages only, whatever the language.
    pub fn key(&self) -> String {
        format!("{self:?}")
    }

    /// The words in `language`; where it has none, in English; for an id without words, the id.
    pub fn segments(&self, language: Language) -> Vec<Segment> {
        let mut out = Vec::new();
        self.write(language, Digits::Grouped, &mut out);
        out
    }

    /// The English words for the CLI, where numbers stay as they are.
    pub fn english_segments(&self) -> Vec<Segment> {
        let mut out = Vec::new();
        self.write(Language::English, Digits::Plain, &mut out);
        out
    }

    fn write(&self, language: Language, digits: Digits, out: &mut Vec<Segment>) {
        let bundle = [language, Language::English]
            .into_iter()
            .map(Language::bundle)
            .find(|bundle| bundle.has_message(&self.id));
        let Some((bundle, pattern)) = bundle.and_then(|bundle| {
            Some((
                bundle,
                bundle.get_message(&self.id).and_then(|m| m.value())?,
            ))
        }) else {
            logging::warn!("a message has no words", id = MessageId(&self.id));
            push_text(out, &self.id);
            return;
        };
        let named = &self.args.0;
        let mut args = FluentArgs::with_capacity(named.len());
        for (at, (name, arg)) in named.iter().enumerate() {
            let value = match arg {
                Arg::Number(number) => FluentValue::from(*number),
                Arg::Case(case) => FluentValue::from(case.as_str()),
                _ => FluentValue::from(format!("{OPEN}{at}{CLOSE}")),
            };
            args.set(name.as_str(), value);
        }
        let mut errors = Vec::new();
        let words = bundle.format_pattern(pattern, Some(&args), &mut errors);
        if !errors.is_empty() {
            logging::warn!(
                "a message lacks an argument",
                id = MessageId(&self.id),
                errors = errors.len()
            );
        }
        let mut rest = &*words;
        while let Some((before, after)) = rest.split_once(OPEN) {
            push_text(out, before);
            let Some((at, after)) = after.split_once(CLOSE) else {
                break;
            };
            if let Some(number) = at.strip_prefix(NUMBER) {
                digits.write(number, language, out);
            } else if let Some((_, arg)) = at.parse::<usize>().ok().and_then(|at| named.get(at)) {
                arg.write(language, digits, out);
            }
            rest = after;
        }
        push_text(out, rest);
    }

    /// The words in `language` as plain text: IRIs in angle brackets, code in backticks, files as `file` writes them.
    pub fn plain(&self, language: Language, file: impl Fn(&Utf8Path) -> String) -> String {
        plain(&self.segments(language), file)
    }

    /// The English words as plain text, with whole paths. They may quote content: the log takes the message itself.
    pub fn english(&self) -> String {
        plain(&self.english_segments(), |path| path.to_string())
    }
}

impl std::fmt::Display for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.english())
    }
}

/// `segments` as plain text: IRIs in angle brackets, code in backticks, files as `file` writes them.
pub fn plain(segments: &[Segment], file: impl Fn(&Utf8Path) -> String) -> String {
    let mut out = String::new();
    for segment in segments {
        match segment {
            Segment::Text(text) => out.push_str(text),
            Segment::Entity(iri) | Segment::Ontology(iri) => {
                out.push('<');
                out.push_str(iri);
                out.push('>');
            }
            Segment::File(path) => out.push_str(&file(path)),
            Segment::Code(code) => {
                out.push('`');
                out.push_str(code);
                out.push('`');
            }
        }
    }
    out
}

/// `segments` as the window shows them: files as `file` writes them, entities as `entity` names them.
pub(crate) fn shown(
    segments: &[Segment],
    file: impl Fn(&Utf8Path) -> String,
    mut entity: impl FnMut(&str) -> String,
) -> String {
    let mut out = String::new();
    for segment in segments {
        match segment {
            Segment::Text(text) => out.push_str(text),
            Segment::Code(text) | Segment::Ontology(text) => out.push_str(text),
            Segment::Entity(iri) => out.push_str(&entity(iri)),
            Segment::File(path) => out.push_str(&file(path)),
        }
    }
    out
}

/// Appends `text`, to the text before it if there is one.
fn push_text(out: &mut Vec<Segment>, text: &str) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(Segment::Text(last)) => last.push_str(text),
        _ => out.push(Segment::Text(text.to_owned())),
    }
}

impl Arg {
    fn write(&self, language: Language, digits: Digits, out: &mut Vec<Segment>) {
        match self {
            Arg::Text(text) | Arg::Case(text) => push_text(out, text),
            Arg::Number(number) => digits.write(&number.to_string(), language, out),
            Arg::Entity(iri) => out.push(Segment::Entity(iri.clone())),
            Arg::Ontology(iri) => out.push(Segment::Ontology(iri.clone())),
            Arg::File(path) => out.push(Segment::File(path.clone())),
            Arg::Code(code) => out.push(Segment::Code(code.clone())),
            Arg::Message(message) => message.write(language, digits, out),
            Arg::Line(pieces) => {
                for piece in pieces {
                    piece.write(language, digits, out);
                }
            }
            Arg::List(items) => {
                // `a, b and c`: the last two are joined by the word, those before by the comma.
                for (at, item) in items.iter().enumerate() {
                    if at > 0 {
                        let last = at + 1 == items.len();
                        let joint = if last {
                            msg!("list-and")
                        } else {
                            msg!("list-comma")
                        };
                        joint.write(language, digits, out);
                    }
                    item.write(language, digits, out);
                }
            }
        }
    }
}

/// The id of a message for the log: words of the code, joined by `-`; anything else is no id.
struct MessageId<'a>(&'a str);

impl LogValue for MessageId<'_> {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let id = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        f.write_str(if self.0.chars().all(id) {
            self.0
        } else {
            HIDDEN
        })
    }
}

impl Arg {
    /// This argument as the log may name it: files, entities and counts; what may be content is [`HIDDEN`].
    fn for_the_log(&self) -> Arg {
        let iri = |iri: &str| SharedStr::from(logging::Shown(&logging::iri(iri)).to_string());
        match self {
            Arg::Text(_) | Arg::Code(_) => Arg::text(HIDDEN),
            Arg::Number(number) => Arg::Number(*number),
            // A word of the code; a language tag comes as a case too, and may be any text with a `-`.
            Arg::Case(case) if case.chars().all(|c| c.is_ascii_alphanumeric()) => self.clone(),
            Arg::Case(_) => Arg::case(HIDDEN),
            Arg::Entity(entity) => Arg::Entity(iri(entity)),
            Arg::Ontology(ontology) => Arg::Ontology(iri(ontology)),
            Arg::File(path) => Arg::file(logging::Shown(path).to_string()),
            Arg::List(items) => Arg::List(items.iter().map(Arg::for_the_log).collect()),
            Arg::Line(pieces) => Arg::Line(pieces.iter().map(Arg::for_the_log).collect()),
            Arg::Message(message) => Arg::message(message.for_the_log()),
        }
    }
}

impl Message {
    fn for_the_log(&self) -> Message {
        Message {
            id: self.id.clone(),
            args: Args(
                self.args
                    .0
                    .iter()
                    .map(|(name, arg)| (name.clone(), arg.for_the_log()))
                    .collect(),
            ),
        }
    }
}

/// The English words, with [`HIDDEN`] for each argument that may be content.
impl LogValue for Message {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "\"{}\"", self.for_the_log().english())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn both(message: &Message) -> [String; 2] {
        Language::ALL.map(|language| message.plain(language, |p| p.to_string()))
    }

    #[test]
    fn enumeration_joins_its_last_two_with_a_word() {
        let of = |names: &[&'static str]| {
            let mut out = Vec::new();
            Arg::list(names.iter().map(|name| Arg::entity(*name))).write(
                Language::German,
                Digits::Grouped,
                &mut out,
            );
            plain(&out, |p| p.to_string())
        };
        assert_eq!(of(&[]), "");
        assert_eq!(of(&["a"]), "<a>");
        assert_eq!(of(&["a", "b"]), "<a> und <b>");
        assert_eq!(of(&["a", "b", "c"]), "<a>, <b> und <c>");
    }

    #[test]
    fn an_enumeration_with_more_has_one_and() {
        let of = |more| {
            let named = ["a", "b"].map(Arg::entity);
            both(&msg!(
                "foreign",
                text = same(Arg::list_and_more(named, more))
            ))
        };
        assert_eq!(of(0), ["<a> and <b>", "<a> und <b>"]);
        assert_eq!(of(3), ["<a>, <b> and 3 more", "<a>, <b> und 3 weitere"]);
    }

    #[test]
    fn a_line_keeps_its_entities_whole_and_ends_where_the_room_does() {
        let entity = |text: &str| Token::Entity {
            kind: model::EntityKind::Class,
            iri: format!("http://e/o#{text}"),
            text: text.to_owned(),
        };
        let tokens = [
            entity("A"),
            Token::Space,
            Token::Keyword("SubClassOf"),
            Token::Space,
            entity("Longer"),
        ];
        let words = |arg: Arg| {
            let mut out = Vec::new();
            arg.write(Language::English, Digits::Grouped, &mut out);
            plain(&out, |p| p.to_string())
        };
        let whole = "<http://e/o#A> SubClassOf <http://e/o#Longer>";
        assert_eq!(words(Arg::line(&tokens)), whole);
        assert_eq!(words(Arg::beginning(&tokens, 19)), whole);
        // An entity without room is left out, never cut; other words are cut.
        assert_eq!(
            words(Arg::beginning(&tokens, 18)),
            "<http://e/o#A> SubClassOf …"
        );
        assert_eq!(words(Arg::beginning(&tokens, 5)), "<http://e/o#A> Sub…");
        // The log takes the entities and hides the words around them, which may be content.
        let logged = words(Arg::line(&tokens).for_the_log());
        assert!(logged.contains("http://e/o#Longer"), "{logged}");
        assert!(!logged.contains("SubClassOf"), "{logged}");
    }

    #[test]
    fn arguments_are_never_read_as_parts_of_the_message() {
        let odd = "{ $x } \u{E000}0\u{E001} -term";
        let mut out = Vec::new();
        Arg::list([Arg::text(odd), Arg::code(odd)]).write(
            Language::English,
            Digits::Grouped,
            &mut out,
        );
        assert_eq!(
            out,
            [
                Segment::Text(format!("{odd} and ")),
                Segment::Code(odd.into())
            ]
        );
    }

    #[test]
    fn words_are_those_the_windows_show() {
        #[derive(Deserialize)]
        struct Case {
            message: Message,
            en: String,
            de: String,
        }
        let cases: Vec<Case> = serde_json::from_str(include_str!("../../../locales/cases.json"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!cases.is_empty());
        for Case { message, en, de } in cases {
            assert_eq!(both(&message), [en, de], "{message:?}");
        }
    }

    #[test]
    fn logs_and_the_cli_leave_numbers_as_they_are() {
        let message = msg!("age-days", count = number(1234_u32));
        assert_eq!(message.english(), "1234 days ago");
    }

    #[test]
    fn plain_text_marks_references() {
        let segments = [
            Segment::Text("The import ".to_owned()),
            Segment::Ontology("http://e/o".into()),
            Segment::Text(" of ".to_owned()),
            Segment::File("/p/a.ttl".into()),
            Segment::Text(" uses ".to_owned()),
            Segment::Code("qa:".into()),
        ];
        assert_eq!(
            plain(&segments, |p| p.file_name().unwrap_or_default().to_owned()),
            "The import <http://e/o> of a.ttl uses `qa:`"
        );
    }

    #[test]
    fn a_message_without_words_shows_its_id() {
        let message = Message::new("no-such-message", []);
        assert_eq!(both(&message), ["no-such-message", "no-such-message"]);
    }

    #[test]
    fn message_round_trips_through_json_with_its_arguments_as_an_object() {
        let message = Message::new(
            "m",
            [
                (
                    "names",
                    Arg::list([Arg::entity("http://e/a"), Arg::file("a/b.ttl")]),
                ),
                ("count", Arg::number(2_u32)),
                ("inner", Arg::message(Message::new("n", []))),
            ],
        );
        let json = serde_json::to_value(&message).unwrap_or_default();
        assert_eq!(
            json["args"]["count"],
            serde_json::json!({"type": "Number", "value": 2})
        );
        assert_eq!(json["args"]["inner"]["value"]["id"], "n");
        let back: Message = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(back, message);
    }
}
