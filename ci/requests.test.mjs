// Answers to asynchronous requests in the UI count by the tickets of `ui/src/lib/async/requests.ts`, not by counters
// each owner keeps by hand: a counter of its own forgets the end of its owner or a failure path sooner or later.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = join(fileURLToPath(import.meta.url), "..", "..");
const sources = join(root, "ui", "src");
/** The tickets themselves count, and only they. */
const OWN = join("lib", "async", "requests.ts");

/** A pre-incremented counter kept as the ticket of a request, or a counter named as one being moved on. Counters for
 *  other things (ids, sizes) are free. */
const HAND_TICKETS = [
  /\b(?:const|let)\s+(?:ticket|seq|n|asked|token|request|gen|generation|mine|turn)\s*=\s*\+\+[\w.]+\s*;/,
  /\+\+\s*(?:this\.)?(?:asked|asking|askNo|generation|gen|seq|turn)\b/,
  /\b(?:this\.)?(?:asked|asking|askNo|generation|gen|seq|turn)\s*\+\+/,
];

function* files(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) yield* files(path);
    else if (/\.(ts|svelte)$/.test(entry.name) && !/\.(test|scene)\.ts$/.test(entry.name)) yield path;
  }
}

/** The lines of `text` that keep a request counter by hand. */
function handTickets(text) {
  return text
    .split("\n")
    .map((line, i) => ({ line: i + 1, text: line.trim() }))
    .filter(({ text }) => HAND_TICKETS.some((pattern) => pattern.test(text)));
}

test("hand_kept_request_counters_are_found", () => {
  assert.equal(handTickets("const ticket = ++asking;").length, 1);
  assert.equal(handTickets("  const n = ++this.latest;").length, 1);
  assert.equal(handTickets("const seq = ++asked;").length, 1);
  assert.equal(handTickets("return ++this.turn;").length, 1);
  assert.equal(handTickets("this.asked++;\n++generation;").length, 2);
  assert.equal(handTickets("const ticket = loads.next();\nif (ticket.current) x = y;").length, 0);
  // Comparing what was asked by identity is no counter.
  assert.equal(handTickets("if (dialog === asked) ws.report(err);").length, 0);
  assert.equal(handTickets("for (let i = 0; i < n; i++) total++;").length, 0);
  assert.equal(handTickets("const id = ++nextId;").length, 0);
});

test("the_ui_keeps_no_request_counter_by_hand", () => {
  const found = [];
  for (const path of files(sources)) {
    const name = relative(sources, path);
    if (name === OWN) continue;
    for (const hit of handTickets(readFileSync(path, "utf8"))) found.push(`${name.replaceAll("\\", "/")}:${hit.line}: ${hit.text}`);
  }
  assert.deepEqual(found, []);
});
