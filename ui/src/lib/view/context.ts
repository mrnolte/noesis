// What the rows of a tab need from it: the subject, the revision the view shows, editing and commands. Rows send
// „field X of row Y has the text T“; the core plans the commands.

import { getContext, setContext } from "svelte";
import {
  commands,
  type AxiomIdDto,
  type CommandDto,
  type FieldError,
  type Message,
  type FieldTarget,
  type FieldValueDto,
  type Row,
  type ValueTypeDto,
  type ValueTypes,
} from "../api/bindings";
import { call, CoreError, messageOf } from "../api/core";
import type { Workspace } from "../shell/workspace.svelte";
import type { Editing } from "./editing.svelte";
import type { FieldEdit } from "./fieldedits.svelte";
import type { Folding } from "./flatten";
import type { TableScroll } from "./tables.svelte";
import type { TabProblems } from "../problems/problems.svelte";

interface TabContext {
  ws: Workspace;
  /** The entity of an entity tab. */
  subject: string | null;
  /** The document of an ontology tab. */
  doc: number | null;
  folding: Folding;
  /** The sideways offsets of the tables. */
  tables: TableScroll;
  /** The problems of the view. */
  problems: TabProblems;
  /** The key of the focused item. */
  readonly focus: string | null;
  /** The revision of the shown view. */
  revision(): number;
  /** The field being edited. */
  editing: Editing;
  /** The edit of a field that begins now: what is typed later goes to `target`, whatever the view shows then. */
  open(target: FieldTarget): FieldEdit;
  /** Sends `value` for `target` at once. */
  edit(target: FieldTarget, value: FieldValueDto): Promise<FieldError | null>;
  /** The annotations whose value type changes with that of `row`: the selection it is in, else itself. */
  typedWith(row: Row): AxiomIdDto[];
  /** Gives the values of the annotations `ids` one type, all or none; why not. */
  changeTypes(ids: AxiomIdDto[], type: ValueTypeDto): Promise<FieldError | null>;
  /** Tells the user that the core refused `text` for the field `field`, which is not there any more to show it. */
  refused(field: string, text: string, error: FieldError): void;
  /** Runs the commands as one transaction; whether the core took them. */
  run(label: Message, list: CommandDto[]): Promise<boolean>;
  copy(row: Row): Promise<void>;
  /** The menu of the ontology pill of an editable row: „Move to“ the other editable ontologies. */
  pillMenu(row: Row, element: HTMLElement): void;
  valueTypes(doc: number): Promise<ValueTypes | null>;
  /** Shows or hides the annotations of `key`. */
  toggle(key: string): void;
  /** Opens or closes an add row for an annotation of `key`. */
  addNested(key: string, open: boolean): void;
  /** Opens or closes the add row of group `id`. */
  adding(id: string, open: boolean): void;
  /** Re-reads the folding into the list. */
  refold(): void;
  /** Loads the view anew (e.g. after a web import was fetched again: its „Cached … Ago“ changes without a model
   *  change). */
  reload(): void;
}

/** What a field does with its text, fixed when it opens: the row around it may be of something else by the time the text
 *  goes out. */
export interface FieldText {
  /** The document the text is for. */
  doc: number | null;
  /** The text alone is no edit: the row asks for more, another field of it sends both. */
  part?: boolean;
  /** The row holds such a part already, which goes with this field. */
  begun?: boolean;
  /** The field went with a text that is only a part, which nothing else holds. */
  dropped?(text: string): void;
  /** Commits `text`; `moved` says whether the field holds another text by now, which an owner must not close. */
  commit(text: string, moved: () => boolean): Promise<FieldError | null>;
}

const KEY = Symbol("tab");

export function setTab(context: TabContext) {
  setContext(KEY, context);
}

/** The tab a component is in; every row is in one. */
export function tab(): TabContext {
  return getContext<TabContext>(KEY);
}

/** A failed command as an error at the field: the field error of the core, or the message of the rejection. */
export function fieldError(err: unknown): FieldError {
  if (err instanceof CoreError) {
    return err.error.field ?? { message: err.error.message, range: null, part: "Field" };
  }
  return { message: messageOf(err), range: null, part: "Field" };
}

/** The context functions that only call the core. */
export function coreActions(workspace: () => Workspace, revision: () => number) {
  return {
    async run(label: Message, list: CommandDto[]): Promise<boolean> {
      try {
        await call(commands.execute({ label, commands: list, expected: revision() }));
        return true;
      } catch (err) {
        workspace().report(err);
        return false;
      }
    },
    async copy(row: Row) {
      try {
        await call(commands.copyToCurrent([row.id], revision()));
      } catch (err) {
        workspace().report(err);
      }
    },
  };
}

/** The value types of the documents of one project: of each document the newest revision asked for, asked once.
 *  It belongs to the project and goes with it. */
export class ValueTypesCache {
  private kept = new Map<number, { revision: number; types: Promise<ValueTypes | null> }>();

  /** How many documents it holds types of. */
  get size(): number {
    return this.kept.size;
  }

  /** The value types of `doc` for a view at `revision`; a view older than the types kept takes those. An answer that
   *  failed is not kept: the next question asks again. */
  get(doc: number, revision: number): Promise<ValueTypes | null> {
    const kept = this.kept.get(doc);
    if (kept && kept.revision >= revision) return kept.types;
    const types = call(commands.valueTypes(doc)).catch(() => null);
    const entry = { revision, types };
    this.kept.set(doc, entry);
    void types.then((answer) => {
      if (answer === null && this.kept.get(doc) === entry) this.kept.delete(doc);
    });
    return types;
  }
}
