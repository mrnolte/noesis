// Tool rows reuse Workspace.editorDrop for editor targets/preview. A detached tool window has no editor target.

import { startDrag } from "../drag/drag.svelte";
import { icons } from "../icons";
import { fileName } from "../text/textbuffers.svelte";
import { badgeLetter } from "../view/model";
import type { Selection, Workspace } from "./workspace.svelte";

/** Watches a press on a row that shows `shown` for a drag into the editor; `more` are the other rows of a selection of
 *  several, which open as tabs after it. */
export function dragToEditor(event: PointerEvent, ws: Workspace, shown: Selection, more: Selection[] = []) {
  const target = shown.target;
  const kind = target.type === "file" ? "File" : (shown.kind ?? (target.type === "ontology" ? "Ontology" : "Class"));
  const title =
    shown.title ??
    (target.type === "ontology" ? ws.fileName(target.doc).replace(/\.[^.]+$/, "") : target.type === "file" ? fileName(target.path) : target.iri);
  const label = more.length > 0 ? `${title} +${more.length}` : title;
  startDrag(
    event,
    kind === "File" ? { title: label, icon: icons.fileText } : { title: label, icon: badgeLetter(kind), badge: `kb-${kind}` },
    (point) => ws.editorDrop?.find(point) ?? null,
    (target) => ws.editorDrop?.drop(target.value, [{ ...shown, title, kind }, ...more]),
  );
}
