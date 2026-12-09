//! Where a link leads on Ctrl/Cmd+click: an IRI of an entity opens its tab, an IRI of a
//! document of the project its ontology tab (by ontology or version IRI, or as an import resolves it: catalog,
//! project file, cache), a namespace of such a document too; any other web link goes to the browser.

use model::{DocId, Snapshot};
use serde::Serialize;
use specta::Type;

use crate::dto::DocIdDto;
use crate::project::ProjectState;

/// What a link opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum LinkTarget {
    /// An entity a document mentions: its tab.
    Entity {
        /// Its IRI.
        iri: String,
    },
    /// A document of the project: its ontology tab.
    Document {
        /// The document.
        doc: DocIdDto,
    },
    /// A web link (`http`, `https`, `mailto`): the browser.
    Web {
        /// The link.
        href: String,
    },
    /// Nothing that opens.
    Nothing,
}

/// Where `href` leads in `snapshot`.
pub(crate) fn link_target(state: &ProjectState, snapshot: &Snapshot, href: &str) -> LinkTarget {
    let href = href.trim();
    let href = href
        .strip_prefix('<')
        .and_then(|h| h.strip_suffix('>'))
        .unwrap_or(href);
    if href.is_empty() {
        return LinkTarget::Nothing;
    }
    if let Some(doc) = document_of(state, snapshot, href) {
        return LinkTarget::Document { doc: doc.into() };
    }
    let iri = model::iri(href);
    if snapshot
        .documents()
        .any(|document| document.store().by_iri(&iri).next().is_some())
    {
        return LinkTarget::Entity {
            iri: href.to_owned(),
        };
    }
    // A namespace: the ontology whose IRI it is with `#` or `/` (`https://w3id.org/acme/mfg#`).
    if let Some(base) = href.strip_suffix('#').or_else(|| href.strip_suffix('/'))
        && !base.is_empty()
        && let Some(doc) = document_of(state, snapshot, base)
    {
        return LinkTarget::Document { doc: doc.into() };
    }
    if is_web_link(href) {
        LinkTarget::Web {
            href: href.to_owned(),
        }
    } else {
        LinkTarget::Nothing
    }
}

/// The document whose ontology or version IRI is `iri`, or to which an import of `iri` resolves.
fn document_of(state: &ProjectState, snapshot: &Snapshot, iri: &str) -> Option<DocId> {
    let named = snapshot.documents().find(|document| {
        document.store().ontology_ids().any(|(_, id)| {
            id.iri.as_ref().is_some_and(|i| i.as_ref() == iri)
                || id.viri.as_ref().is_some_and(|v| v.as_ref() == iri)
        })
    });
    if let Some(document) = named {
        return Some(document.id());
    }
    let file = state.imports.of_iri(iri)?.resolution.file()?;
    snapshot
        .documents()
        .find(|document| document.path() == file)
        .map(|document| document.id())
}

/// Whether `href` is a link the browser or mail program opens: `http`, `https` or `mailto` with something after the
/// scheme, without whitespace or control characters. The views show such links as web links, and the app opens
/// nothing else.
pub fn is_web_link(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    let scheme = ["http://", "https://", "mailto:"]
        .iter()
        .find(|s| lower.starts_with(**s));
    scheme.is_some_and(|s| href.len() > s.len())
        && !href.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[cfg(test)]
mod tests {
    use super::is_web_link;

    #[test]
    fn link_with_whitespace_is_not_a_web_link() {
        assert!(is_web_link("https://example.org/a?b=c#d"));
        assert!(is_web_link("HTTP://example.org"));
        assert!(is_web_link("mailto:someone@example.org"));
        assert!(!is_web_link("https://"));
        assert!(!is_web_link("file:///C:/Windows/notepad.exe"));
        assert!(!is_web_link(r"C:\Windows\notepad.exe"));
        assert!(!is_web_link("javascript:alert(1)"));
        assert!(!is_web_link("https://example.org/a b"));
        assert!(!is_web_link("https://example.org/\n"));
        assert!(!is_web_link("https://example.org/\u{7f}"));
    }
}
