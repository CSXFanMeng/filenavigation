import assert from "node:assert/strict";
import test from "node:test";
import { createDirectoryDropHandler } from "../src/directory-drop.js";

test("native directory drops validate paths before opening the directory", async () => {
  const opened = [];
  const hovered = [];
  const paths = ["D:/folder with spaces/中文"];
  const handle = createDirectoryDropHandler({
    resolveDirectory: async (received) => {
      assert.deepEqual(received, paths);
      return received[0];
    },
    onDirectory: (directory) => opened.push(directory),
    onHover: (value) => hovered.push(value),
    onError: assert.fail
  });
  await handle({ type: "enter", paths });
  await handle({ type: "over" });
  assert.deepEqual(opened, []);
  await handle({ type: "drop", paths });
  assert.deepEqual(opened, paths);
  assert.deepEqual(hovered, [true, true, false]);
  await handle({ type: "leave" });
  assert.equal(hovered.at(-1), false);
});

test("invalid drops report the existing error without changing the directory", async () => {
  const errors = [];
  const handle = createDirectoryDropHandler({
    resolveDirectory: async () => { throw "invalidDirectory"; },
    onDirectory: () => assert.fail("Invalid directory must not be opened"),
    onHover: () => {},
    onError: (error) => errors.push(error)
  });
  await handle({ type: "drop", paths: ["D:/file.txt"] });
  await handle({ type: "drop" });
  assert.deepEqual(errors, ["invalidDirectory", "invalidDirectory"]);
});

test("a slow earlier drop cannot replace a newer directory", async () => {
  let finishFirst;
  const opened = [];
  const handle = createDirectoryDropHandler({
    resolveDirectory: (paths) => paths[0] === "first"
      ? new Promise((resolve) => { finishFirst = resolve; })
      : Promise.resolve(paths[0]),
    onDirectory: (directory) => opened.push(directory),
    onHover: () => {},
    onError: assert.fail
  });
  const first = handle({ type: "drop", paths: ["first"] });
  await handle({ type: "drop", paths: ["second"] });
  finishFirst("first");
  await first;
  assert.deepEqual(opened, ["second"]);
});
