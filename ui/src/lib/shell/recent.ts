// Display helpers for native recent-project records in welcome and project menus.

import { commands, type RecentProject } from "../api/bindings";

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

/** The avatar colors; a name always gets the same one. The bright ones take dark letters. */
const COLORS = [
  { ground: "#6a4fc4", letter: "--badge-letter" },
  { ground: "#2e6fef", letter: "--badge-letter" },
  { ground: "#2f8f80", letter: "--badge-letter-dark" },
  { ground: "#c2831b", letter: "--badge-letter-dark" },
  { ground: "#ad3b45", letter: "--badge-letter" },
  { ground: "#38a14a", letter: "--badge-letter-dark" },
  { ground: "#874b82", letter: "--badge-letter" },
];

/** The color of the avatar of `name`, and the token of the letters on it. */
export function avatarColor(name: string): { ground: string; letter: string } {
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
