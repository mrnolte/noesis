// How long ago something was, in the one wording every place uses.

import { region, t } from "./i18n/i18n.svelte";

const MINUTE = 60_000;

/** How long ago `ms` (since 1970) was: „Just Now“, „5 Minutes Ago“, „1 Hour Ago“, „Yesterday“, „3 Days Ago“; from
 *  a week on the date, as the language of the page writes it. Units count whole ones that have passed; a time ahead of `now` is „Just Now“. */
export function ago(ms: number, now = Date.now()): string {
  const minutes = Math.floor((now - ms) / MINUTE);
  if (minutes < 1) return t("time-now");
  if (minutes < 60) return t("time-minutes", { count: minutes });
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return t("time-hours", { count: hours });
  const days = Math.floor(hours / 24);
  if (days < 2) return t("time-yesterday");
  if (days < 7) return t("time-days", { count: days });
  return t("time-date", { date: new Date(ms).toLocaleDateString(region(), { dateStyle: "medium" }) });
}
