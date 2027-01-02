// Ctrl/Cmd+click navigation: the core resolves project entities and
// documents before web links, including catalog-resolved imports.

import { commands } from "../api/bindings";
import { call } from "../api/core";
import type { Workspace } from "../shell/workspace.svelte";
import type { HoverTarget } from "./hover.svelte";
import { RevisionCache } from "./revisioned";

/** Opens what a reference stands for on Ctrl/Cmd+click: an entity or document in its tab; an import or a
 *  namespace where its IRI leads. */
export function openTarget(ws: Workspace, target: HoverTarget) {
  if (target.type === "entity") ws.openTab({ type: "entity", iri: target.iri });
  else if (target.type === "doc") ws.openTab({ type: "ontology", doc: target.doc });
  else if (target.type === "import") void followLink(ws, target.iri);
  else if (target.type === "namespace") void followLink(ws, target.namespace);
}

/** Opens where `href` leads, in the project it was followed in. */
export async function followLink(ws: Workspace, href: string) {
  const session = ws.session;
  try {
    const target = await call(commands.followLink(href));
    if (!session.alive) return;
    if (target.type === "Entity") ws.openTab({ type: "entity", iri: target.iri });
    else if (target.type === "Document") ws.openTab({ type: "ontology", doc: target.doc });
    else if (target.type === "Web") await call(commands.openLink(target.href));
  } catch (err) {
    if (session.alive) ws.report(err);
  }
}

/** Opens the file `path` (absolute) on Ctrl/Cmd+click, as a double click in the Project tool window does: a loaded
 *  ontology in its view, any other file as text, at `line` (from 1) or the heading `anchor` if it is given. Which document is at that place, the
 *  core says. */
export async function openFile(ws: Workspace, path: string, line: number | null = null, anchor: string | null = null) {
  ws.dropPlaces();
  const ticket = ws.session.places.next();
  try {
    const target = await call(commands.fileTarget(path));
    if (!ticket.current) return;
    if (target.type === "Document") ws.openTab({ type: "ontology", doc: target.doc });
    else await ws.openFile(target.path, line, anchor);
  } catch (err) {
    if (ticket.current) ws.report(err);
  }
}

/** Where links lead in the newest revision, by address: hovering asks once. A link that leads nowhere in the project
 *  is an answer and kept; a failure is not, the next hover asks again. */
let resolved = new RevisionCache<HoverTarget | null>();

/** The popup a link `href` shows: an entity or ontology of the project; `null` for other links (their tooltip shows the
 *  address). Rejects when the core could not be asked. */
export function linkTarget(ws: Workspace, href: string): Promise<HoverTarget | null> {
  return resolved.fetch(href, ws.revision, () =>
    call(commands.followLink(href)).then((target): HoverTarget | null =>
      target.type === "Entity" ? { type: "entity", iri: target.iri } : target.type === "Document" ? { type: "doc", doc: target.doc } : null,
    ),
  );
}

/** Forgets where links lead, also for resolutions still coming: the project they were asked in left the window. */
export function forgetLinks() {
  resolved.invalidate();
  resolved = new RevisionCache<HoverTarget | null>();
}
