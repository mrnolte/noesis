import "../lib/theme/tokens.css";
import { mount } from "svelte";
import { noBrowserMenu } from "../lib/shell/contextmenu";
import { installTooltips } from "../lib/popup/tooltip";
import { reportErrors } from "../lib/shell/errors";
import Welcome from "./Welcome.svelte";

// Capture mounting failures in the native log.
reportErrors();

const target = document.getElementById("app");
if (target === null) {
  throw new Error("missing #app element");
}

noBrowserMenu();
installTooltips();

export default mount(Welcome, { target });
