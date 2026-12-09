import assert from "node:assert/strict";
import { test } from "node:test";
import { compareTyping, readTypingRun } from "./typing-ab.mjs";

const file = "pizza/pizza.omn";
function output(p95, failure = "") {
  return `| \`${file}\` | 47430 | 12.0 ms | ${p95} ms | 33.0 ms | 12.0 ms | 19.0 ms | 12.0 ms, 16.0 ms |\n${failure}`;
}

function sample(p95, bytes = 47430) {
  return new Map([[file, { bytes, p95 }]]);
}

test("an absolute budget failure still yields the measured time", () => {
  const failure = 'planning over 20 ms: ["pizza/pizza.omn: 21.9 ms"]\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 11 filtered out';
  assert.deepEqual(readTypingRun(output(21.9, failure), 100), sample(21.9));
});

test("a test panic or a missing measurement fails the comparison", () => {
  assert.throws(() => readTypingRun(output(21.9, "unexpected writer error"), 100));
  assert.throws(() => readTypingRun("no tests to run", 0));
  assert.throws(() => readTypingRun(output(11.9) + output(12.1), 0));
});

test("a fast pair clears a one-off slowdown and keeps the budget warning", () => {
  const [row] = compareTyping([sample(12.3), sample(12.2)], [sample(21.2), sample(12.3)]);
  assert.equal(row.regression, false);
  assert.equal(row.overBudget, true);
});

test("equal times over budget are warnings", () => {
  const [row] = compareTyping([sample(22.0), sample(23.0)], [sample(22.5), sample(23.1)]);
  assert.equal(row.regression, false);
  assert.equal(row.overBudget, true);
});

test("a slowdown in both pairs is a regression even below the budget", () => {
  const [row] = compareTyping([sample(12.2), sample(12.3)], [sample(15.0), sample(15.2)]);
  assert.equal(row.regression, true);
  assert.equal(row.overBudget, false);
});

test("the absolute regression margin includes exactly one millisecond", () => {
  const [row] = compareTyping([sample(7.2), sample(7.2)], [sample(8.2), sample(8.2)]);
  assert.equal(row.regression, true);
});

test("sub-millisecond differences and different fixture sizes are inconclusive", () => {
  assert.equal(compareTyping([sample(0.1), sample(0.1)], [sample(0.5), sample(0.6)])[0].regression, false);
  const [row] = compareTyping([sample(9, 500), sample(8, 500)], [sample(23), sample(22)]);
  assert.equal(row.regression, false);
  assert.equal(row.base, null);
  assert.equal(row.overBudget, true);
});

test("a run that drops a file fails the comparison", () => {
  assert.throws(() => compareTyping([sample(12), sample(12)], [sample(13), new Map()]));
});

test("equal-length files with different edit workloads are not compared", () => {
  const old = readTypingRun(output(10) + `\ntyping workload: ${file}\t0000000000000001`, 0);
  const current = readTypingRun(output(22) + `\ntyping workload: ${file}\t0000000000000002`, 0);
  const [row] = compareTyping([old, old], [current, current]);
  assert.equal(row.regression, false);
  assert.equal(row.overBudget, true);
});

test("without a baseline the absolute miss is still reported", () => {
  const [row] = compareTyping(null, [sample(22.0)]);
  assert.deepEqual(row, { file, base: null, current: [22.0], overBudget: true, regression: false });
});
