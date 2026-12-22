// Saving the live group and deleting a saved one (src/group-card.js,
// src/groups.js) in the shell over a scripted server: the one command each
// sends, the identifier a new group is given, the question before a delete,
// refusals, and a group that goes while a person is typing.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { afterEach, test } from "node:test";

import { createClient } from "../src/api.js";
import "../src/chorus-app.js";
import { createStore, takenGroupIds, usesOf } from "../src/state.js";
import { fakeServer, fakeTimers, settle, stateOf, zone } from "./fake-server.js";
import { getByLabel, queryAllByLabel } from "./label-query.js";

let stores = [];

afterEach(() => {
  for (const store of stores) store.stop();
  stores = [];
  document.body.replaceChildren();
});

const fixture = (name) => readFileSync(new URL(`../../fixtures/control/v2/${name}`, import.meta.url), "utf8").trim();

const NAMES = { kitchen: "Kitchen", living: "Living Room", den: "Den" };
const LIVE = "Kitchen + Living Room";

// The house: `places` is the group each room is in, `saved` the definitions.
function house(serial, places, saved = [], more = {}) {
  const ids = Object.keys(NAMES);
  const formed = [...new Set(ids.map((id) => places[id] ?? id))];
  const kindOf = (id) => (saved.some((group) => group.id === id) ? "saved" : ids.includes(id) ? "room" : "live");
  const roomsIn = (id) => ids.filter((room) => (places[room] ?? room) === id);
  return stateOf(serial, ids.map((id) => zone(id, { name: NAMES[id], group: places[id] ?? id })), {
    groups: formed.map((id) => ({ id, kind: kindOf(id), zones: roomsIn(id), volume: 0.5, source: "stream" })),
    saved_groups: saved.map((group) => ({ ...group, active: group.zones.every((room) => places[room] === group.id) })),
    ...more,
  });
}
const PAIR = { kitchen: "live-1", living: "live-1" };
const DOWNSTAIRS = { id: "downstairs", name: "Downstairs", zones: ["kitchen", "den"] };

// A scripted server that keeps definitions as the real one does.
function groupsServer(places = PAIR, saved = [], more = {}) {
  let held = saved;
  const server = fakeServer(house(1, places, held, more));
  server.answer = (body) => {
    const command = JSON.parse(body);
    held = held.filter((group) => group.id !== command.group);
    if (command.t === "group_save") held = [...held, { id: command.group, name: command.name, zones: command.zones }];
    held.sort((a, b) => (a.id < b.id ? -1 : 1));
    server.snapshot = house(server.snapshot.serial + 1, places, held, more);
    return { status: 200, body: JSON.stringify(server.snapshot) };
  };
  return server;
}

const refuses = (vector) => () => ({ status: 400, body: fixture(vector) });

const region = (app) => app.shadowRoot.querySelector("chorus-groups");
const cards = (app) => [...region(app).shadowRoot.querySelectorAll("chorus-group-card")];
const cardOf = (app, id) => cards(app).find((card) => card.group.id === id);

async function rendered(app) {
  for (let turn = 0; turn < 2; turn += 1) {
    await settle();
    await app.updateComplete;
    await region(app).updateComplete;
    for (const card of cards(app)) {
      await card.updateComplete;
      await card.shadowRoot.querySelector("chorus-name-form")?.updateComplete;
    }
  }
}

async function mount(server) {
  const store = createStore(createClient({ fetch: server.fetch, base: server.base, timers: fakeTimers() }));
  stores.push(store);
  const app = document.createElement("chorus-app");
  app.store = store;
  document.body.append(app);
  store.start();
  await rendered(app);
  return app;
}

const text = (node) => (node?.textContent ?? "").replace(/\s+/g, " ").trim();
const part = (app, id, selector) => text(cardOf(app, id)?.shadowRoot.querySelector(selector));
const formOf = (app, id = "live-1") => cardOf(app, id)?.shadowRoot.querySelector("chorus-name-form") ?? null;
const field = (app, name = LIVE) => getByLabel(app, `Name to save ${name} under`);
const goneLine = (app) => text(region(app).shadowRoot.querySelector("[data-gone]"));

async function click(app, label) {
  getByLabel(app, label).click();
  await rendered(app);
}
async function type(app, name, group = LIVE) {
  const input = field(app, group);
  input.value = name;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await rendered(app);
}
const saveAs = async (app, name, group = LIVE) => {
  await click(app, `Save ${group} as a group`);
  await type(app, name, group);
  await click(app, `Save ${group} under this name`);
};

test("a live group is saved under a name, with the rooms in it and an identifier made from the name", async () => {
  const server = groupsServer();
  const app = await mount(server);
  assert.equal(formOf(app), null);
  await click(app, `Save ${LIVE} as a group`);
  assert.equal(field(app).value, LIVE, "it proposes what the group is called now");
  assert.equal(formOf(app).shadowRoot.activeElement, field(app));
  assert.equal(part(app, "live-1", "[data-saves]"), "Saves Kitchen and Living Room as a group you can form again.");
  await type(app, ' The "Party" 🎉 ');
  await click(app, `Save ${LIVE} under this name`);
  assert.deepEqual(server.commands, [
    '{"v":2,"t":"group_save","group":"the-party","name":"The \\"Party\\" 🎉","zones":["kitchen","living"]}',
  ]);
  // It is listed beside the live group, which goes on as it was, and the card says so.
  assert.deepEqual(cards(app).map((card) => [card.group.id, card.group.kind]), [["the-party", "saved"], ["live-1", "live"]]);
  assert.equal(formOf(app), null);
  assert.equal(part(app, "live-1", "[data-saved]"), 'Saved as The "Party" 🎉, listed with the saved groups.');
  assert.equal(cardOf(app, "live-1").shadowRoot.activeElement, getByLabel(app, `Save ${LIVE} as a group`));
  // Deleted again, the card no longer says it is there.
  await click(app, 'Delete The "Party" 🎉');
  await click(app, 'Yes, delete The "Party" 🎉');
  assert.equal(part(app, "live-1", "[data-saved]"), "");
});

test("a new group's identifier is none that a room, a saved group or a formed group has", async () => {
  const saved = [{ id: "party", name: "Party", zones: ["kitchen", "den"] }];
  const server = groupsServer(PAIR, saved);
  const app = await mount(server);
  assert.deepEqual(takenGroupIds(server.snapshot), ["kitchen", "living", "den", "party"]);
  const sent = () => JSON.parse(server.commands.at(-1)).group;
  // A room's identifier is one the server refuses.
  await saveAs(app, "Den");
  assert.equal(sent(), "den-2");
  // A saved group's would replace it: the same name makes a second, and says so.
  await click(app, `Save ${LIVE} as a group`);
  await type(app, "Party");
  assert.equal(text(formOf(app).shadowRoot.querySelector("[role=status]")), "There is one with this name already. This makes a second.");
  await click(app, `Save ${LIVE} under this name`);
  assert.equal(sent(), "party-2");
  assert.deepEqual(cards(app).map((card) => card.group.id), ["den-2", "party", "party-2", "live-1"]);
  // A name with no letter of an identifier in it.
  await saveAs(app, "🎉");
  assert.equal(sent(), "group");
});

test("a live group that a client of catalog 1 formed under a room's identifier is saved under another", async () => {
  const server = groupsServer({ living: "kitchen" });
  server.snapshot.groups[0].kind = "live";
  const app = await mount(server);
  await saveAs(app, "Kitchen");
  assert.equal(JSON.parse(server.commands[0]).group, "kitchen-2");
});

test("an empty or over-long name is not sent, and a proposed name that is too long is not proposed", async () => {
  const server = groupsServer();
  const app = await mount(server);
  await click(app, `Save ${LIVE} as a group`);
  const save = () => getByLabel(app, `Save ${LIVE} under this name`);
  await type(app, "  ");
  assert.equal(save().disabled, true);
  await type(app, "x".repeat(65));
  assert.equal(save().disabled, true);
  assert.equal(text(formOf(app).shadowRoot.querySelector("[role=status]")), "A name has at most 64 characters, and this one has 65.");
  await click(app, `Do not save ${LIVE}`);
  assert.equal(formOf(app), null);
  assert.deepEqual(server.commands, []);

  const long = "Kitchen ".repeat(7).trim();
  const state = house(9, PAIR);
  state.zones[0].name = long;
  server.send(state);
  await rendered(app);
  const group = `${long} + Living Room`;
  await click(app, `Save ${group} as a group`);
  assert.equal(field(app, group).value, "");
});

test("a refused save keeps the field, what was typed and the server's words", async () => {
  const server = groupsServer();
  const app = await mount(server);
  server.answer = refuses("error-group-save-room-id.json");
  await saveAs(app, "Party");
  const { detail } = JSON.parse(fixture("error-group-save-room-id.json"));
  assert.equal(text(formOf(app).shadowRoot.querySelector("[role=alert]")), `Refused: ${detail}`);
  assert.equal(field(app).value, "Party");
  assert.equal(part(app, "live-1", "[data-saved]"), "");
});

test("the rooms saved are the ones in the group when Save is pressed, not when the field opened", async () => {
  const server = groupsServer();
  const app = await mount(server);
  await click(app, `Save ${LIVE} as a group`);
  const input = field(app);
  await type(app, "Everyone");
  server.send(house(5, { ...PAIR, den: "live-1" }));
  await rendered(app);
  const all = `${LIVE} + Den`;
  assert.equal(field(app, all), input);
  assert.equal(input.value, "Everyone");
  assert.equal(part(app, "live-1", "[data-saves]"), "Saves Kitchen, Living Room and Den as a group you can form again.");
  await click(app, `Save ${all} under this name`);
  assert.deepEqual(JSON.parse(server.commands[0]).zones, ["kitchen", "living", "den"]);
});

test("a group that goes while its name is typed says that nothing was saved, and sends nothing", async () => {
  const server = groupsServer();
  const app = await mount(server);
  await click(app, `Save ${LIVE} as a group`);
  await type(app, "Party");
  server.send(house(5, {}));
  await rendered(app);
  assert.equal(cardOf(app, "live-1"), undefined);
  assert.equal(goneLine(app), `${LIVE} is no longer a group, so it was not saved.`);
  // The line outlives states that change no group, and goes with the next that does.
  server.send(house(6, {}));
  await rendered(app);
  assert.notEqual(goneLine(app), "");
  server.send(house(7, PAIR));
  await rendered(app);
  assert.equal(goneLine(app), "");
  assert.equal(formOf(app), null, "a new group under the same id starts with no field open");
  // A group that goes with nothing being typed goes without a word.
  server.send(house(8, {}));
  await rendered(app);
  assert.equal(goneLine(app), "");
  assert.deepEqual(server.commands, []);
});

test("a group left with one room by a client of catalog 1 cannot be saved", async () => {
  const server = groupsServer({ kitchen: "party" });
  const app = await mount(server);
  await click(app, "Save Kitchen as a group");
  assert.equal(text(formOf(app, "party").shadowRoot.querySelector("[role=status]")), "A saved group has two rooms or more.");
  assert.equal(getByLabel(app, "Save Kitchen under this name").disabled, true);
});

test("Delete asks first, and only Yes sends the command", async () => {
  const server = groupsServer({}, [DOWNSTAIRS]);
  const app = await mount(server);
  assert.deepEqual(queryAllByLabel(app, "Save Downstairs as a group"), [], "a saved group is not saved again");
  await click(app, "Delete Downstairs");
  assert.equal(part(app, "downstairs", "[data-delete-question]"), "Delete Downstairs? Its rooms stay as they are and keep playing.");
  assert.equal(cardOf(app, "downstairs").shadowRoot.activeElement, getByLabel(app, "Keep Downstairs"));
  await click(app, "Keep Downstairs");
  assert.equal(part(app, "downstairs", "[data-delete-question]"), "");
  assert.equal(cardOf(app, "downstairs").shadowRoot.activeElement, getByLabel(app, "Delete Downstairs"));
  assert.deepEqual(server.commands, []);
  await click(app, "Delete Downstairs");
  await click(app, "Yes, delete Downstairs");
  assert.deepEqual(server.commands, [fixture("group_delete.json")]);
  assert.deepEqual(cards(app), []);
});

test("a saved group deleted while it plays goes on as a live group, with no question left open", async () => {
  const together = { kitchen: "downstairs", den: "downstairs" };
  const server = groupsServer(together, [DOWNSTAIRS]);
  const app = await mount(server);
  await click(app, "Delete Downstairs");
  await click(app, "Yes, delete Downstairs");
  assert.equal(part(app, "downstairs", "[data-kind]"), "Live group");
  assert.equal(part(app, "downstairs", "[data-delete-question]"), "");
  // Saved again under its old name it is that same group again.
  await saveAs(app, "Downstairs", "Kitchen + Den");
  assert.equal(JSON.parse(server.commands.at(-1)).group, "downstairs");
  assert.equal(part(app, "downstairs", "[data-kind]"), "Saved group, active");
});

test("a refused delete shows the server's words on the group's card", async () => {
  const server = groupsServer({}, [DOWNSTAIRS]);
  const app = await mount(server);
  server.answer = refuses("error-group-delete-unknown.json");
  await click(app, "Delete Downstairs");
  await click(app, "Yes, delete Downstairs");
  const { detail } = JSON.parse(fixture("error-group-delete-unknown.json"));
  assert.equal(part(app, "downstairs", "p[role=alert]"), `Refused: ${detail}`);
});

test("a group an alarm or an autoplay rule plays in is not deleted: the question names them", async () => {
  const more = {
    alarms: [{ alarm: "wake", target: "downstairs" }, { alarm: "other", target: "den" }],
    autoplay: [{ input: "amp/line-1", target: "downstairs", enabled: false }],
    input_labels: [{ input: "amp/line-1", name: "Record Deck", role: "line-in" }],
  };
  const server = groupsServer({}, [DOWNSTAIRS], more);
  assert.deepEqual(usesOf(server.snapshot).get("downstairs"), { alarms: ["wake"], inputs: ["Record Deck"] });
  const app = await mount(server);
  await click(app, "Delete Downstairs");
  assert.equal(
    part(app, "downstairs", "[data-delete-question]"),
    'Downstairs is still the place for the alarm "wake" and the autoplay rule of "Record Deck". Choose another place first, on the Alarms or the Autoplay screen, then delete it.',
  );
  assert.deepEqual(queryAllByLabel(app, "Yes, delete Downstairs"), []);
  // Moved elsewhere by another client, the open question becomes the ordinary one.
  server.send(house(5, {}, [DOWNSTAIRS]));
  await rendered(app);
  await click(app, "Yes, delete Downstairs");
  assert.deepEqual(server.commands, [fixture("group_delete.json")]);
});
