// Whether the controls of a window can be seen and hit, whatever its size: the browser lays them out, so this only says
// something in the app.

type Browser = WebdriverIO.Browser;

/** What of the controls showing in the current window is cut off, covered or without size, in words, and which lists have
 *  content but no room to show it. A control a list with room scrolls out of view, whole or in part, is no mistake; with
 *  a dialog open only what is in it counts. */
export async function unusable(browser: Browser): Promise<string[]> {
  return browser.execute(() => {
    const CONTROLS = 'button, input, select, textarea, a[href], [role="button"], [role="tab"], [role="checkbox"], [role="radio"], [role="switch"], [role="treeitem"]';
    /** The least a list shows of its content: about one row. */
    const ROOM = 20;
    const dialogs = document.querySelectorAll('[role="dialog"]');
    const root: ParentNode = dialogs[dialogs.length - 1] ?? document;
    const problems: string[] = [];
    const nameOf = (element: Element) =>
      `${element.tagName.toLowerCase()} “${(element.getAttribute("aria-label") ?? element.getAttribute("title") ?? element.textContent ?? "").trim().slice(0, 50)}”`;

    for (const area of root.querySelectorAll<HTMLElement>("*")) {
      const { overflowX, overflowY } = getComputedStyle(area);
      const list = area.matches('[role="tree"], [role="listbox"], [role="grid"], [role="treegrid"]');
      if (!list && !/auto|scroll/.test(overflowX + overflowY)) continue;
      if (!area.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
      const { clientWidth, clientHeight, scrollWidth, scrollHeight } = area;
      if (clientHeight < ROOM && scrollHeight > clientHeight + 1) problems.push(`${nameOf(area)} has content but is only ${clientHeight} px high`);
      if (clientWidth < ROOM && scrollWidth > clientWidth + 1) problems.push(`${nameOf(area)} has content but is only ${clientWidth} px wide`);
    }

    for (const control of root.querySelectorAll<HTMLElement>(CONTROLS)) {
      if (!control.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
      // Shown only while the pointer is over its row, and not to be hit before.
      if (getComputedStyle(control).pointerEvents === "none") continue;
      const box = control.getBoundingClientRect();
      if (box.width === 0 || box.height === 0) {
        problems.push(`${nameOf(control)} has no size`);
        continue;
      }

      // What shows of it: `scrolled` within the lists around it, `cut` also within what does not scroll.
      const all = { left: box.left, top: box.top, right: box.right, bottom: box.bottom };
      const scrolled = { ...all };
      const within = (part: typeof all, edge: DOMRect, x: boolean, y: boolean) => {
        if (x) [part.left, part.right] = [Math.max(part.left, edge.left), Math.min(part.right, edge.right)];
        if (y) [part.top, part.bottom] = [Math.max(part.top, edge.top), Math.min(part.bottom, edge.bottom)];
      };
      const clips: [DOMRect, boolean, boolean][] = [];
      for (let around = control.parentElement; around !== null; around = around.parentElement) {
        const { overflowX, overflowY, position } = getComputedStyle(around);
        const edge = around.getBoundingClientRect();
        within(scrolled, edge, /auto|scroll/.test(overflowX), /auto|scroll/.test(overflowY));
        clips.push([edge, /hidden|clip/.test(overflowX), /hidden|clip/.test(overflowY)]);
        if (position === "fixed") break;
      }
      if (scrolled.right - scrolled.left < 1 || scrolled.bottom - scrolled.top < 1) continue;
      const cut = { ...scrolled };
      for (const [edge, x, y] of clips) within(cut, edge, x, y);
      within(cut, new DOMRect(0, 0, window.innerWidth, window.innerHeight), true, true);
      // Up to one pixel is rounding.
      const lost = Math.max(cut.left - scrolled.left, cut.top - scrolled.top, scrolled.right - cut.right, scrolled.bottom - cut.bottom);
      if (lost > 1) {
        problems.push(`${nameOf(control)} is cut off by ${Math.round(lost)} px`);
        continue;
      }
      const middle = { x: (cut.left + cut.right) / 2, y: (cut.top + cut.bottom) / 2 };
      const places = [{ x: cut.left + 3, y: middle.y }];
      // A row is as wide as its list, and its words are at its start: buttons may float over the rest.
      if (!control.matches('[role="treeitem"]')) places.push(middle, { x: cut.right - 3, y: middle.y });
      const over = places
        .map(({ x, y }) => document.elementFromPoint(x, y))
        // The scroll bar of a list lies over the edge of its rows.
        .find((hit) => hit !== null && !control.contains(hit) && !hit.contains(control) && !hit.matches(".ovs-thumb"));
      if (over) problems.push(`${nameOf(control)} is covered by ${nameOf(over)} .${[...over.classList].join(".")}`);
      // Its words do not fit: a field scrolls them, a button does not.
      if (control.matches("button, [role=button], a") && control.scrollWidth > control.clientWidth + 1 && getComputedStyle(control).overflowX !== "visible") {
        if (getComputedStyle(control).textOverflow !== "ellipsis") problems.push(`${nameOf(control)} cuts its words off`);
      }
    }
    return problems;
  });
}
