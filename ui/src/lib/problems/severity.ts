import type { Severity } from "../api/bindings";
import { oneOf, t } from "../i18n/i18n.svelte";

/** The name of `severity` in the language of the page, for a sign that shows it without a word. */
export const severityName = (severity: Severity): string => t("settings-rule-choice", { choice: oneOf(severity) });

/** The severity the sign of a notification of `kind` shows. */
export const severityOf = (kind: "info" | "warning" | "error"): Severity => (kind === "info" ? "Info" : kind === "error" ? "Error" : "Warning");
