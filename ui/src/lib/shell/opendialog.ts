// The words the native open dialog shows, in the language of the page.

import type { OpenDialogWords } from "../api/bindings";
import { t } from "../i18n/i18n.svelte";

/** The words of an open dialog titled `title`. */
export function openDialogWords(title: string): OpenDialogWords {
  return {
    title,
    ontologies: t("open-dialog-ontologies"),
    all_files: t("open-dialog-all-files"),
    open: t("action-open"),
    cancel: t("button-cancel"),
    select_folder: t("open-dialog-select-folder"),
  };
}
