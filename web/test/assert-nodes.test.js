// A failed assertion about elements says so in a line (assert-nodes.js).

import assert from "node:assert/strict";
import { test } from "node:test";

function failure(run) {
  try {
    run();
  } catch (error) {
    return error;
  }
  return null;
}

test("elements are compared by identity, and a failure names them in a few words", () => {
  // In no document, so that a failure here is small even without the names.
  const one = document.createElement("p");
  const other = document.createElement("p");
  assert.equal(one, one);
  assert.deepEqual([one, "a"], [one, "a"]);
  assert.notEqual(one, other);
  for (const compare of [
    () => assert.equal(one, null),
    () => assert.equal(one, other),
    () => assert.deepEqual([one], []),
    () => assert.deepEqual([one], [other]),
  ]) {
    const error = failure(compare);
    assert.equal(error?.code, "ERR_ASSERTION");
    assert.match(error.message, /<p> \(node \d+\)/);
    assert.ok(error.message.length < 500, `${error.message.length} characters`);
  }
});
