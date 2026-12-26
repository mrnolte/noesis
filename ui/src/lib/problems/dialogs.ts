// Workspace-owned quick-fix input and preview continuations, rendered by FixDialogs.

import type { InputKind, Message, QuickFixPreview } from "../api/bindings";

export type FixDialog =
  | {
      type: "preview";
      /** The title of the fix. */
      title: Message;
      preview: QuickFixPreview;
      /** Whether the fix does something else than when it was chosen. */
      changed: boolean;
      /** Whether the user applies the change shown: `false` or `null` for Cancel. */
      resolve: (accepted: boolean | null) => void;
    }
  | {
      type: "input";
      title: Message;
      /** The label of the field. */
      prompt: Message;
      kind: InputKind;
      initial: string;
      /** The text, or `null` for Cancel. Fails if the fix does not take the text; the question then stays open. */
      resolve: (text: string | null) => Promise<void>;
    };
