//! OASIS XML Catalogs 1.1 URI mappings and their source positions.
//! The resolver uses the mappings; diagnostics and catalog edits use the positions.
//!
//! Read from quick-xml events like RDF/XML. Only the entries that map URIs count: `uri`, `rewriteURI`
//! and `nextCatalog`, also inside `group`; `xml:base` applies to the element and its descendants. Entries for
//! public and system identifiers do not map ontology IRIs and are skipped.

use std::collections::HashMap;
use std::ops::Range;

use crate::iri_path::{Encoding, encode};
use crate::text::{Src, line_number_in};
use crate::xml::{self, Element, Scope, XmlProblem};

/// The namespace of OASIS XML catalogs.
pub(crate) const CATALOG_NAMESPACE: &str = "urn:oasis:names:tc:entity:xmlns:xml:catalog";

/// A catalog file: its entries in document order, groups flattened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog {
    /// The entries.
    pub entries: Vec<CatalogEntry>,
}

/// One format-preserving catalog edit for a diagnostic quick fix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogEdit {
    /// Remove the entry containing this byte offset.
    Remove(usize),
    /// Change the mapped IRI of the entry containing this byte offset.
    Rename {
        /// A byte offset within the entry.
        offset: usize,
        /// Its corrected mapped IRI.
        iri: String,
    },
    /// Set a mapping, replacing mappings of the same IRI in this catalog.
    Map {
        /// The imported IRI.
        iri: String,
        /// The absolute target IRI.
        target: String,
    },
}

/// Applies one catalog edit, preserving every unrelated byte and validating the resulting XML.
pub fn edit_catalog(raw: &str, base: &str, edit: &CatalogEdit) -> Result<String, CatalogError> {
    let catalog = read_catalog(raw, base)?;
    let fail = || CatalogError {
        line: 1,
        problem: CatalogProblem::Stale,
    };
    let mut out = raw.to_owned();
    match edit {
        CatalogEdit::Remove(offset) | CatalogEdit::Rename { offset, .. } => {
            let entry = catalog
                .entries
                .iter()
                .find(|e| e.range.contains(offset))
                .ok_or_else(fail)?;
            match edit {
                CatalogEdit::Remove(_) => out.replace_range(with_its_line(raw, &entry.range), ""),
                CatalogEdit::Rename { iri, .. } => {
                    let text = Src::whole(raw);
                    let element =
                        xml::parse_element(&text, entry.range.clone()).map_err(|_| fail())?;
                    let attr = element
                        .attrs
                        .iter()
                        .find(|a| &text[a.name.clone()] == "name")
                        .ok_or_else(fail)?;
                    out.replace_range(attr.value.clone(), &quick_xml::escape::escape(iri));
                }
                _ => {}
            }
        }
        CatalogEdit::Map { iri, target } => {
            for entry in catalog.entries.iter().rev() {
                if matches!(&entry.kind, CatalogEntryKind::Uri { name, .. } if name == iri) {
                    out.replace_range(with_its_line(raw, &entry.range), "");
                }
            }
            let (root, _) = xml::document_element(&Src::whole(&out)).map_err(|_| fail())?;
            let line_end = if raw.contains("\r\n") { "\r\n" } else { "\n" };
            let mapping = format!(
                "    <uri xmlns=\"{CATALOG_NAMESPACE}\" name=\"{}\" uri=\"{}\"/>{line_end}",
                quick_xml::escape::escape(iri),
                quick_xml::escape::escape(target)
            );
            if let Some(end) = root.end_tag {
                // On a line of its own: before the line of the end tag, or after what stands before it there.
                let line = out[..end.start].rfind('\n').map_or(0, |at| at + 1);
                if line > 0 && out[line..end.start].trim().is_empty() {
                    out.insert_str(line, &mapping);
                } else {
                    out.insert_str(end.start, &format!("{line_end}{mapping}"));
                }
            } else {
                let mapping = format!("{line_end}{mapping}");
                let name = out[root.name.clone()].to_owned();
                out.replace_range(
                    root.tag.end - 2..root.tag.end,
                    &format!(">{mapping}</{name}>"),
                );
            }
        }
    }
    read_catalog(&out, base)?;
    Ok(out)
}

/// The range `entry` of `raw`, with its whole line if nothing else is on it.
fn with_its_line(raw: &str, entry: &Range<usize>) -> Range<usize> {
    let start = raw[..entry.start].rfind('\n').map_or(0, |at| at + 1);
    let end = raw[entry.end..]
        .find('\n')
        .map_or(raw.len(), |at| entry.end + at + 1);
    let alone = raw[start..entry.start].trim().is_empty() && raw[entry.end..end].trim().is_empty();
    if alone && start > 0 {
        start..end
    } else {
        entry.clone()
    }
}

/// One entry of a catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    /// What the entry maps.
    pub kind: CatalogEntryKind,
    /// The element, from `<` to `>`.
    pub range: Range<usize>,
    /// The value of the target attribute (`uri`, `rewritePrefix`, `catalog`), between the quotes.
    pub target: Range<usize>,
    /// The line of the element, counted from 1.
    pub line: usize,
}

/// What a catalog entry maps; targets are absolute IRIs, resolved against the base of the entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogEntryKind {
    /// `<uri name="…" uri="…"/>`: one IRI to one target.
    Uri {
        /// The IRI that is mapped.
        name: String,
        /// The target.
        uri: String,
    },
    /// `<rewriteURI uriStartString="…" rewritePrefix="…"/>`: IRIs that start with `start` get `prefix` instead.
    RewriteUri {
        /// The start of the IRIs that are rewritten.
        start: String,
        /// What replaces the start.
        prefix: String,
    },
    /// `<nextCatalog catalog="…"/>`: a catalog consulted when this one has no match.
    NextCatalog {
        /// The catalog file.
        catalog: String,
    },
}

/// What is wrong in a catalog.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CatalogProblem {
    /// It is no well-formed XML.
    #[error(transparent)]
    Xml(#[from] XmlProblem),
    /// The root element is another one.
    #[error("the root element is not an OASIS `catalog` but `{name}` in namespace `{namespace}`")]
    Root {
        /// The local name of the root element.
        name: String,
        /// Its namespace.
        namespace: String,
    },
    /// An entry lacks an attribute.
    #[error("`{element}` without the attribute `{attribute}`")]
    NoAttribute {
        /// The tag of the entry.
        element: String,
        /// The missing attribute.
        attribute: String,
    },
    /// A target or base is no IRI reference.
    #[error("`{0}` is no valid IRI reference")]
    Reference(String),
    /// The entry to change is not there as it was.
    #[error("the catalog entry is stale")]
    Stale,
}

/// Why a catalog could not be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {problem}")]
pub struct CatalogError {
    /// The line of the error, counted from 1.
    pub line: usize,
    /// What is wrong.
    pub problem: CatalogProblem,
}

/// Reads the catalog `text`; `base` is the absolute IRI of the catalog file, against which relative targets
/// resolve.
pub fn read_catalog(raw: &str, base: &str) -> Result<Catalog, CatalogError> {
    let fail = |offset: usize, problem: CatalogProblem| CatalogError {
        line: line_number_in(raw, offset),
        problem,
    };
    let text = &Src::whole(raw);
    let (root, entities) =
        xml::document_element(text).map_err(|err| fail(err.offset, err.problem.into()))?;
    let mut reader = Reader {
        raw,
        text,
        entities: &entities,
        entries: Vec::new(),
    };
    let mut scope = Scope::default();
    scope
        .push(text, &root.attrs, &entities)
        .map_err(|err| fail(err.offset, err.problem.into()))?;
    let (ns, local) = scope
        .resolve(text, root.name.clone(), true)
        .map_err(|err| fail(err.offset, err.problem.into()))?;
    if ns != CATALOG_NAMESPACE || local != "catalog" {
        return Err(fail(
            root.name.start,
            CatalogProblem::Root {
                name: local.to_owned(),
                namespace: ns.to_owned(),
            },
        ));
    }
    let base = reader.base(&root, base.to_owned())?;
    reader.children(&root, &scope, &base)?;
    Ok(Catalog {
        entries: reader.entries,
    })
}

struct Reader<'a> {
    raw: &'a str,
    text: &'a Src<'a>,
    entities: &'a HashMap<String, String>,
    entries: Vec<CatalogEntry>,
}

impl Reader<'_> {
    fn fail(&self, offset: usize, problem: CatalogProblem) -> CatalogError {
        CatalogError {
            line: line_number_in(self.raw, offset),
            problem,
        }
    }

    fn children(
        &mut self,
        parent: &Element,
        outer: &Scope,
        base: &str,
    ) -> Result<(), CatalogError> {
        for child in parent.children() {
            let mut scope = outer.clone();
            scope
                .push(self.text, &child.attrs, self.entities)
                .map_err(|err| self.fail(err.offset, err.problem.into()))?;
            let (ns, local) = scope
                .resolve(self.text, child.name.clone(), true)
                .map_err(|err| self.fail(err.offset, err.problem.into()))?;
            if ns != CATALOG_NAMESPACE {
                continue;
            }
            let base = self.base(child, base.to_owned())?;
            match local {
                "group" => self.children(child, &scope, &base)?,
                "uri" => {
                    let name = self.required(child, "name")?.1;
                    let (target, uri) = self.required(child, "uri")?;
                    let uri = self.resolve(&base, &uri, target.start)?;
                    self.push(child, CatalogEntryKind::Uri { name, uri }, target);
                }
                "rewriteURI" => {
                    let start = self.required(child, "uriStartString")?.1;
                    let (target, prefix) = self.required(child, "rewritePrefix")?;
                    let prefix = self.resolve(&base, &prefix, target.start)?;
                    self.push(
                        child,
                        CatalogEntryKind::RewriteUri { start, prefix },
                        target,
                    );
                }
                "nextCatalog" => {
                    let (target, catalog) = self.required(child, "catalog")?;
                    let catalog = self.resolve(&base, &catalog, target.start)?;
                    self.push(child, CatalogEntryKind::NextCatalog { catalog }, target);
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn push(&mut self, element: &Element, kind: CatalogEntryKind, target: Range<usize>) {
        self.entries.push(CatalogEntry {
            kind,
            range: element.range.clone(),
            target,
            line: line_number_in(self.raw, element.range.start),
        });
    }

    /// The value range and the unescaped value of the unprefixed attribute `name`.
    fn attribute(
        &self,
        element: &Element,
        name: &str,
    ) -> Result<Option<(Range<usize>, String)>, CatalogError> {
        let Some(attr) = element
            .attrs
            .iter()
            .find(|a| &self.text[a.name.clone()] == name)
        else {
            return Ok(None);
        };
        let value = xml::unescape(&self.text[attr.value.clone()], self.entities)
            .map_err(|problem| self.fail(attr.value.start, problem.into()))?;
        Ok(Some((attr.value.clone(), value)))
    }

    fn required(
        &self,
        element: &Element,
        name: &str,
    ) -> Result<(Range<usize>, String), CatalogError> {
        self.attribute(element, name)?.ok_or_else(|| {
            let tag = &self.text[element.name.clone()];
            self.fail(
                element.range.start,
                CatalogProblem::NoAttribute {
                    element: tag.to_owned(),
                    attribute: name.to_owned(),
                },
            )
        })
    }

    /// The base of `element`: its `xml:base` resolved against `outer`, or `outer`.
    fn base(&self, element: &Element, outer: String) -> Result<String, CatalogError> {
        let Some(attr) = element
            .attrs
            .iter()
            .find(|a| &self.text[a.name.clone()] == "xml:base")
        else {
            return Ok(outer);
        };
        let value = xml::unescape(&self.text[attr.value.clone()], self.entities)
            .map_err(|problem| self.fail(attr.value.start, problem.into()))?;
        self.resolve(&outer, &value, attr.value.start)
    }

    fn resolve(&self, base: &str, reference: &str, at: usize) -> Result<String, CatalogError> {
        resolve_reference(base, reference)
            .ok_or_else(|| self.fail(at, CatalogProblem::Reference(reference.to_owned())))
    }
}

/// `reference` resolved against the absolute IRI `base`. Catalog editors often write file paths unencoded: both are
/// encoded as a reference first ([`Encoding::Reference`]).
pub(crate) fn resolve_reference(base: &str, reference: &str) -> Option<String> {
    let reference = encode(reference, Encoding::Reference);
    let base = oxiri::Iri::parse(encode(base, Encoding::Reference)).ok()?;
    base.resolve(&reference).ok().map(|iri| iri.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "file:///project/catalog-v001.xml";

    const CATALOG: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <group id="Folder Repository" prefer="public" xml:base="">
        <uri name="http://purl.obolibrary.org/obo/bfo.owl" uri="imports/bfo 2020.owl"/>
    </group>
    <group xml:base="sub/">
        <uri name="http://e/a" uri="a.ttl"/>
    </group>
    <uri name="http://e/x?a=1&amp;b=2" uri="x.ttl"/>
    <system systemId="http://e/dtd" uri="ignored.dtd"/>
    <rewriteURI uriStartString="http://purl.obolibrary.org/obo/" rewritePrefix="imports/obo/"/>
    <nextCatalog catalog="imports/catalog-v001.xml"/>
</catalog>
"#;

    #[test]
    fn catalog_entries_with_lines_and_bases() {
        let catalog = read_catalog(CATALOG, BASE).expect("reads");
        let kinds: Vec<(usize, &CatalogEntryKind)> =
            catalog.entries.iter().map(|e| (e.line, &e.kind)).collect();
        assert_eq!(
            kinds,
            vec![
                (
                    4,
                    &CatalogEntryKind::Uri {
                        name: "http://purl.obolibrary.org/obo/bfo.owl".to_owned(),
                        uri: "file:///project/imports/bfo%202020.owl".to_owned(),
                    }
                ),
                (
                    7,
                    &CatalogEntryKind::Uri {
                        name: "http://e/a".to_owned(),
                        uri: "file:///project/sub/a.ttl".to_owned(),
                    }
                ),
                (
                    9,
                    &CatalogEntryKind::Uri {
                        name: "http://e/x?a=1&b=2".to_owned(),
                        uri: "file:///project/x.ttl".to_owned(),
                    }
                ),
                (
                    11,
                    &CatalogEntryKind::RewriteUri {
                        start: "http://purl.obolibrary.org/obo/".to_owned(),
                        prefix: "file:///project/imports/obo/".to_owned(),
                    }
                ),
                (
                    12,
                    &CatalogEntryKind::NextCatalog {
                        catalog: "file:///project/imports/catalog-v001.xml".to_owned(),
                    }
                ),
            ]
        );
        let first = &catalog.entries[0];
        assert_eq!(&CATALOG[first.target.clone()], "imports/bfo 2020.owl");
        assert!(CATALOG[first.range.clone()].starts_with("<uri "));
    }

    #[test]
    fn ill_formed_catalog_has_line() {
        let text = "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n  <uri name=\"a\" uri=\"b\">\n</catalog>\n";
        let err = read_catalog(text, BASE).expect_err("ill-formed");
        assert_eq!(err.line, 3, "{err}");
    }

    #[test]
    fn catalog_entry_without_target_is_an_error() {
        let text = "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n  <uri name=\"a\"/>\n</catalog>\n";
        let err = read_catalog(text, BASE).expect_err("no target");
        assert_eq!(err.line, 2);
        assert!(
            matches!(&err.problem, CatalogProblem::NoAttribute { attribute, .. } if attribute == "uri"),
            "{err}"
        );
    }

    #[test]
    fn other_root_is_no_catalog() {
        let err = read_catalog(
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"/>",
            BASE,
        )
        .expect_err("no catalog");
        assert_eq!(err.line, 1);
    }

    #[test]
    fn resolve_reference_encodes_paths() {
        assert_eq!(
            resolve_reference(
                "file:///C:/Git%20Repositories/p/catalog.xml",
                "imports\\a b.owl"
            )
            .as_deref(),
            Some("file:///C:/Git%20Repositories/p/imports/a%20b.owl")
        );
        assert_eq!(
            resolve_reference(BASE, "http://e/abs").as_deref(),
            Some("http://e/abs")
        );
    }

    const PROJECT: &str = "file:///C:/p/catalog-v001.xml";

    #[test]
    fn catalog_reference_with_percent_resolves_to_the_file() {
        assert_eq!(
            resolve_reference(PROJECT, "lib 100%.ttl").as_deref(),
            Some("file:///C:/p/lib%20100%25.ttl")
        );
    }

    #[test]
    fn catalog_reference_with_hash_names_the_file() {
        assert_eq!(
            resolve_reference(PROJECT, "v#1/lib?.ttl").as_deref(),
            Some("file:///C:/p/v%231/lib%3F.ttl")
        );
        assert_eq!(
            resolve_reference(PROJECT, "file:///C:/q/v#1.ttl").as_deref(),
            Some("file:///C:/q/v%231.ttl")
        );
    }

    #[test]
    fn catalog_reference_keeps_escapes() {
        assert_eq!(
            resolve_reference(PROJECT, "a%20b.ttl").as_deref(),
            Some("file:///C:/p/a%20b.ttl")
        );
    }

    #[test]
    fn http_reference_keeps_query_and_fragment() {
        assert_eq!(
            resolve_reference(PROJECT, "http://e/onto?format=owl#x").as_deref(),
            Some("http://e/onto?format=owl#x")
        );
    }

    #[test]
    fn catalog_reference_with_a_drive_is_a_file() {
        assert_eq!(
            resolve_reference(PROJECT, "D:\\lib\\a.ttl").as_deref(),
            Some("file:///D:/lib/a.ttl")
        );
        assert_eq!(
            resolve_reference(PROJECT, "D:\\lib\\a%20b.ttl").as_deref(),
            Some("file:///D:/lib/a%20b.ttl")
        );
    }

    #[test]
    fn http_reference_keeps_an_ipv6_host() {
        assert_eq!(
            resolve_reference(PROJECT, "http://[::1]/onto").as_deref(),
            Some("http://[::1]/onto")
        );
    }
}
