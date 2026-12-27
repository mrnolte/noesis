import { afterEach, expect, it } from "vitest";
import { cleanUp, mountTest } from "../../test/helpers";
import Message from "./Message.svelte";

afterEach(() => cleanUp());

const files = (...paths: string[]) => {
  mountTest(Message, { target: document.body, props: { text: paths.map((value) => ({ type: "File" as const, value })) } });
  return [...document.querySelectorAll<HTMLElement>("[data-file]")].map((file) => file.textContent);
};

it("files_of_one_name_in_a_message_are_told_apart", () => {
  expect(files("/p/one/a.ttl", "/p/two/a.ttl", "/p/b.ttl")).toEqual(["one/a.ttl", "two/a.ttl", "b.ttl"]);
});

it("a_file_named_twice_in_a_message_has_its_short_name", () => {
  expect(files("/p/one/a.ttl", "/p/one/a.ttl")).toEqual(["a.ttl", "a.ttl"]);
});
