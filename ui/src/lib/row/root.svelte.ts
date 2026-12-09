// The folder of the open project, for showing paths inside it relative to it (popups have no workspace of their own).

export const projectRoot = $state({ root: null as string | null });

/** `path` relative to the project folder if it lies inside, else as it is (with `/`). */
export function shownPath(path: string, root: string | null = projectRoot.root): string {
  if (root === null) return path;
  const folder = root.replace(/\\/g, "/").replace(/\/+$/, "");
  const file = path.replace(/\\/g, "/");
  return file.startsWith(`${folder}/`) ? file.slice(folder.length + 1) : path;
}
