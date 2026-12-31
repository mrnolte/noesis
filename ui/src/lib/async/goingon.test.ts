import { afterEach, describe, expect, it, vi } from "vitest";
import { OnItsWay, untilGoingOn } from "./goingon.svelte";
import { Requests, type Ticket } from "./requests";

const press = (key: string) => window.dispatchEvent(new KeyboardEvent("keydown", { key }));
const click = () => document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));

/** Work that ends with `finish`, and its ticket. */
function waiting(requests?: Requests) {
  let ticket!: Ticket;
  let finish!: () => void;
  const done = untilGoingOn((given) => {
    ticket = given;
    return new Promise<void>((resolve) => (finish = resolve));
  }, requests);
  return { ticket, finish, done };
}

describe("what waits until the user goes on", () => {
  afterEach(() => vi.restoreAllMocks());

  it.each([["a click", click], ["a key", () => press("a")]])("ends_with: %s", (_, goOn) => {
    const { ticket } = waiting();
    press("Shift");
    expect(ticket.current).toBe(true);
    goOn();
    expect(ticket.current).toBe(false);
  });

  it("listens_no_longer_once_done", async () => {
    const requests = new Requests();
    const drop = vi.spyOn(requests, "drop");
    const { finish, done } = waiting(requests);
    finish();
    await done;
    click();
    expect(drop).not.toHaveBeenCalled();
  });

  it("an_older_work_leaves_the_newer_request_of_its_owner", () => {
    const requests = new Requests();
    const { ticket } = waiting(requests);
    const newer = requests.next();
    click();
    expect(ticket.current).toBe(false);
    expect(newer.current).toBe(true);
  });

  it("only_what_is_on_its_way_is_dropped", () => {
    const place = new OnItsWay<string>();
    place.value = "first";
    click();
    expect(place.value).toBeNull();
    place.value = "second";
    place.value = "third";
    press("Control");
    expect(place.value).toBe("third");
    place.value = null;
    const removed = vi.spyOn(window, "removeEventListener");
    click();
    expect(removed).not.toHaveBeenCalled();
  });
});
