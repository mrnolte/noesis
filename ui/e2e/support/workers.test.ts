// @vitest-environment node
// The projects that drive the app or the browser run one file at a time, also when a run is told how many workers it may
// have: apps side by side take the focus and the cores from each other.

import { afterEach, expect, it } from "vitest";
import { createVitest } from "vitest/node";

const before = process.env.VITEST_MAX_WORKERS;
afterEach(() => {
  if (before === undefined) delete process.env.VITEST_MAX_WORKERS;
  else process.env.VITEST_MAX_WORKERS = before;
});

it("a_limit_of_workers_leaves_the_flows_and_scenes_one_file_at_a_time", async () => {
  process.env.VITEST_MAX_WORKERS = "4";
  const vitest = await createVitest("test", { watch: false, root: "." });
  try {
    const workers = new Map(vitest.projects.map((project) => [project.name, project.config.maxWorkers]));
    for (const name of ["flows", "scenes", "nightly-flows", "nightly-scenes"]) expect(workers.get(name), name).toBe(1);
    expect(workers.get("unit") ?? vitest.config.maxWorkers).toBe(4);
  } finally {
    await vitest.close();
  }
});
