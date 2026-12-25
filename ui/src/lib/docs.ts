// The addresses of the documentation: its start page and the pages of rules and options. The tests of the website keep
// its pages where these look.

import { app } from "./actions/platform.svelte";

/** The website, once it is published; until then a release links to the repository only. */
const PUBLISHED: string | null = null;
/** What `just site` shows; a development build links to it. */
const PREVIEW = "http://127.0.0.1:4321/noesis/";
const REPOSITORY = "https://github.com/mrnolte/noesis";
/** The website a release links to; the tests say themselves whether there is one. */
export const website: { address: string | null } = { address: PUBLISHED };

/** The start page of the website; `null` while this build has none to link to. */
export const docsHome = (): string | null => (app.info.developer ? PREVIEW : website.address);

/** Where the documentation is: the website, else the repository. */
export const documentation = (): string => docsHome() ?? REPOSITORY;

/** The address below the start page for `name`, the ID of a rule or the key of an option. */
function place(before: string, name: string, after = ""): string | null {
  const home = docsHome();
  return home && `${home}${before}${name.replace(/[._]/g, "-")}${after}`;
}

/** The page of the rule `id`. */
export const rulePage = (id: string): string | null => place("problems/", id, "/");

/** The place of the option `key` on the page of the settings. */
export const optionPage = (key: string): string | null => place("reference/settings/#", key);
