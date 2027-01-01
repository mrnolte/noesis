// Markdown in the text editor: parsed while typing, colored with the classes of the source view.

import { Language, ParseContext, defineLanguageFacet, language, syntaxTree } from "@codemirror/language";
import { RangeSetBuilder, type Extension } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import { Table, parser } from "@lezer/markdown";
import "../source/highlight.css";

const markdown = new Language(defineLanguageFacet(), parser.configure(Table), [], "markdown");
const plain = new Language(defineLanguageFacet(), ParseContext.getSkippingParser());
const MAX_BYTES = 512 * 1024;

// Inline markup may nest across line breaks. Count possible openers up to a blank line before the parser
// sees the text: deeply nested spans exhaust its stack and a long chain of list markers can take seconds.
function safeToParse(text: string): boolean {
  if (text.length > MAX_BYTES / 3 && new TextEncoder().encode(text).length > MAX_BYTES) return false;
  const markers = /\n\n|[>*_+\[~-]|\d[.)](?=\s)/g;
  let count = 0;
  for (let match; (match = markers.exec(text));) {
    if (match[0] === "\n\n") count = 0;
    else if (++count > 1024) return false;
  }
  return true;
}

const mark = (cls: string) => Decoration.mark({ class: cls });
const heading = mark("cm-heading");
const literal = mark("cm-str");
const comment = mark("cm-com");
const punctuation = mark("cm-punct");
const markup = mark("cm-name");

/** The color of a node, by its name in the grammar. */
const MARKS: Record<string, Decoration> = {
  SetextHeading1: heading,
  SetextHeading2: heading,
  TableHeader: heading,
  StrongEmphasis: mark("cm-strong"),
  Emphasis: mark("cm-em"),
  InlineCode: literal,
  CodeText: literal,
  LinkTitle: literal,
  CodeInfo: markup,
  LinkLabel: markup,
  HTMLBlock: markup,
  HTMLTag: markup,
  URL: mark("cm-iri"),
  Comment: comment,
  CommentBlock: comment,
  Entity: mark("cm-num"),
  Escape: mark("cm-num"),
  EmphasisMark: punctuation,
  LinkMark: punctuation,
  ListMark: punctuation,
  QuoteMark: punctuation,
  TableDelimiter: punctuation,
  HorizontalRule: punctuation,
};
for (let level = 1; level <= 6; level++) MARKS[`ATXHeading${level}`] = heading;

function colors(view: EditorView): DecorationSet {
  const found = new RangeSetBuilder<Decoration>();
  let done = 0;
  for (const { from, to } of view.visibleRanges) {
    syntaxTree(view.state).iterate({
      from,
      to,
      enter(node) {
        const color = MARKS[node.name];
        // A node that reaches into the next visible range is there already.
        if (color && node.from >= done && node.from < node.to) found.add(node.from, node.to, color);
      },
    });
    done = to;
  }
  return found.finish();
}

const coloring = ViewPlugin.define<{ colors: DecorationSet; update: (update: ViewUpdate) => void }>(
  (view) => ({
    colors: colors(view),
    update(update) {
      // The parser goes on in the background: a further tree colors what it had not reached.
      if (update.docChanged || update.viewportChanged || syntaxTree(update.startState) !== syntaxTree(update.state)) {
        this.colors = colors(update.view);
      }
    },
  }),
  { decorations: (plugin) => plugin.colors },
);

// Choose the parser for the new document itself, including on paste, undo and changes from another editor.
export const markdownHighlighting: Extension = [
  language.compute(["doc"], ({ doc }) => doc.length <= MAX_BYTES && safeToParse(doc.toString()) ? markdown : plain),
  coloring,
];
