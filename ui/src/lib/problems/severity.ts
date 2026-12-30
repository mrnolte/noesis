import { icons } from "../icons";
import type { Severity } from "../api/bindings";
import { oneOf, t } from "../i18n/i18n.svelte";

/** The name of `severity` in the language of the page, for a sign that shows it without a word. */
export const severityName = (severity: Severity): string => t("settings-rule-choice", { choice: oneOf(severity) });

/** The severity the sign of a notification of `kind` shows. */
export const severityOf = (kind: "info" | "warning" | "error"): Severity => (kind === "info" ? "Info" : kind === "error" ? "Error" : "Warning");

/** The severities, the most severe first. */
export const SEVERITIES: Severity[] = ["Error", "Warning", "WeakWarning", "Info"];

/** The sign of each severity, wherever problems are counted or listed. */
export const SEVERITY_ICON: Record<Severity, string> = { Error: icons.xCircle, Warning: icons.warning, WeakWarning: icons.warningCircle, Info: icons.info };
