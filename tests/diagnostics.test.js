import test from "node:test";
import assert from "node:assert/strict";
import { sanitizeContext, errorDetails } from "../src/diagnostics.js";

test("diagnostics preserves structured error details and marks oversized context", () => {
  const details = errorDetails(new Error("test failure", { cause: "cause" }));
  assert.ok(details.stack.includes("test failure"));
  assert.equal(details.cause, "cause");
  const large = sanitizeContext({ code: "FN-TEST-LARGE", message: "文件\n\"".repeat(10000) });
  assert.equal(large.truncated, true);
  assert.equal(large.code, "FN-TEST-LARGE");
  assert.ok(new TextEncoder().encode(JSON.stringify(large)).length < 8192);
});

test("circular references and big integers do not discard diagnostic events", () => {
  const context = { count: 9007199254740993n };
  context.self = context;
  assert.deepEqual(sanitizeContext(context), { count: "9007199254740993", self: "[Circular]" });
});
