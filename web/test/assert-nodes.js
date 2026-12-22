// Assertions that can be given elements. A failed `assert.equal` or
// `deepEqual` prints both sides to nearly any depth, and an element leads to
// its document and its window: one failure took 14 GB before it said a word.
// So elements, alone or in a list, are compared by identity and printed by a
// short name. Loaded by setup.js, here and in live/, so every test has it.

import assert from "node:assert/strict";

const names = new WeakMap();
let count = 0;

function named(value) {
  if (Array.isArray(value)) return value.some((item) => item instanceof Node) ? value.map(named) : value;
  if (!(value instanceof Node)) return value;
  if (!names.has(value)) names.set(value, `<${value.nodeName.toLowerCase()}> (node ${(count += 1)})`);
  return names.get(value);
}

for (const method of ["equal", "notEqual", "strictEqual", "notStrictEqual", "deepEqual", "notDeepEqual", "deepStrictEqual", "notDeepStrictEqual"]) {
  const original = assert[method];
  assert[method] = (actual, expected, ...message) => original(named(actual), named(expected), ...message);
}
