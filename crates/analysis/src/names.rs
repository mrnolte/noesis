//! Vocabulary and small text functions the rules share: built-in namespaces, well-known properties, local names,
//! naming conventions, label normalization, edit distance.

use model::names::words;

const SKOS: &str = "http://www.w3.org/2004/02/skos/core#";
const DCTERMS: &str = "http://purl.org/dc/terms/";
const DC: &str = "http://purl.org/dc/elements/1.1/";

/// Whether `iri` is in a namespace the OWL 2 specification reserves (no declaration needed).
pub fn is_built_in(iri: &str) -> bool {
    [
        model::vocab::OWL,
        model::vocab::RDF,
        model::vocab::RDFS,
        model::vocab::XSD,
        model::vocab::XML,
    ]
    .iter()
    .any(|ns| iri.starts_with(ns))
}

/// Properties for labels (P08, P32, `label.missing-language`).
pub const LABEL_PROPERTIES: &[&str] = &[
    model::rdfs!("label"),
    "http://www.w3.org/2004/02/skos/core#prefLabel",
];

/// The annotation properties whose values count as labels: the names an entity shows. Without a list of their own,
/// [`LABEL_PROPERTIES`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LabelProperties(Option<Vec<String>>);

impl LabelProperties {
    /// The properties `iris`, in their order.
    pub fn new(iris: Vec<String>) -> LabelProperties {
        LabelProperties(Some(iris))
    }

    /// Whether the values of `property` count as labels.
    pub fn contains(&self, property: &str) -> bool {
        match &self.0 {
            Some(iris) => iris.iter().any(|iri| iri == property),
            None => LABEL_PROPERTIES.contains(&property),
        }
    }
}

/// Properties for comments and definitions (P08, P20).
pub const COMMENT_PROPERTIES: &[&str] = &[
    model::rdfs!("comment"),
    "http://www.w3.org/2004/02/skos/core#definition",
    "http://purl.obolibrary.org/obo/IAO_0000115",
    "http://purl.org/dc/terms/description",
    "http://purl.org/dc/elements/1.1/description",
];

/// Properties whose literals are text in a language (`literal.no-language`); their sub-properties count too.
pub fn is_text_property(iri: &str) -> bool {
    const TEXT: &[&str] = &["label", "comment"];
    const SKOS_TEXT: &[&str] = &[
        "prefLabel",
        "altLabel",
        "hiddenLabel",
        "definition",
        "note",
        "scopeNote",
        "example",
        "editorialNote",
        "historyNote",
        "changeNote",
    ];
    const DC_TEXT: &[&str] = &["title", "description", "abstract"];
    if let Some(local) = iri.strip_prefix(model::vocab::RDFS) {
        return TEXT.contains(&local);
    }
    if let Some(local) = iri.strip_prefix(SKOS) {
        return SKOS_TEXT.contains(&local);
    }
    if let Some(local) = iri.strip_prefix(DCTERMS).or_else(|| iri.strip_prefix(DC)) {
        return DC_TEXT.contains(&local);
    }
    iri == "http://purl.obolibrary.org/obo/IAO_0000115"
}

/// Properties that name the replacement of a deprecated entity.
pub const REPLACEMENT_PROPERTIES: &[&str] = &[
    "http://purl.org/dc/terms/isReplacedBy",
    "http://purl.obolibrary.org/obo/IAO_0100001",
];

/// Properties that give a license (P41).
pub const LICENSE_PROPERTIES: &[&str] = &[
    "http://purl.org/dc/terms/license",
    "http://purl.org/dc/terms/rights",
    "http://purl.org/dc/elements/1.1/rights",
    "http://creativecommons.org/ns#license",
    "http://www.w3.org/1999/xhtml/vocab#license",
    "https://schema.org/license",
    "http://schema.org/license",
];

/// The namespace of `iri`: up to and including the last `#`, else the last `/`.
pub fn namespace(iri: &str) -> &str {
    match iri.rfind('#').or_else(|| iri.rfind('/')) {
        Some(at) => &iri[..=at],
        None => "",
    }
}

/// The local name of `iri`: after the last `#`, else the last `/`.
pub fn local_name(iri: &str) -> &str {
    &iri[namespace(iri).len()..]
}

/// A naming convention (P22).
pub fn convention(name: &str) -> Option<&'static str> {
    if name.is_empty() || is_identifier(name) {
        return None;
    }
    if name.contains('_') {
        Some("snake_case")
    } else if name.contains('-') {
        Some("kebab-case")
    } else if name.contains("%20") {
        Some("spaces")
    } else if name.chars().any(char::is_alphabetic) {
        Some("CamelCase")
    } else {
        None
    }
}

/// Whether `name` looks like an opaque identifier (`GO_0008150`, `BFO_0000015`, `C12345`): no convention.
pub fn is_identifier(name: &str) -> bool {
    let digits = name.chars().filter(char::is_ascii_digit).count();
    digits >= 4 && digits * 2 >= name.len()
}

/// A label made comparable: lowercase, words joined by single spaces; punctuation separates words (`1.2` → `1 2`).
pub fn normalize_label(label: &str) -> String {
    words(label)
        .iter()
        .flat_map(|w| w.split(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Labels up to this many characters are names. In a large ontology with many descriptions among its labels, the longest
/// name has 39 characters and the shortest description 43.
const LONGEST_NAME: usize = 40;

/// `value` on one line.
pub fn one_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Abbreviations at the end of names, of legal forms, titles and parts of an organization.
const ABBREVIATIONS: &[&str] = &[
    "abt", "assoc", "bhd", "bros", "co", "comm", "corp", "dept", "dr", "esq", "gen", "hr", "inc",
    "inst", "intl", "jr", "ltd", "pty", "prof", "sr", "st", "univ",
];

/// Whether the period at the end of `line` belongs to an abbreviation (`Inc.`, `e.V.`, `e. V.`, `Ph.D.`), so that it
/// need not end a sentence.
fn ends_with_abbreviation(line: &str) -> bool {
    let word = line.rsplit(char::is_whitespace).next().unwrap_or_default();
    let word = word
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .trim_end_matches('.');
    let short = |part: &str| {
        (1..=3).contains(&part.chars().count()) && part.chars().all(char::is_alphabetic)
    };
    ABBREVIATIONS.contains(&word.to_lowercase().as_str())
        || word.chars().count() == 1 && short(word)
        || word.contains('.') && word.split('.').all(short)
}

/// How a label that may be a description reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    /// Long, but it may be a long name.
    Long,
    /// It ends as a sentence or has paragraphs.
    Described,
}

/// How the label `text` reads if it may be a description, beside other labels of which the shortest name has
/// `shortest` characters; without that, only what reads as a description may be one.
pub fn describes(text: &str, shortest: Option<usize>) -> Option<Reads> {
    let paragraphs = text
        .lines()
        .skip_while(|line| line.trim().is_empty())
        .any(|line| line.trim().is_empty());
    let length = one_line(text).chars().count();
    if !paragraphs && length <= LONGEST_NAME || shortest.is_some_and(|name| length < 2 * name) {
        return None;
    }
    let end = text.trim_end_matches(|c: char| c.is_whitespace() || "\"'”’“»«)]".contains(c));
    let sentence =
        end.ends_with(['!', '?', '…', '。']) || end.ends_with('.') && !ends_with_abbreviation(end);
    match shortest {
        _ if paragraphs || sentence => Some(Reads::Described),
        Some(_) => Some(Reads::Long),
        None => None,
    }
}

/// The Levenshtein distance of `a` and `b`, in characters, case-insensitive.
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().flat_map(char::to_lowercase).collect();
    let b: Vec<char> = b.chars().flat_map(char::to_lowercase).collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1)
                .min(row[j] + 1)
                .min(diagonal + usize::from(ca != cb));
            diagonal = above;
        }
    }
    row[b.len()]
}

/// How similar `candidate` is to `name`, lower is closer: the edit distance if it is at most a third of the longer
/// name; else, with a word of more than two letters in common, the distance plus 100; else `None`.
pub fn similar(name: &str, candidate: &str) -> Option<usize> {
    let longest = name.chars().count().max(candidate.chars().count());
    let d = distance(name, candidate);
    if d * 3 <= longest {
        return Some(d);
    }
    let candidate_words = words(candidate);
    let common = words(name).iter().any(|w| {
        w.chars().count() > 2 && candidate_words.iter().any(|c| c.eq_ignore_ascii_case(w))
    });
    common.then_some(d + 100)
}

/// The version in a version IRI: see [`version_span`].
pub fn version_of(iri: &str) -> Option<&str> {
    version_span(iri).map(|span| &iri[span])
}

/// Where the version of a version IRI is: the last segment of its path or fragment, between `/` or `#`, of digits and
/// dots with at least one dot (`2.3.0`), without a leading `v`. The host is no segment, even if it is a number. A fix
/// that changes the version replaces exactly these bytes.
pub fn version_span(iri: &str) -> Option<std::ops::Range<usize>> {
    let mut start = match iri.find("://") {
        Some(at) => {
            let host = at + "://".len();
            host + iri[host..].find(['/', '#'])? + 1
        }
        None => 0,
    };
    let mut segments = Vec::new();
    let path = start;
    for (at, c) in iri[path..].char_indices() {
        let at = path + at;
        if c == '/' || c == '#' {
            segments.push(start..at);
            start = at + 1;
        }
    }
    segments.push(start..iri.len());
    segments
        .into_iter()
        .rev()
        .map(|span| {
            if iri[span.clone()].starts_with('v') {
                span.start + 1..span.end
            } else {
                span
            }
        })
        .find(|span| {
            let s = &iri[span.clone()];
            s.contains('.')
                && s.split('.')
                    .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
        })
}

/// Whether two versions are the same up to trailing zero parts (`2.0` and `2.0.0`) and a leading `v`.
pub fn same_version(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<String> {
        let mut parts: Vec<String> = v
            .trim()
            .trim_start_matches(['v', 'V'])
            .split('.')
            .map(|p| p.trim_start_matches('0').to_owned())
            .collect();
        while parts.last().is_some_and(String::is_empty) && parts.len() > 1 {
            parts.pop();
        }
        parts
    };
    parts(a) == parts(b)
}

/// Names of object properties that stand for „is“ (P03).
pub fn is_is_relationship(local: &str) -> bool {
    matches!(
        local.to_lowercase().as_str(),
        "is" | "isa"
            | "is_a"
            | "is-a"
            | "isan"
            | "is_an"
            | "is-an"
            | "subclassof"
            | "instanceof"
            | "typeof"
    )
}

/// Whether a class name joins concepts with „And“ or „Or“ (P07).
pub fn joins_concepts(local: &str) -> bool {
    let words = words(local);
    words.len() >= 3
        && words[1..words.len() - 1]
            .iter()
            .any(|w| w.eq_ignore_ascii_case("and") || w.eq_ignore_ascii_case("or"))
}

/// Whether a class name is a miscellaneous class (P21).
pub fn is_miscellaneous(local: &str) -> bool {
    words(local).iter().any(|w| {
        matches!(
            w.to_lowercase().as_str(),
            "other" | "others" | "misc" | "miscellaneous" | "various" | "remaining" | "rest"
        )
    })
}

/// Whether an ontology IRI ends with a file extension (P36).
pub fn has_file_extension(iri: &str) -> bool {
    let lower = iri.to_lowercase();
    [
        ".owl", ".rdf", ".ttl", ".n3", ".rdfxml", ".owx", ".ofn", ".omn", ".nt", ".xml", ".jsonld",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_made_from_a_label_with_an_acronym_reads_as_that_label() {
        assert_eq!(
            normalize_label("HTTPServer"),
            normalize_label("HTTP server")
        );
        assert_eq!(normalize_label("Dr.Smith"), normalize_label("Dr. Smith"));
    }

    #[test]
    fn labels_differing_in_a_full_stop_between_digits_stay_apart() {
        assert_ne!(
            normalize_label("Version 1.2"),
            normalize_label("Version 12")
        );
        assert_eq!(normalize_label("Section 3.1"), "section 3 1");
        assert_eq!(normalize_label("O'Brien, Inc."), "o brien inc");
    }

    #[test]
    fn acronym_names_joining_concepts_are_found() {
        assert!(joins_concepts("HTTPOrFTPServer"));
        assert!(!joins_concepts("HTTPServer"));
    }

    #[test]
    fn names() {
        assert_eq!(local_name("https://w3id.org/acme/mfg#ToolWear"), "ToolWear");
        assert_eq!(
            namespace("http://purl.obolibrary.org/obo/BFO_1"),
            "http://purl.obolibrary.org/obo/"
        );
        assert_eq!(convention("has_part"), Some("snake_case"));
        assert_eq!(convention("hasPart"), Some("CamelCase"));
        assert_eq!(convention("GO_0008150"), None);
        assert_eq!(normalize_label("Tool-Wear"), "tool wear");
        assert_eq!(distance("ToolWear", "ToolCondition"), 9);
        assert_eq!(similar("ToolWear", "ToolCondition"), Some(109));
        assert_eq!(similar("Machine", "Machines"), Some(1));
        assert_eq!(similar("ToolWear", "Sensor"), None);
        assert_eq!(version_of("https://w3id.org/acme/mfg/2.3.0"), Some("2.3.0"));
        assert_eq!(version_of("http://e/o/v1.2"), Some("1.2"));
        assert_eq!(version_of("http://e/o"), None);
        assert_eq!(version_of("http://192.168.1.10"), None);
        assert_eq!(version_of("http://192.168.1.10/releases/current"), None);
        assert_eq!(version_of("http://10.0/o#1.2"), Some("1.2"));
        assert_eq!(version_of("http://10.0#1.2"), Some("1.2"));
        assert!(same_version("2.0", "2.0.0"));
        assert!(same_version("v1.10", "1.10"));
        assert!(!same_version("2.2.1", "2.3.0"));
        assert!(!same_version("1.1", "1.10"));
        assert!(is_text_property(
            "http://www.w3.org/2000/01/rdf-schema#comment"
        ));
        assert!(!is_text_property(model::vocab::OWL_VERSION_INFO));
        assert!(!is_text_property(
            "http://purl.org/vocab/vann/preferredNamespacePrefix"
        ));
        assert!(joins_concepts("ProcessAndProduct"));
        assert!(!joins_concepts("Andromeda"));
        assert!(is_miscellaneous("OtherMachine"));
        assert!(has_file_extension("http://e/bfo.owl"));
    }
}
