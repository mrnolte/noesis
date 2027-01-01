// Markdown in the text editor: parsed while typing, colored with the classes of the source view.

import { Language, defineLanguageFacet, syntaxTree } from "@codemirror/language";
import { RangeSetBuilder, type Extension } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import { Table, parser } from "@lezer/markdown";
import "../source/highlight.css";

const language = new Language(defineLanguageFacet(), parser.configure(Table), [], "markdown");

const mark = (cls: string) => Decoration.mark({ class: cls });
const heading = mark("cm-kw cm-strong");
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

export const markdownHighlighting: Extension = [language.extension, coloring];
