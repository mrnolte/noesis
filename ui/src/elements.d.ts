// What the browsers know of the elements and the types of Svelte do not.

import "svelte/elements";

declare module "svelte/elements" {
  interface AriaAttributes {
    "aria-description"?: string | undefined | null;
  }
}
