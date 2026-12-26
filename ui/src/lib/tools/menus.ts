// What the button "+" of an entity tree makes, and its tooltip.

import type { EntityKindDto } from "../api/bindings";
import { oneOf, t } from "../i18n/i18n.svelte";
import { hasBelow } from "../kinds";
import type { NewEntityContext } from "../shell/workspace.svelte";

/** An entity of a tree as the menu needs it. */
interface MenuEntity {
  iri: string;
  kind: EntityKindDto;
}

/** What „+“ in the head of an entity tree makes: below the focused entity if it
 *  is a class or property, another of its kind for an individual or datatype (kind fixed both times); without one
 *  `kind`, which the dialog lets the user change. */
export function newEntityContext(focused: (MenuEntity & { name: string }) | null, kind: EntityKindDto): NewEntityContext {
  if (focused === null) return { type: "any", kind };
  if (hasBelow(focused.kind)) return { type: "below", kind: focused.kind, parent: focused.iri, name: focused.name };
  return { type: "kind", kind: focused.kind };
}

/** The title of „+“ for `context`. */
export function newEntityTitle(context: NewEntityContext): string {
  if (context.type === "below") return t("kind-new-below-of", { kind: oneOf(context.kind), name: context.name });
  return t("kind-new", { kind: oneOf(context.kind) });
}
