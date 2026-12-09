//! Fixes of the owl-fn grammar (`grammars/owl-fn/UPSTREAM.md`): each construct parses without error nodes, and its
//! tree is pinned as a snapshot.

use syntax::{SyntaxLanguage, parse};

fn assert_parses(name: &str, text: &str) {
    let tree = match parse(SyntaxLanguage::Functional, text) {
        Ok(tree) => tree,
        Err(err) => panic!("{name}: {err}"),
    };
    assert_eq!(tree.errors(), vec![], "{name}");
    insta::assert_snapshot!(name, tree.to_sexp());
}

#[test]
fn prefixed_names_with_non_ascii_letters() {
    assert_parses(
        "ofn_non_ascii_names",
        "Prefix(größe:=<http://example.org/größe#>)\n\
         Ontology(<http://example.org/o>\n\
         Declaration(Class(größe:Maß))\n\
         Declaration(Class(größe:\u{1F3ED}x))\n\
         )\n",
    );
}

#[test]
fn local_names_and_labels_starting_with_a_digit() {
    assert_parses(
        "ofn_digit_names",
        "Prefix(:=<http://example.org/x#>)\n\
         Ontology(<http://example.org/o>\n\
         Declaration(Class(:1a.b))\n\
         ClassAssertion(:A _:1b)\n\
         )\n",
    );
}

#[test]
fn prefix_spelled_like_a_keyword() {
    assert_parses(
        "ofn_keyword_prefix",
        "Prefix(Class:=<http://example.org/x#>)\n\
         Ontology(<http://example.org/o>\n\
         Declaration(Class(Class:A))\n\
         )\n",
    );
}

#[test]
fn swrl_rule() {
    assert_parses(
        "ofn_swrl_rule",
        "Prefix(:=<http://example.org/x#>)\n\
         Ontology(<http://example.org/o>\n\
         DLSafeRule(Annotation(:note \"r\") Body(ObjectPropertyAtom(:p Variable(:x) Variable(:y)) \
         ClassAtom(:A Variable(:x)) DataPropertyAtom(:d Variable(:x) \"1\") \
         BuiltInAtom(<http://www.w3.org/2003/11/swrlb#equal> Variable(:v) \"2\") \
         SameIndividualAtom(:i Variable(:y)) DifferentIndividualsAtom(Variable(:x) :i) \
         DataRangeAtom(<http://www.w3.org/2001/XMLSchema#integer> Variable(:v)))\
         Head(ClassAtom(:B Variable(:y))))\n\
         )\n",
    );
}
