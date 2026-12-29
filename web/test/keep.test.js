// What did not change stays the same object (src/keep.js), so that a state
// message paints the cards it changed and no other.

import assert from "node:assert/strict";
import { afterEach, test } from "node:test";

import "../src/chorus-app.js";
import { keep } from "../src/keep.js";
import { createStore } from "../src/state.js";
import { settle, stateOf, zone } from "./fake-server.js";

afterEach(() => {
  document.body.replaceChildren();
});

test("what says the same is the object that was there, and what changed is new", () => {
  const before = { rooms: [{ id: "a", sound: { bass: 1 } }, { id: "b", sound: { bass: 2 } }], uses: new Map([["g", { in: ["tv"] }]]) };
  const same = keep(before, structuredClone(before));
  assert.equal(same, before);

  const now = structuredClone(before);
  now.rooms[1].sound.bass = 3;
  const kept = keep(before, now);
  assert.equal(kept, now);
  assert.equal(kept.rooms[0], before.rooms[0]);
  assert.notEqual(kept.rooms[1], before.rooms[1]);
  assert.equal(kept.rooms[1].sound.bass, 3);
  assert.equal(kept.uses, before.uses);
  assert.equal(before.rooms[1].sound.bass, 2, "what was there is not written to");
});

test("a list is matched by id, whatever the order", () => {
  const before = [{ id: "a", n: [1] }, { id: "b", n: [2] }, { id: "c", n: [3] }];
  const kept = keep(before, [{ id: "c", n: [3] }, { id: "a", n: [1] }]);
  assert.deepEqual(kept, [{ id: "c", n: [3] }, { id: "a", n: [1] }]);
  assert.equal(kept[0], before[2]);
  assert.equal(kept[1], before[0]);
});

test("a key that came, went or changed its kind is a change", () => {
  const pairs = [
    [{ a: 1 }, {}],
    [{}, { a: 1 }],
    [{ a: undefined }, {}],
    [{}, { a: undefined }],
    [{ a: undefined }, { b: undefined }],
    [{ a: null }, { a: {} }],
    [{ a: [] }, { a: {} }],
    [{ a: {} }, { a: new Map() }],
    [{ a: [1, 2] }, { a: [1] }],
    [{ a: new Map([["k", undefined]]) }, { a: new Map([["l", undefined]]) }],
    [{ a: 0 }, { a: false }],
  ];
  for (const [before, now] of pairs) {
    const want = structuredClone(now);
    const kept = keep(before, now);
    assert.equal(kept, now, JSON.stringify([before, want]));
    assert.deepEqual(kept, want);
  }
});

test("a state that changes one room paints that room's card and no other", async () => {
  const painted = [];
  const card = customElements.get("chorus-room-card").prototype;
  const render = card.render;
  card.render = function () {
    painted.push(this.room.id);
    return render.call(this);
  };
  try {
    let on;
    const store = createStore({
      events: (handlers) => {
        on = handlers;
        return () => {};
      },
      state: () => new Promise(() => {}),
      command: async () => ({ ok: true }),
    });
    const app = document.createElement("chorus-app");
    app.store = store;
    document.body.append(app);
    store.start();
    const zones = ["attic", "den", "kitchen", "study"].map((id) => zone(id));
    on.onState(stateOf(1, structuredClone(zones)));
    await settle();
    assert.deepEqual([...new Set(painted)].sort(), ["attic", "den", "kitchen", "study"]);

    painted.length = 0;
    on.onState(stateOf(2, structuredClone(zones)));
    await settle();
    assert.deepEqual(painted, [], "a state that says the same paints nothing");

    zones[1].muted = !zones[1].muted;
    on.onState(stateOf(3, structuredClone(zones)));
    await settle();
    assert.deepEqual([...new Set(painted)], ["den"]);
  } finally {
    card.render = render;
  }
});
