import { afterEach, expect, it } from "vitest";
import { mountTest, cleanUp } from "../../test/helpers";
import { shownAt } from "../fixtures";
import OriginLine from "../row/OriginLine.svelte";
import { oneStopPerRow, partKey } from "./stops";

afterEach(() => cleanUp());

const catalog = shownAt("/p/catalog-v001.xml");
const origin = { text: "Catalog", reason: null, catalog, file: shownAt("/p/a.ttl") };

/** The line of where an ontology came from, as the row of a view. */
function line() {
  const row = document.createElement("div");
  row.dataset.focus = "origin";
  row.tabIndex = 0;
  document.body.append(row);
  mountTest(OriginLine, { target: row, props: { origin: origin, fileLink: false } });
  const opened: string[] = [];
  const menus: string[] = [];
  row.addEventListener("click", (event) => event.ctrlKey && opened.push((event.target as HTMLElement).dataset.file!));
  row.addEventListener("keydown", (event) => void partKey(event, (part) => menus.push(part.dataset.menu!)));
  const press = (key: string) => {
    const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
    document.activeElement!.dispatchEvent(event);
    return event.defaultPrevented;
  };
  return { row, opened, menus, press };
}

it("the_catalog_and_the_path_of_an_ontology_are_reached_and_opened", () => {
  const { row, opened, menus, press } = line();
  row.focus();
  expect(press("ArrowRight")).toBe(true);
  expect((document.activeElement as HTMLElement).dataset.menu).toBe("catalog");
  press("Enter");
  expect(opened).toEqual([catalog.path]);
  // The ontology's own file is already open: only its menu is left.
  press("ArrowRight");
  press("Enter");
  expect(menus).toEqual(["path"]);
  press("ArrowRight");
  const button = document.activeElement as HTMLElement;
  expect(button.tagName).toBe("BUTTON");
  // The browser presses it.
  expect(press("Enter")).toBe(false);
  press("ArrowRight");
  expect(document.activeElement).toBe(button);
  for (let i = 0; i < 3; i++) press("ArrowLeft");
  expect(document.activeElement).toBe(row);
});

it("from_what_a_click_left_the_focus_on_the_arrows_go_on_as_from_the_row", () => {
  const { row, press } = line();
  const inner = row.firstElementChild as HTMLElement;
  inner.tabIndex = -1;
  inner.focus();
  press("ArrowRight");
  expect((document.activeElement as HTMLElement).dataset.menu).toBe("catalog");
  inner.focus();
  press("ArrowLeft");
  expect(document.activeElement).toBe(row);
});

it("buttons_that_come_later_are_no_stops_unless_a_text_of_their_row_is_edited", async () => {
  const { row } = line();
  const stop = oneStopPerRow(document.body);
  const stops = () => [...row.querySelectorAll("button")].map((button) => button.tabIndex);
  expect(stops()).toEqual([-1]);
  row.append(document.createElement("button"));
  await Promise.resolve();
  expect(stops()).toEqual([-1, -1]);
  const field = document.createElement("span");
  field.setAttribute("contenteditable", "true");
  row.append(field);
  await Promise.resolve();
  expect(stops()).toEqual([0, 0]);
  field.remove();
  await Promise.resolve();
  expect(stops()).toEqual([-1, -1]);
  stop();
});
