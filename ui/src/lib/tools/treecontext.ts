// What the selection of a tree of a tool window can do, for its menu and its keys.

import type { EntityKindDto, FileEntry } from "../api/bindings";
import type { TreeContext } from "../actions/tree";
import type { Workspace } from "../shell/workspace.svelte";
import { msg } from "../i18n/i18n.svelte";

/** A selected entity, with the name the tree shows. */
export interface SelectedEntity {
  iri: string;
  kind: EntityKindDto;
  name: string;
}

/** The selection `entities` of the Entities tool window of `ws`. */
export function entitiesContext(ws: Workspace, entities: SelectedEntity[]): TreeContext {
  const one = entities.length === 1 ? entities[0] : null;
  const some = entities.length > 0;
  return {
    ws,
    file: null,
    entity: null,
    iris: entities.map((e) => e.iri),
    openRight: one ? () => ws.openToTheRight({ type: "entity", iri: one.iri }) : null,
    below: one,
    opening: some ? { count: entities.length, noun: "entity", run: () => entities.forEach((e) => ws.openTab({ type: "entity", iri: e.iri }, e.name, e.kind)) } : null,
    deleting: some
      ? {
          count: entities.length,
          noun: "entity",
          run: () =>
            ws.requestDelete(
              entities.map((e) => e.iri),
              entities.map((e) => e.name),
            ),
        }
      : null,
  };
}

/** The selection `entries` of the Project tool window of `ws`; `root` if it is the project folder itself. */
export function filesContext(ws: Workspace, entries: FileEntry[], root: boolean): TreeContext {
  const files = entries.filter((e) => e.kind !== "Folder");
  const one = entries.length === 1 ? entries[0] : null;
  const some = entries.length > 0;
  return {
    ws,
    file: one ? { path: ws.absolute(one.path), doc: one.doc, relative: one.path } : root && ws.project ? { path: ws.project.root, doc: null, relative: null } : null,
    paths: entries.length > 1 ? entries.map((e) => ws.absolute(e.path)) : undefined,
    entity: null,
    openRight: null,
    below: null,
    root,
    opening: some
      ? {
          count: one ? 1 : files.length,
          noun: "file",
          blocked: files.length === 0 ? msg("tree-folders") : undefined,
          run: () => {
            for (const file of files) {
              if (file.doc !== null) ws.openTab({ type: "ontology", doc: file.doc });
              else void ws.openFile(file.path);
            }
          },
        }
      : null,
    deleting: some ? { count: entries.length, noun: "file", run: () => ws.dialog.replace({ type: "deleteFiles", value: entries.map((e) => e.path) }) } : null,
  };
}
