import { describe, expect, it, vi } from "vitest";
import { PAGE, TreeModel, type TreeSource } from "./tree.svelte";

/** The id under which a test hierarchy names its own top level. */
const TOP = "\u0001";

/** A hierarchy by id: A has B and C, L has C (two parents), X and Y are a cycle, N has many children. */
const KIDS: Record<string, string[]> = {
  top: ["A", "L", "N", "X"],
  A: ["B", "C"],
  L: ["C"],
  X: ["Y"],
  Y: ["X"],
  N: Array.from({ length: 450 }, (_, i) => `n${String(i).padStart(3, "0")}`),
};

/** The tree of `kids`; its top level is `kids[TOP]`, else `top` alone. */
function source(kids: Record<string, string[]> = KIDS): TreeSource<string> & { calls: string[] } {
  const calls: string[] = [];
  const top = kids[TOP] ?? ["top"];
  return {
    calls,
    children: async (node, offset, limit) => {
      if (node !== null) calls.push(`${node}@${offset}`);
      const all = node === null ? top : (kids[node] ?? []);
      return { nodes: all.slice(offset, offset + limit), total: all.length };
    },
    id: (node) => node,
    expandable: (node) => (kids[node] ?? []).length > 0,
    filter: async (text, limit) => {
      const all = Object.values(kids)
        .flat()
        .filter((id, i, list) => list.indexOf(id) === i && id.toLowerCase().includes(text.toLowerCase()));
      return { nodes: all.slice(0, limit), total: all.length };
    },
  };
}

function labels(tree: TreeModel<string>): string[] {
  return tree.rows.map((r) => `${"  ".repeat(r.depth)}${r.node ?? "…"}`);
}

async function open(tree: TreeModel<string>, ...path: string[]) {
  let parent: string | null = null;
  for (const id of path) {
    const key: string = parent === null ? id : `${parent}\u0000${id}`;
    const row = tree.rows.find((r) => r.key === key);
    if (!row) throw new Error(`no row ${key}`);
    await tree.expand(row);
    parent = key;
  }
}

describe("tool window tree", () => {
  it("expand_loads_children_once", async () => {
    const src = source();
    const tree = new TreeModel(src);
    await tree.load();
    await open(tree, "top", "A");
    expect(labels(tree)).toEqual(["top", "  A", "    B", "    C", "  L", "  N", "  X"]);
    tree.collapse(tree.rows[1].key);
    await open(tree, "top", "A");
    expect(src.calls).toEqual(["top@0", "A@0"]);
  });

  it("class_with_two_parents_shows_under_both", async () => {
    const tree = new TreeModel(source());
    await tree.load();
    await open(tree, "top", "A");
    await open(tree, "top", "L");
    const c = tree.rows.filter((r) => r.node === "C");
    expect(c.map((r) => r.parent)).toEqual(["top\u0000A", "top\u0000L"]);
    expect(new Set(c.map((r) => r.key)).size).toBe(2);
  });

  it("large_level_loads_by_page", async () => {
    const src = source();
    const tree = new TreeModel(src);
    await tree.load();
    await open(tree, "top", "N");
    const level = tree.rows.filter((r) => r.parent === "top\u0000N");
    expect(level).toHaveLength(450);
    expect(level.filter((r) => r.node === null)).toHaveLength(450 - PAGE);
    // Scrolling to the end fills the skeletons of the last page only.
    const end = tree.rows.findIndex((r) => r.node === "X");
    await tree.fill(end - 5, end);
    expect(src.calls).toEqual(["top@0", "N@0", `N@${2 * PAGE}`]);
    expect(tree.rows[end - 1].node).toBe("n449");
    expect(tree.rows.filter((r) => r.parent === "top\u0000N" && r.node === null)).toHaveLength(PAGE);
  });

  it("cycle_expands_each_node_once", async () => {
    const tree = new TreeModel(source());
    await tree.load();
    await open(tree, "top");
    await tree.expandAll("top\u0000X");
    // X opens, Y below it opens, the X below Y is the same node and stays closed.
    expect(labels(tree).slice(-3)).toEqual(["  X", "    Y", "      X"]);
    expect(tree.rows[tree.rows.length - 1].open).toBe(false);
  });

  it("expand_all_grows_linearly_with_the_rows_it_opens", async () => {
    /** The ids read to open `n` nodes of a binary tree, with the rows shown after each answer. */
    async function expandWork(n: number): Promise<number> {
      const kids: Record<string, string[]> = { top: ["b1"] };
      for (let i = 1; i <= n; i++) kids[`b${i}`] = [`b${2 * i}`, `b${2 * i + 1}`];
      const src = source(kids);
      const { id, children } = src;
      const tree = new TreeModel(src);
      let work = 0;
      src.id = (node) => {
        work++;
        return id(node);
      };
      src.children = async (node, offset, limit) => {
        void tree.rows;
        return children(node, offset, limit);
      };
      await tree.load();
      await tree.expandAll("top");
      expect(tree.rows.filter((r) => r.open)).toHaveLength(n + 1);
      return work;
    }
    const few = await expandWork(127);
    expect(await expandWork(4 * 127)).toBeLessThan(6 * few);
  });

  it("keeping_and_restoring_open_rows_grows_linearly_with_them", async () => {
    /** The ids read to keep the open rows of a binary tree of `n` nodes, and to open them again in a new one whose
     *  rows show after each answer. */
    async function work(n: number): Promise<{ kept: number; restored: number }> {
      const kids: Record<string, string[]> = { top: ["b1"] };
      for (let i = 1; i <= n; i++) kids[`b${i}`] = [`b${2 * i}`, `b${2 * i + 1}`];
      const src = source(kids);
      const { id, children } = src;
      let count = 0;
      src.id = (node) => {
        count++;
        return id(node);
      };
      const tree = new TreeModel(src);
      await tree.load();
      await tree.expandAll("top");
      count = 0;
      const snapshot = tree.snapshot();
      const kept = count;
      src.children = async (node, offset, limit) => {
        void tree.rows;
        return children(node, offset, limit);
      };
      const rebuilt = new TreeModel(src);
      src.children = async (node, offset, limit) => {
        void rebuilt.rows;
        return children(node, offset, limit);
      };
      await rebuilt.load();
      count = 0;
      await rebuilt.restore(snapshot.open, null, [], snapshot.places);
      expect(rebuilt.rows.map((r) => r.key)).toEqual(tree.rows.map((r) => r.key));
      expect(rebuilt.rows.filter((r) => r.open)).toHaveLength(n + 1);
      return { kept, restored: count };
    }
    const few = await work(127);
    const many = await work(4 * 127);
    expect(many.kept).toBeLessThan(6 * few.kept);
    expect(many.restored).toBeLessThan(6 * few.restored);
  });

  it("keeping_open_rows_of_one_long_level_reads_it_once", async () => {
    const top = Array.from({ length: PAGE }, (_, i) => `t${i}`);
    const src = source({ [TOP]: top, ...Object.fromEntries(top.map((id) => [id, [`below ${id}`]])) });
    const tree = new TreeModel(src);
    await tree.load();
    for (const row of [...tree.rows]) await tree.expand(row);
    const { id } = src;
    let count = 0;
    src.id = (node) => {
      count++;
      return id(node);
    };
    const kept = tree.snapshot();
    expect(kept.places?.t150).toBe(150);
    expect(count).toBeLessThanOrEqual(2 * PAGE);
  });

  it("a_filter_match_does_not_expand", async () => {
    const src = source();
    const tree = new TreeModel(src);
    await tree.load();
    await tree.filter("A");
    await tree.expandAll(tree.rows[0].key);
    expect(src.calls).toEqual([]);
  });

  it("collapsing_the_row_stops_expand_all_below_it", async () => {
    const src = source({ top: ["A"], A: ["B"], B: ["C"], C: ["D"] });
    const { children } = src;
    const tree = new TreeModel(src);
    await tree.load();
    src.children = async (node, offset, limit) => {
      if (node === "A") tree.collapse("top");
      return children(node, offset, limit);
    };
    await tree.expandAll("top");
    expect(src.calls).toEqual(["top@0", "A@0"]);
  });

  it("reload_keeps_open_nodes", async () => {
    const kids = { ...KIDS, A: ["B", "C"] };
    const tree = new TreeModel(source(kids));
    await tree.load();
    await open(tree, "top", "A");
    kids.A = ["B", "C", "D"];
    await tree.refresh();
    expect(labels(tree).slice(0, 5)).toEqual(["top", "  A", "    B", "    C", "    D"]);
  });

  it("an_open_node_that_was_gone_has_its_children_again", async () => {
    const kids = { ...KIDS };
    const tree = new TreeModel(source(kids));
    await tree.load();
    await open(tree, "top", "A");
    kids.top = ["L", "N", "X"];
    await tree.refresh();
    expect(labels(tree)).toEqual(["top", "  L", "  N", "  X"]);
    kids.top = KIDS.top;
    await tree.refresh();
    expect(labels(tree).slice(0, 5)).toEqual(["top", "  A", "    B", "    C", "  L"]);
  });

  it("a_node_opened_during_a_reload_keeps_its_children", async () => {
    const src = source();
    const children = src.children;
    const tree = new TreeModel(src);
    await tree.load();
    await open(tree, "top");
    let release: () => void = () => {};
    const slow = new Promise<void>((resolve) => (release = resolve));
    src.children = async (node, offset, limit) => {
      if (node === "top") await slow;
      return children(node, offset, limit);
    };
    const reload = tree.refresh();
    await open(tree, "top", "A");
    release();
    await reload;
    expect(labels(tree)).toEqual(["top", "  A", "    B", "    C", "  L", "  N", "  X"]);
  });

  /** What a refresh looks at with `kids` all open: the ids it reads and the paths it takes apart. */
  async function refreshWork(kids: Record<string, string[]>): Promise<number> {
    const src = source(kids);
    const id = src.id;
    const tree = new TreeModel(src);
    await tree.load();
    await tree.expandAll("top");
    expect(tree.rows.filter((r) => r.open)).toHaveLength(Object.keys(kids).length);
    let work = 0;
    src.id = (node) => {
      work++;
      return id(node);
    };
    const split = vi.spyOn(String.prototype, "split");
    try {
      await tree.refresh();
      work += split.mock.calls.length;
    } finally {
      split.mockRestore();
    }
    return work;
  }

  it("a_refresh_grows_linearly_with_the_open_rows", async () => {
    /** `open` nodes with children, four below each. */
    const branching = (open: number) =>
      Object.fromEntries(Array.from({ length: open }, (_, i) => [i === 0 ? "top" : `n${i}`, [1, 2, 3, 4].map((k) => `n${4 * i + k}`)]));
    /** `open` nodes with a child each, all below one node. */
    const flat = (open: number) => {
      const nodes = Array.from({ length: open }, (_, i) => `n${i}`);
      return { top: nodes, ...Object.fromEntries(nodes.map((n) => [n, [`${n}x`]])) };
    };
    // Four times the rows are about four times the work, not sixteen times.
    expect((await refreshWork(branching(400))) / (await refreshWork(branching(100)))).toBeLessThan(6);
    expect((await refreshWork(flat(400))) / (await refreshWork(flat(100)))).toBeLessThan(6);
  });

  it("an_open_folder_that_comes_back_shows_its_files", async () => {
    for (const between of ["nothing", "a full refresh"]) {
      const kids: Record<string, string[]> = { top: ["docs", "x"], docs: ["a"] };
      const tree = new TreeModel(source(kids));
      const changed = () => tree.refreshLevels((n) => n === "top" || n === "docs");
      await tree.load();
      await open(tree, "top", "docs");
      kids.top = ["x"];
      delete kids.docs;
      await changed();
      expect(labels(tree), between).toEqual(["top", "  x"]);
      if (between !== "nothing") await tree.refresh();
      kids.top = ["docs", "x"];
      kids.docs = ["b", "c"];
      await changed();
      expect(labels(tree), between).toEqual(["top", "  docs", "    b", "    c", "  x"]);
    }
  });

  it("an_open_row_that_comes_with_a_later_page_shows_its_children", async () => {
    const many = Array.from({ length: PAGE + 50 }, (_, i) => `n${i}`);
    const kids: Record<string, string[]> = { top: many, n0: ["deep"] };
    const tree = new TreeModel(source(kids));
    await tree.load();
    await open(tree, "top", "n0");
    // It moves to the page that is not loaded, then that page comes into sight.
    kids.top = [...many.slice(1), "n0"];
    await tree.refresh();
    expect(labels(tree)).not.toContain("    deep");
    await tree.fill(0, tree.rows.length);
    expect(labels(tree).slice(-2)).toEqual(["  n0", "    deep"]);
  });

  it("a_node_that_moved_over_a_page_border_shows_once", async () => {
    const many = Array.from({ length: PAGE + 50 }, (_, i) => `n${i}`);
    const swapped = [...many];
    [swapped[PAGE - 1], swapped[PAGE]] = [swapped[PAGE], swapped[PAGE - 1]];
    const unique = (tree: TreeModel<string>) => {
      const keys = tree.rows.map((r) => r.key);
      expect(new Set(keys).size).toBe(keys.length);
    };
    const kids: Record<string, string[]> = { top: many };
    const src = source(kids);
    const tree = new TreeModel(src);
    await tree.load();
    await open(tree, "top");
    kids.top = swapped;
    await tree.fill(PAGE, tree.rows.length);
    unique(tree);
    expect(tree.rows).toHaveLength(1 + many.length);
    expect(tree.rows[1 + PAGE].node).toBe(many[PAGE - 1]);
    expect(tree.rows[PAGE].node).toBeNull();
    // The refresh that follows the change fills the place left.
    await tree.refresh();
    expect(tree.rows.slice(1).map((r) => r.node)).toEqual(swapped);
    // The hierarchy changes between the answers for the pages of one refresh.
    const children = src.children;
    src.children = (node, offset, limit) => {
      if (offset === PAGE) kids.top = many;
      return children(node, offset, limit);
    };
    await tree.refresh();
    unique(tree);
  });

  it("filter_shows_flat_matches", async () => {
    const tree = new TreeModel(source());
    await tree.load();
    await tree.filter("n44");
    expect(tree.filtered?.total).toBe(10);
    expect(tree.rows.every((r) => r.depth === 0 && !r.expandable)).toBe(true);
    expect(tree.rows[0].node).toBe("n440");
    await tree.filter("");
    expect(labels(tree)).toEqual(["top"]);
  });

  it("older_filter_answer_is_dropped", async () => {
    const src = source();
    let release: () => void = () => {};
    const slow = new Promise<void>((resolve) => (release = resolve));
    const filter = vi.fn(async (text: string, limit: number) => {
      if (text === "slow") await slow;
      return { nodes: [text], total: 1 } satisfies { nodes: string[]; total: number };
      void limit;
    });
    const tree = new TreeModel({ ...src, filter });
    const first = tree.filter("slow");
    await tree.filter("fast");
    release();
    await first;
    expect(tree.filtered?.text).toBe("fast");
  });
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

/** A source whose answers for `node` come from `answer`, the others from `KIDS`. */
function answering(node: string, answer: (offset: number) => Promise<{ nodes: string[]; total: number }>): TreeSource<string> {
  const plain = source();
  return { ...plain, children: (n, offset, limit) => (n === node ? answer(offset) : plain.children(n, offset, limit)) };
}

describe("pages that come late or not at all", () => {
  it("a_page_that_could_not_load_loads_again_when_its_row_opens_again", async () => {
    let calls = 0;
    const tree = new TreeModel(
      answering("A", async () => {
        calls++;
        if (calls === 1) throw new Error("temporary");
        return { nodes: ["B"], total: 1 };
      }),
    );
    await tree.load();
    await open(tree, "top");
    const a = tree.rows.find((r) => r.node === "A");
    if (!a) throw new Error("no A");
    await tree.expand(a);
    expect(tree.rows.some((r) => r.parent === "top\u0000A" && r.failed)).toBe(true);
    tree.collapse(a.key);
    await open(tree, "top", "A");
    expect(calls).toBe(2);
    expect(labels(tree)).toContain("    B");
  });

  it("a_page_that_could_not_load_offers_to_try_again", async () => {
    let calls = 0;
    const tree = new TreeModel(
      answering("A", async () => {
        calls++;
        if (calls === 1) throw new Error("temporary");
        return { nodes: ["B"], total: 1 };
      }),
    );
    await tree.load();
    await open(tree, "top");
    await tree.expand(tree.rows[1]).catch(() => {});
    const failed = tree.rows.find((r) => r.failed);
    if (!failed) throw new Error("no failed row");
    // Scrolling over it does not ask again by itself.
    await tree.fill(0, tree.rows.length);
    expect(calls).toBe(1);
    await tree.retry(failed);
    expect(labels(tree)).toContain("    B");
  });

  it("an_older_page_answer_does_not_undo_a_refresh", async () => {
    const old = deferred<{ nodes: string[]; total: number }>();
    let calls = 0;
    const tree = new TreeModel(answering("A", () => (++calls === 1 ? old.promise : Promise.resolve({ nodes: ["new"], total: 1 }))));
    await tree.load();
    await open(tree, "top");
    const opening = tree.expand(tree.rows[1]);
    await tree.refresh();
    expect(labels(tree)).toContain("    new");
    old.resolve({ nodes: ["old"], total: 1 });
    await opening;
    expect(labels(tree)).toContain("    new");
    expect(labels(tree)).not.toContain("    old");
  });

  it("the_newer_refresh_of_a_level_wins_whichever_answers_first", async () => {
    const old = deferred<{ nodes: string[]; total: number }>();
    let calls = 0;
    const tree = new TreeModel(
      answering("A", () => {
        calls++;
        if (calls === 2) return old.promise;
        return Promise.resolve({ nodes: [calls === 1 ? "initial" : "new"], total: 1 });
      }),
    );
    await tree.load();
    await open(tree, "top", "A");
    const first = tree.refreshLevels((n) => n === "A");
    await tree.refreshLevels((n) => n === "A");
    expect(labels(tree)).toContain("    new");
    old.resolve({ nodes: ["old"], total: 1 });
    await first;
    expect(labels(tree)).toContain("    new");
    expect(labels(tree)).not.toContain("    old");
  });

  it("a_refresh_of_a_level_during_a_full_one_keeps_its_newer_answer", async () => {
    const rest = deferred<{ nodes: string[]; total: number }>();
    let child = "first";
    let slow = false;
    const plain = source();
    const tree = new TreeModel<string>({
      ...plain,
      children: async (node, offset, limit) => {
        if (node === "A") return { nodes: [child], total: 1 };
        return node === "L" && slow ? rest.promise : plain.children(node, offset, limit);
      },
    });
    await tree.load();
    await open(tree, "top", "A");
    await open(tree, "top", "L");
    slow = true;
    const full = tree.refresh();
    // The full refresh has the answer for A and waits for L.
    await new Promise((resolve) => setTimeout(resolve));
    child = "newer";
    await tree.refreshLevels((n) => n === "A");
    rest.resolve({ nodes: ["C"], total: 1 });
    await full;
    expect(labels(tree)).toContain("    newer");
    expect(labels(tree)).not.toContain("    first");
  });

  it("a_row_revealed_during_a_refresh_stays_selected", async () => {
    const late = "top\u0000N\u0000n420";
    // The refresh waits for a node before or after the one revealed; the page of the row comes while it
    // does or after that.
    for (const slow of ["A", "X"]) {
      for (const after of [false, true]) {
        const gate = deferred<void>();
        const page = deferred<void>();
        let during = false;
        const plain = source();
        const tree = new TreeModel<string>({
          ...plain,
          children: async (node, offset, limit) => {
            if (during && node === slow) await gate.promise;
            else if (during && after && node === "N" && offset > 0) await page.promise;
            return plain.children(node, offset, limit);
          },
        });
        await tree.load();
        await open(tree, "top", "A");
        await open(tree, "top", "N");
        await open(tree, "top", "X");
        during = true;
        const full = tree.refresh();
        await new Promise((resolve) => setTimeout(resolve));
        const revealing = tree.revealPlaces(["top", "N", "n420"], [0, 2, 420]);
        if (!after) await revealing;
        gate.resolve();
        await new Promise((resolve) => setTimeout(resolve));
        page.resolve();
        await full;
        expect(await revealing, `${slow} ${after}`).toBe(late);
        expect(tree.selected, `${slow} ${after}`).toBe(late);
        expect(tree.selectedRows().map((r) => r.node), `${slow} ${after}`).toEqual(["n420"]);
      }
    }
  });

  it("a_row_revealed_during_a_refresh_is_found_if_its_answer_comes_last", async () => {
    const page = deferred<void>();
    let during = false;
    let asked = 0;
    const plain = source();
    const tree = new TreeModel<string>({
      ...plain,
      children: async (node, offset, limit) => {
        // Only the first request, for the row revealed, is late; the refresh gets its own answer.
        if (during && node === "N" && offset > 0 && ++asked === 1) await page.promise;
        return plain.children(node, offset, limit);
      },
    });
    await tree.load();
    await open(tree, "top", "N");
    during = true;
    const full = tree.refresh();
    const revealing = tree.revealPlaces(["top", "N", "n420"], [0, 2, 420]);
    await full;
    page.resolve();
    expect(await revealing).toBe("top\u0000N\u0000n420");
  });

  it("a_page_asked_after_a_refresh_of_its_level_began_comes_into_it", async () => {
    const page = deferred<void>();
    let during = false;
    const plain = source();
    const tree = new TreeModel<string>({
      ...plain,
      children: async (node, offset, limit) => {
        if (during && node === "N" && offset === 0) await page.promise;
        return plain.children(node, offset, limit);
      },
    });
    await tree.load();
    await open(tree, "top", "N");
    during = true;
    const level = tree.refreshLevels((n) => n === "N");
    expect(await tree.revealPlaces(["top", "N", "n420"], [0, 2, 420])).toBe("top\u0000N\u0000n420");
    page.resolve();
    await level;
    expect(tree.selectedRows().map((r) => r.node)).toEqual(["n420"]);
  });

  it("a_row_whose_first_page_a_refresh_overtook_shows_its_children", async () => {
    const child = deferred<{ nodes: string[]; total: number }>();
    const top = deferred<void>();
    let calls = 0;
    let during = false;
    const plain = source();
    const tree = new TreeModel<string>({
      ...plain,
      children: async (node, offset, limit) => {
        if (node === null && during) await top.promise;
        if (node === "A" && ++calls === 1) return child.promise;
        return plain.children(node, offset, limit);
      },
    });
    await tree.load();
    await open(tree, "top");
    const opening = tree.expand(tree.rows[1]);
    during = true;
    const full = tree.refresh();
    child.resolve({ nodes: ["old"], total: 1 });
    await opening;
    top.resolve();
    await full;
    expect(labels(tree).slice(0, 4)).toEqual(["top", "  A", "    B", "    C"]);
  });

  it("a_top_level_longer_than_a_page_loads_by_page", async () => {
    const many = Array.from({ length: PAGE + 50 }, (_, i) => `t${String(i).padStart(3, "0")}`);
    const tree = new TreeModel(source({ ...KIDS, [TOP]: many }));
    await tree.load();
    expect(tree.rows).toHaveLength(PAGE + 50);
    expect(tree.rows[PAGE].node).toBeNull();
    await tree.fill(PAGE, PAGE + 1);
    expect(tree.rows[PAGE + 49].node).toBe(many[PAGE + 49]);
  });
});

describe("a page that cannot load stops nothing else", () => {
  it("a_row_selected_while_it_loads_stays_selected_in_its_place", async () => {
    const top = Array.from({ length: PAGE + 50 }, (_, i) => `t${i}`);
    const tree = new TreeModel(source({ [TOP]: top, t0: top.map((id) => `below ${id}`) }));
    await tree.load();
    await open(tree, "t0");
    // The last row of the inner and of the top level, both not loaded yet.
    for (const [at, id] of [[PAGE + 50, `below t${PAGE + 49}`], [tree.rows.length - 1, `t${PAGE + 49}`]] as const) {
      const row = tree.rows[at];
      expect(row.node).toBeNull();
      tree.selected = row.key;
      tree.selection.only(row.key);
      await tree.fill(at, at + 1);
      expect(tree.nodeOf(tree.selected ?? "")).toBe(id);
      expect(tree.rows[at].key).toBe(tree.selected);
      expect(tree.selection.keys).toEqual([tree.selected]);
      expect([tree.selection.anchor, tree.selection.focus]).toEqual([tree.selected, tree.selected]);
    }
  });

  it("restoring_goes_on_past_a_page_that_could_not_load", async () => {
    const plain = new TreeModel(source());
    await plain.load();
    await open(plain, "top", "A");
    await open(plain, "top", "L");
    plain.press("top\u0000L\u0000C", { ctrl: false, shift: false });
    const kept = plain.snapshot();
    const rebuilt = new TreeModel(
      answering("A", async () => {
        throw new Error("gone");
      }),
    );
    await rebuilt.load();
    await rebuilt.restore(kept.open, kept.selected, kept.selection, kept.places);
    expect(rebuilt.isOpen("top\u0000L")).toBe(true);
    expect(rebuilt.selected).toBe("top\u0000L\u0000C");
  });

  it("a_refresh_keeps_the_rest_when_one_level_cannot_load", async () => {
    let failing = false;
    const tree = new TreeModel(
      answering("A", async () => {
        if (failing) throw new Error("gone");
        return { nodes: ["B"], total: 1 };
      }),
    );
    await tree.load();
    await open(tree, "top", "A");
    await open(tree, "top", "L");
    failing = true;
    await tree.refresh();
    expect(tree.rows.some((r) => r.parent === "top\u0000A" && r.failed)).toBe(true);
    expect(labels(tree)).toContain("    C");
  });

  it("revealing_waits_for_a_page_still_coming", async () => {
    const late = deferred<{ nodes: string[]; total: number }>();
    const tree = new TreeModel(answering("A", () => late.promise));
    await tree.load();
    await open(tree, "top");
    const opening = tree.expand(tree.rows[1]);
    const revealing = tree.revealPlaces(["top", "A", "B"], [0, 0, 0]);
    late.resolve({ nodes: ["B", "C"], total: 2 });
    await opening;
    expect(await revealing).toBe("top\u0000A\u0000B");
  });
});

describe("rows on later pages", () => {
  it("a_rebuilt_tree_opens_and_selects_rows_on_later_pages_again", async () => {
    const src = source();
    const tree = new TreeModel(src);
    await tree.load();
    await open(tree, "top", "N");
    await tree.fill(0, tree.rows.length);
    const late = "top\u0000N\u0000n420";
    tree.press(late, { ctrl: false, shift: false });
    const kept = tree.snapshot();
    const rebuilt = new TreeModel(src);
    await rebuilt.load();
    await rebuilt.restore(kept.open, kept.selected, kept.selection, kept.places);
    expect(rebuilt.selected).toBe(late);
    expect(rebuilt.selectedRows().map((r) => r.node)).toEqual(["n420"]);
  });

  it("revealing_a_row_on_a_later_page_loads_its_page", async () => {
    const tree = new TreeModel(source());
    await tree.load();
    expect(await tree.revealPlaces(["top", "N", "n420"], [0, 2, 420])).toBe("top\u0000N\u0000n420");
    expect(tree.selectedRows().map((r) => r.node)).toEqual(["n420"]);
  });

  it("expand_all_opens_rows_on_later_pages", async () => {
    const kids = { top: ["N"], N: Array.from({ length: PAGE + 5 }, (_, i) => `n${i}`), [`n${PAGE + 2}`]: ["deep"] };
    const tree = new TreeModel(source(kids));
    await tree.load();
    await tree.expandAll("top");
    expect(labels(tree)).toContain("      deep");
  });
});

describe("selection of rows that show", () => {
  it("rows_folded_away_leave_the_selection_and_the_focus_goes_up", async () => {
    const tree = new TreeModel(source());
    await tree.load();
    await open(tree, "top", "A");
    tree.press("top\u0000A\u0000B", { ctrl: false, shift: false });
    tree.press("top\u0000L", { ctrl: true, shift: false });
    tree.selected = "top\u0000A\u0000B";
    tree.collapse("top\u0000A");
    expect(tree.selection.keys).toEqual(["top\u0000L"]);
    expect(tree.selected).toBe("top\u0000A");
    await open(tree, "top", "A");
    expect(tree.selection.has("top\u0000A\u0000B")).toBe(false);
  });

  it("folding_away_the_only_selected_row_selects_the_one_above", async () => {
    const tree = new TreeModel(source());
    await tree.load();
    await open(tree, "top", "A");
    tree.press("top\u0000A\u0000B", { ctrl: false, shift: false });
    tree.collapse("top\u0000A");
    expect(tree.selected).toBe("top\u0000A");
    expect(tree.selection.keys).toEqual(["top\u0000A"]);
    // Nothing was selected: only the keyboard goes up.
    await open(tree, "top", "A");
    tree.press("top\u0000A\u0000B", { ctrl: true, shift: false });
    tree.press("top\u0000A", { ctrl: true, shift: false });
    tree.press("top\u0000A\u0000B", { ctrl: true, shift: false });
    expect(tree.selection.keys).toEqual([]);
    tree.collapse("top\u0000A");
    expect(tree.selected).toBe("top\u0000A");
    expect(tree.selection.keys).toEqual([]);
  });

  it("a_selected_row_that_is_gone_leaves_only_the_focus_to_the_one_above", async () => {
    const kids: Record<string, string[]> = { ...KIDS, A: ["B", "C"] };
    const tree = new TreeModel(source(kids));
    await tree.load();
    await open(tree, "top", "A");
    tree.press("top\u0000A\u0000B", { ctrl: false, shift: false });
    kids.A = ["C"];
    await tree.refresh();
    expect(tree.selected).toBe("top\u0000A");
    expect(tree.selection.keys).toEqual([]);
    // Undone: it is not selected again, and nothing else is.
    kids.A = ["B", "C"];
    await tree.refresh();
    expect(tree.selection.keys).toEqual([]);
  });

  it("a_selected_match_stays_selected_when_the_matches_change_order", async () => {
    let matches = ["A", "B"];
    const tree = new TreeModel({ ...source(), filter: async () => ({ nodes: matches, total: matches.length }) });
    await tree.load();
    await tree.filter("term");
    tree.press(tree.rows[0].key, { ctrl: false, shift: false });
    matches = ["B", "A"];
    await tree.filter("term");
    expect(tree.selectedRows().map((r) => r.node)).toEqual(["A"]);
  });

  it("revealing_clears_the_filter_in_the_way", async () => {
    const tree = new TreeModel(source());
    await tree.load();
    await tree.filter("n00");
    expect(tree.filtered).not.toBeNull();
    await tree.revealPlaces(["top", "A", "B"], [0, 0, 0]);
    expect(tree.filtered).toBeNull();
    expect(tree.selected).toBe("top\u0000A\u0000B");
  });
});
