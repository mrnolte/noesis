// Display helpers for native recent-project records in welcome and project menus.

import { commands, type RecentProject } from "../api/bindings";

/** The folder or file name of a project path, Windows or Unix. */
export function projectName(path: string): string {
  return path.split(/[\\/]+/).filter((part) => part !== "").at(-1) ?? path;
}

/** The path of the entry of `recent` that names the same place as `place`, as the shell compares places (case,
 *  separators, links); `null` for none. */
export async function currentRecent(place: string | null, recent: RecentProject[]): Promise<string | null> {
  if (place === null || recent.length === 0) return null;
  const paths = recent.map((r) => r.path);
  const same = await commands.samePlaces(place, paths);
  return paths[same.indexOf(true)] ?? null;
}

/** Up to two letters for the avatar: the first of the first two words, else the first two letters. */
export function initials(name: string): string {
  const words = name
    .replace(/\.[^.]+$/, "")
    .replace(/([a-z])([A-Z])/g, "$1 $2")
    .split(/[\s._-]+/)
    .filter((w) => w !== "");
  const letters = words.length >= 2 ? words[0][0] + words[1][0] : (words[0] ?? name).slice(0, 2);
  return letters.toUpperCase();
}

/** The avatar colors; a name always gets the same one. */
const COLORS = ["#6a4fc4", "#3574f0", "#2f8f80", "#c2831b", "#ad3b45", "#38a14a", "#874b82"];

/** The color of the avatar of `name`. */
export function avatarColor(name: string): string {
  let hash = 0;
  for (const c of name) hash = (hash * 31 + c.charCodeAt(0)) >>> 0;
  return COLORS[hash % COLORS.length];
}

/** The projects whose name or path contains `query`, ignoring case, in their order. */
export function matching(projects: RecentProject[], query: string): RecentProject[] {
  const q = query.trim().toLowerCase();
  if (q === "") return projects;
  return projects.filter((p) => p.name.toLowerCase().includes(q) || p.path.toLowerCase().includes(q));
}

/** The first project that can open (its path is there); Enter in the search opens it. */
export function firstOpenable(projects: RecentProject[]): RecentProject | null {
  return projects.find((p) => !p.missing) ?? null;
}

/** When a project was opened, said simply: „5 Minutes Ago“, „Yesterday“, else the date. */
export function relativeTime(ms: number, now = Date.now()): string {
  const minutes = Math.floor((now - ms) / 60_000);
  if (minutes < 1) return "Just Now";
  if (minutes < 60) return minutes === 1 ? "1 Minute Ago" : `${minutes} Minutes Ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return hours === 1 ? "1 Hour Ago" : `${hours} Hours Ago`;
  const days = Math.floor(hours / 24);
  if (days < 2) return "Yesterday";
  if (days < 7) return `${days} Days Ago`;
  return new Date(ms).toLocaleDateString();
}
