import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { CoreEventKind, StreamState, TaskStatusDto, UiError } from "./bindings";
import { EventStream } from "./stream";

const status = (id: number) => ({ id, title: `Task ${id}` }) as unknown as TaskStatusDto;
const state = (seq: number, ...tasks: number[]): StreamState => ({ seq, tasks: { revision: 0, tasks: tasks.map(status) }, followed: null });
const finished = (id: number) => ({ type: "TaskProgress", payload: { type: "Finished", id } }) as unknown as CoreEventKind;
const renamed = (name: string): CoreEventKind => ({ type: "ProjectRenamed", payload: { name } });

/** The stream under test with what it handed on. */
function harness() {
  const heard: CoreEventKind[] = [];
  const states: { state: StreamState | null; resync: boolean }[] = [];
  const stream = new EventStream({
    event: (event) => heard.push(event),
    state: (state, resync) => states.push({ state, resync }),
  });
  return { stream, heard, states };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("event stream", () => {
  let answers: (StreamState | Error)[];
  let logged: UiError[];

  beforeEach(() => {
    mockWindows("main");
    answers = [];
    logged = [];
    mockIPC(
      (cmd, args) => {
        if (cmd === "stream_state") {
          const answer = answers.shift() ?? state(0);
          if (answer instanceof Error) throw answer;
          return answer;
        }
        if (cmd === "log_ui_error") logged.push((args as { error: UiError }).error);
        return null;
      },
      { shouldMockEvents: true },
    );
  });

  afterEach(() => clearMocks());

  test("listens before it asks where the stream stands", async () => {
    // An event sent while the state is asked for reaches the stream only if it listens already.
    mockIPC(
      async (cmd) => {
        if (cmd !== "stream_state") return null;
        await emit("core-event", { seq: 1, event: renamed("meanwhile") });
        return state(0);
      },
      { shouldMockEvents: true },
    );
    const { stream, heard } = harness();
    await stream.start();
    expect(heard).toEqual([renamed("meanwhile")]);
    stream.stop();
  });

  test("a gap preserves a received settings undo token exactly once", async () => {
    answers.push(state(0), state(2));
    const { stream, heard } = harness();
    const from = { path: "/p/a.ttl", relative: "a.ttl" };
    const to = { path: "/p/b.ttl", relative: "b.ttl" };
    const event: CoreEventKind = { type: "EntriesFollowed", payload: { id: 7, token: 7, moves: [{ from, to }], error: null } };
    await stream.start();
    // Event 1 was lost. The task snapshot at 2 has no record of the undo token.
    await emit("core-event", { seq: 2, event });
    await settle();
    await emit("core-event", { seq: 2, event });
    stream.stop();
    expect(heard).toEqual([event]);
  });

  test("notices received in a gap reach the window once, also in a later gap", async () => {
    const asked: ((state: StreamState) => void)[] = [];
    mockIPC((cmd) => (cmd === "stream_state" ? new Promise<StreamState>((resolve) => asked.push(resolve)) : null), { shouldMockEvents: true });
    const answer = async (seq: number) => {
      await settle();
      asked.shift()?.(state(seq));
      await settle();
    };
    const { stream, heard } = harness();
    const externally = { type: "ExternallyChanged", payload: { revision: 1, changed: [], resolved: [] } } as unknown as CoreEventKind;
    const failed = { type: "AutoSaveFailed", payload: { revision: 1, saved: [], failed: [] } } as unknown as CoreEventKind;
    const started = stream.start();
    await answer(0);
    await started;
    // Event 1 is lost; 2 and 3 come while the state at 3, which holds neither notice, is asked for.
    await emit("core-event", { seq: 2, event: externally });
    await emit("core-event", { seq: 3, event: failed });
    await answer(3);
    expect(heard).toEqual([externally, failed]);
    // Event 4 is lost; 3 comes again while the next state is asked for.
    await emit("core-event", { seq: 5, event: renamed("E") });
    await emit("core-event", { seq: 3, event: failed });
    await answer(6);
    expect(heard).toEqual([externally, failed]);
    stream.stop();
  });

  test("events the state already holds are dropped", async () => {
    answers.push(state(2, 1));
    const { stream, heard, states } = harness();
    await stream.start();
    expect(states).toEqual([{ state: state(2, 1), resync: false }]);
    await emit("core-event", { seq: 2, event: finished(9) });
    await emit("core-event", { seq: 3, event: renamed("B") });
    expect(heard).toEqual([renamed("B")]);
    stream.stop();
  });

  test("events that come while the state is asked for wait for it", async () => {
    let answer: (state: StreamState) => void = () => {};
    mockIPC((cmd) => (cmd === "stream_state" ? new Promise<StreamState>((resolve) => (answer = resolve)) : null), { shouldMockEvents: true });
    const { stream, heard } = harness();
    const started = stream.start();
    await settle();
    await emit("core-event", { seq: 1, event: renamed("old") });
    await emit("core-event", { seq: 2, event: renamed("new") });
    expect(heard).toEqual([]);
    answer(state(1));
    await started;
    expect(heard).toEqual([renamed("new")]);
    stream.stop();
  });

  test("a missing event brings the state again and is logged", async () => {
    answers.push(state(0, 1));
    answers.push(state(3));
    const { stream, heard, states } = harness();
    await stream.start();
    await emit("core-event", { seq: 1, event: renamed("A") });
    // Event 2 (the end of task 1) is lost.
    await emit("core-event", { seq: 3, event: renamed("C") });
    await emit("core-event", { seq: 4, event: renamed("D") });
    await settle();
    expect(states.map((s) => [s.state?.seq, s.resync])).toEqual([
      [0, false],
      [3, true],
    ]);
    expect(heard).toEqual([renamed("A"), renamed("D")]);
    expect(logged.map((e) => e.message)).toEqual(["core events missed: expected 2, got 3"]);
    stream.stop();
  });

  test("a missing event brings the views anew also when the state cannot be had", async () => {
    answers.push(state(0), new Error("the window has no core"));
    const { stream, heard, states } = harness();
    await stream.start();
    await emit("core-event", { seq: 1, event: renamed("A") });
    await emit("core-event", { seq: 3, event: renamed("C") });
    await emit("core-event", { seq: 4, event: renamed("D") });
    await settle();
    expect(states.map((s) => [s.state?.seq ?? null, s.resync])).toEqual([
      [0, false],
      [null, true],
    ]);
    expect(heard).toEqual([renamed("A"), renamed("C"), renamed("D")]);
    stream.stop();
  });

  test("events after stop go nowhere", async () => {
    const { stream, heard } = harness();
    await stream.start();
    stream.stop();
    await settle();
    await emit("core-event", { seq: 1, event: renamed("A") });
    expect(heard).toEqual([]);
  });
});
