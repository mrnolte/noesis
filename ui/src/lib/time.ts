// How long ago something was, in the one wording every place uses.

const MINUTE = 60_000;

/** How long ago `ms` (since 1970) was: „Just Now“, „5 Minutes Ago“, „1 Hour Ago“, „Yesterday“, „3 Days Ago“; from
 *  a week on the date. Units count whole ones that have passed; a time ahead of `now` is „Just Now“. */
export function ago(ms: number, now = Date.now()): string {
  const minutes = Math.floor((now - ms) / MINUTE);
  if (minutes < 1) return "Just Now";
  if (minutes < 60) return minutes === 1 ? "1 Minute Ago" : `${minutes} Minutes Ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return hours === 1 ? "1 Hour Ago" : `${hours} Hours Ago`;
  const days = Math.floor(hours / 24);
  if (days < 2) return "Yesterday";
  if (days < 7) return `${days} Days Ago`;
  return new Date(ms).toLocaleDateString();
}
