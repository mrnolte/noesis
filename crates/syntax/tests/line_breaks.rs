//! The shared line-break fixtures: editor edits applied to the original text.

use serde::Deserialize;
use syntax::Text;

#[derive(Deserialize)]
struct Fixtures {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    text: String,
    edits: Vec<Edit>,
    result: String,
    #[serde(default)]
    joined: Vec<usize>,
}

#[derive(Deserialize)]
struct Edit {
    from: usize,
    to: usize,
    text: String,
}

#[test]
fn line_break_fixtures_hold() {
    let fixtures: Fixtures =
        serde_json::from_str(include_str!("fixtures/line-breaks.json")).expect("fixtures");
    for case in fixtures.cases {
        let text = Text::new(&case.text);
        let edits = text
            .editor_edits(case.edits.iter().map(|e| (e.from, e.to, e.text.as_str())))
            .unwrap_or_else(|| panic!("{}: edits fit", case.name));
        let mut result = case.text.clone();
        for edit in edits.iter().rev() {
            result.replace_range(edit.range.clone(), &edit.text);
        }
        assert_eq!(result, case.result, "{}", case.name);
        let joined = text.editor_joins(&edits, &Text::new(&result));
        assert_eq!(joined, case.joined, "{}: joined", case.name);
    }
}
