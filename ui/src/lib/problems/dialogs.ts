// Workspace-owned quick-fix input and preview continuations, rendered by FixDialogs.

import type { InputKind, QuickFixPreview } from "../api/bindings";

export type FixDialog =
  | {
      type: "preview";
      /** The title of the fix. */
      title: string;
      preview: QuickFixPreview;
      /** Plans the fix again, for a preview that is stale. */
      refetch: () => Promise<QuickFixPreview>;
      /** The preview the user accepted (the newest one), or `null` for Cancel. */
      resolve: (accepted: QuickFixPreview | null) => void;
    }
  | {
      type: "input";
      title: string;
      /** The label of the field. */
      prompt: string;
      kind: InputKind;
      initial: string;
      /** The text, or `null` for Cancel. */
      resolve: (text: string | null) => void;
    };
