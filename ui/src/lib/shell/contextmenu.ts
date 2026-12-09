// App-owned context menus replace the native WebView menu on every window entry.

/** Suppresses the WebView's context menu in `target`. */
export function noBrowserMenu(target: Pick<Document, "addEventListener"> = document) {
  target.addEventListener("contextmenu", (event) => event.preventDefault());
}
