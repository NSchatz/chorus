// The names a person gives (src/names.js): what the catalog takes for one,
// said before it is sent, and the identifier made for a new saved group.

import assert from "node:assert/strict";
import { test } from "node:test";

import { MAX_ID, MAX_NAME, isName, nameProblem, newGroupId, tidyName } from "../src/names.js";

// The catalog's own rule for an identifier (crates/control/src/catalog.rs).
const isId = (id) => /^[a-z0-9-]{1,32}$/.test(id);

test("a name is 1 to 64 characters with no control character, counted as the server counts them", () => {
  assert.equal(tidyName("  The Den \n"), "The Den");
  for (const name of ["Den", 'The "Den"', "Küche", "🎧", " Den ", "a".repeat(MAX_NAME), "🎧".repeat(MAX_NAME)]) {
    assert.equal(nameProblem(name), "", name);
    assert.equal(isName(name), true, name);
  }
  assert.equal(nameProblem("a".repeat(65)), "A name has at most 64 characters, and this one has 65.");
  assert.equal(nameProblem("🎧".repeat(66)), "A name has at most 64 characters, and this one has 66.");
  assert.equal(nameProblem("one\ttwo"), "A name has no tab or other control character in it.");
  assert.equal(isName("one\ttwo"), false);
  // Nothing typed yet is no mistake to point at, and is not sent.
  for (const empty of ["", "   "]) {
    assert.equal(nameProblem(empty), "");
    assert.equal(isName(empty), false);
  }
});

test("a new saved group's identifier is made from its name and is always a valid one", () => {
  assert.equal(newGroupId("Downstairs", []), "downstairs");
  assert.equal(newGroupId('  The "Big" Rooms #1! ', []), "the-big-rooms-1");
  assert.equal(newGroupId("Café Küche", []), "cafe-kuche");
  assert.equal(newGroupId("Party 🎉", []), "party");
  for (const wordless of ["🎉🎉", "客厅", "---", ""]) assert.equal(newGroupId(wordless, []), "group", wordless);
  for (const name of ["a".repeat(64), `${"a".repeat(31)} b`, "🎧 x", "É", "Kitchen + Den"]) {
    assert.ok(isId(newGroupId(name, [])), name);
  }
  assert.equal(newGroupId(`${"a".repeat(31)} b`, []), "a".repeat(31), "no hyphen is left at the cut");
});

test("an identifier that is taken gets a number, within the same bound", () => {
  assert.equal(newGroupId("Den", ["den"]), "den-2");
  assert.equal(newGroupId("Den", new Set(["den", "den-2", "den-3"])), "den-4");
  assert.equal(newGroupId("🎉", ["group"]), "group-2");
  const long = newGroupId("a".repeat(64), ["a".repeat(MAX_ID)]);
  assert.equal(long, `${"a".repeat(MAX_ID - 2)}-2`);
  assert.ok(isId(long));
});
