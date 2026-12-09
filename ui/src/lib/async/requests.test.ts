import { describe, expect, it } from "vitest";
import { KeyedRequests, Requests } from "./requests";

describe("requests", () => {
  it("only_the_newest_ticket_is_current", () => {
    const requests = new Requests();
    const first = requests.next();
    expect(first.current).toBe(true);
    const second = requests.next();
    expect(first.current).toBe(false);
    expect(second.current).toBe(true);
  });

  it("no_ticket_is_current_once_its_owner_ended", () => {
    const requests = new Requests();
    const before = requests.next();
    requests.end();
    expect(before.current).toBe(false);
    expect(requests.next().current).toBe(false);
    expect(requests.alive).toBe(false);
  });

  it("dropped_tickets_are_no_longer_current_but_later_ones_are", () => {
    const requests = new Requests();
    const before = requests.next();
    requests.drop();
    expect(before.current).toBe(false);
    expect(requests.next().current).toBe(true);
    expect(requests.alive).toBe(true);
  });

  it("owners_do_not_share_tickets", () => {
    const one = new Requests();
    const two = new Requests();
    const ticket = one.next();
    two.next();
    two.end();
    expect(ticket.current).toBe(true);
  });
});

describe("keyed requests", () => {
  it("a_newer_request_for_one_key_leaves_the_others_current", () => {
    const requests = new KeyedRequests<string>();
    const a = requests.next("a");
    const b = requests.next("b");
    const again = requests.next("a");
    expect(a.current).toBe(false);
    expect(b.current).toBe(true);
    expect(again.current).toBe(true);
  });

  it("dropped_and_cleared_keys_and_an_ended_owner_leave_no_ticket_current", () => {
    const requests = new KeyedRequests<string>();
    const a = requests.next("a");
    const b = requests.next("b");
    requests.drop("a");
    expect(a.current).toBe(false);
    expect(b.current).toBe(true);
    requests.clear();
    expect(b.current).toBe(false);
    const c = requests.next("c");
    requests.end();
    expect(c.current).toBe(false);
    expect(requests.next("d").current).toBe(false);
  });
});
