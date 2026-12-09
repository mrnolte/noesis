import "./lib/theme/tokens.css";
import "./lib/problems/squiggles.css";
import { mount } from "svelte";
import { noBrowserMenu } from "./lib/shell/contextmenu";
import { installTooltips } from "./lib/popup/tooltip";
import { reportErrors } from "./lib/shell/errors";
import App from "./App.svelte";

// Capture mounting failures in the native log.
reportErrors();

const target = document.getElementById("app");
if (target === null) {
  throw new Error("missing #app element");
}

noBrowserMenu();
installTooltips();

export default mount(App, { target });
