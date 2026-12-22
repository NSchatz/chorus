// Saving the live group and deleting a saved one (src/group-card.js,
// src/groups.js) in the shell over a scripted server: the one command each
// sends, the identifier a new group is given, the question before a delete,
// refusals, and a group that goes while a person is typing.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { afterEach, test } from "node:test";

import { createClient } from "../src/api.js";
import "../src/chorus-app.js";
import { ChorusGroups } from "../src/groups.js";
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
  server.places = places;
  server.answer = (body) => {
    const command = JSON.parse(body);
    held = held.filter((group) => group.id !== command.group);
    if (command.t === "group_save") held = [...held, { id: command.group, name: command.name, zones: command.zones }];
    held.sort((a, b) => (a.id < b.id ? -1 : 1));
    server.snapshot = house(server.snapshot.serial + 1, server.places, held, more);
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
    }
    for (const form of region(app).shadowRoot.querySelectorAll("chorus-name-form")) await form.updateComplete;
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
const forms = (app) => [...region(app).shadowRoot.querySelectorAll("[data-form]")];
const formOf = (app) => forms(app)[0]?.querySelector("chorus-name-form") ?? null;
const saves = (app) => text(forms(app)[0]?.querySelector("[data-saves]"));
const apart = (app) => text(forms(app)[0]?.querySelector("[data-apart]"));
const field = (app, name = LIVE) => getByLabel(app, `Name to save ${name} under`);
const announced = (app) => text(region(app).shadowRoot.querySelector("[data-said]"));
const focusedLine = (app) => region(app).shadowRoot.querySelector("[data-said-here]");
const describedBy = (control) => text(control.getRootNode().getElementById(control.getAttribute("aria-describedby")));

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
  assert.equal(saves(app), "Saves Kitchen and Living Room as a group you can form again.");
  await type(app, ' The "Party" 🎉 ');
  await click(app, `Save ${LIVE} under this name`);
  assert.deepEqual(server.commands, [
    '{"v":2,"t":"group_save","group":"the-party","name":"The \\"Party\\" 🎉","zones":["kitchen","living"]}',
  ]);
  // It is listed beside the live group, which goes on as it was, and the card says so.
  assert.deepEqual(cards(app).map((card) => [card.group.id, card.group.kind]), [["the-party", "saved"], ["live-1", "live"]]);
  assert.equal(formOf(app), null);
  // The form took the focus with it, so the line that says so has it.
  assert.equal(text(focusedLine(app)), 'Saved as The "Party" 🎉, listed with the saved groups.');
  assert.equal(region(app).shadowRoot.activeElement, focusedLine(app));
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
});

// The form open for the kitchen and the living room, with "Party" typed.
async function typing(server) {
  const app = await mount(server);
  await click(app, `Save ${LIVE} as a group`);
  const input = field(app);
  await type(app, "Party");
  return { app, input };
}
// What must hold of that form whatever happened to the groups.
function holds(app, input) {
  assert.equal(field(app), input);
  assert.equal(input.value, "Party");
  assert.equal(formOf(app).shadowRoot.activeElement, input);
  assert.equal(saves(app), "Saves Kitchen and Living Room as a group you can form again.");
}
async function becomes(app, server, places, saved = []) {
  server.places = places;
  server.snapshot = house(server.snapshot.serial + 1, places, saved);
  server.send(server.snapshot);
  await rendered(app);
}
const APART = "These rooms are no longer a live group of their own. They can still be saved.";
const sentRooms = (server) => JSON.parse(server.commands.at(-1)).zones;

test("what is saved is the rooms the form names, whoever joins or leaves the group meanwhile", async () => {
  const server = groupsServer();
  const { app, input } = await typing(server);
  assert.equal(apart(app), "");
  await becomes(app, server, { ...PAIR, den: "live-1" });
  holds(app, input);
  assert.equal(apart(app), APART);
  // The group as it is now can be saved too, in a form of its own.
  const all = `${LIVE} + Den`;
  await click(app, `Save ${all} as a group`);
  assert.equal(forms(app).length, 2);
  assert.equal(input.value, "Party");
  await click(app, `Do not save ${all}`);
  // Its form given up, the focus is on the button it was opened with.
  assert.equal(cardOf(app, "live-1").shadowRoot.activeElement, getByLabel(app, `Save ${all} as a group`));
  await click(app, `Save ${LIVE} under this name`);
  assert.deepEqual(sentRooms(server), ["kitchen", "living"]);
});

test("a group that goes leaves the form, its text and the focus, and its rooms can still be saved", async () => {
  const server = groupsServer();
  const { app, input } = await typing(server);
  await becomes(app, server, {});
  assert.deepEqual(cards(app), []);
  holds(app, input);
  assert.equal(apart(app), APART);
  await click(app, `Save ${LIVE} under this name`);
  assert.deepEqual(sentRooms(server), ["kitchen", "living"]);
  assert.deepEqual(cards(app).map(({ group }) => group.id), ["party"]);
  assert.equal(text(focusedLine(app)), "Saved as Party, listed with the saved groups.");
});

test("another group that is given the same id is its own card, and the form keeps its rooms", async () => {
  for (const gap of [true, false]) {
    const server = groupsServer();
    const { app, input } = await typing(server);
    // With a state between the two groups, and with the id reused in one.
    if (gap) await becomes(app, server, {});
    await becomes(app, server, { living: "live-1", den: "live-1" });
    assert.equal(part(app, "live-1", "h2"), "Living Room + Den");
    holds(app, input);
    assert.equal(apart(app), APART);
    await click(app, `Save ${LIVE} under this name`);
    assert.deepEqual(sentRooms(server), ["kitchen", "living"], `gap: ${gap}`);
    for (const store of stores.splice(0)) store.stop();
    document.body.replaceChildren();
  }
});

test("a form shows its rooms' names as they are now, and the last one of a room that has gone", async () => {
  const server = groupsServer();
  const { app, input } = await typing(server);
  const heading = () => text(forms(app)[0].querySelector("h2"));
  assert.equal(heading(), `Save ${LIVE}`);
  const state = house(5, PAIR);
  state.zones[0].name = "Galley";
  server.send(state);
  await rendered(app);
  assert.equal(heading(), "Save Galley + Living Room");
  assert.equal(saves(app), "Saves Galley and Living Room as a group you can form again.");
  assert.equal(field(app, "Galley + Living Room"), input);
  assert.equal(input.value, "Party");
  const without = house(6, {});
  without.zones.shift();
  without.groups = without.groups.filter((group) => group.id !== "kitchen");
  server.send(without);
  await rendered(app);
  assert.equal(heading(), `Save ${LIVE}`);
});

test("a form that stays open after its save, because more was typed, still gives the focus back on Cancel", async () => {
  const server = groupsServer();
  const { app, input } = await typing(server);
  getByLabel(app, `Save ${LIVE} under this name`).click();
  // Typed on before the answer is here.
  input.value = "Party two";
  input.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
  await rendered(app);
  assert.equal(server.commands.length, 1);
  assert.equal(announced(app), "Saved as Party, listed with the saved groups.");
  assert.equal(field(app).value, "Party two");
  await click(app, `Do not save ${LIVE}`);
  assert.equal(formOf(app), null);
  assert.equal(cardOf(app, "live-1").shadowRoot.activeElement, getByLabel(app, `Save ${LIVE} as a group`));
});

test("a definition another client saves under the live group's own id leaves the form", async () => {
  const server = groupsServer();
  const { app, input } = await typing(server);
  await becomes(app, server, PAIR, [{ id: "live-1", name: "Theirs", zones: ["kitchen", "living"] }]);
  assert.equal(part(app, "live-1", "[data-kind]"), "Saved group, active");
  holds(app, input);
});

test("a form given up leaves the focus on its group's button, or on a line that says so", async () => {
  const server = groupsServer();
  const { app, input } = await typing(server);
  const escape = () => new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true, composed: true });
  input.dispatchEvent(escape());
  await rendered(app);
  assert.equal(formOf(app), null);
  assert.equal(cardOf(app, "live-1").shadowRoot.activeElement, getByLabel(app, `Save ${LIVE} as a group`));
  await click(app, `Save ${LIVE} as a group`);
  await becomes(app, server, {});
  field(app).dispatchEvent(escape());
  await rendered(app);
  assert.equal(formOf(app), null);
  assert.equal(text(focusedLine(app)), `${LIVE} was not saved.`);
  assert.equal(region(app).shadowRoot.activeElement, focusedLine(app));
  assert.deepEqual(server.commands, []);
});

test("a deletion does not take the focus from a field in the list: it is announced, and goes by itself", async (t) => {
  const { NOTICE_MS } = ChorusGroups;
  t.after(() => (ChorusGroups.NOTICE_MS = NOTICE_MS));
  ChorusGroups.NOTICE_MS = 100;
  const server = groupsServer(PAIR, [DOWNSTAIRS]);
  const app = await mount(server);
  await click(app, "Delete Downstairs");
  await click(app, `Save ${LIVE} as a group`);
  const input = field(app);
  // The answer to the delete comes while a person is typing.
  getByLabel(app, "Yes, delete Downstairs").click();
  await cardOf(app, "downstairs").updateComplete;
  input.focus();
  await rendered(app);
  assert.equal(cardOf(app, "downstairs"), undefined);
  assert.equal(formOf(app).shadowRoot.activeElement, input);
  assert.equal(region(app).shadowRoot.activeElement, formOf(app));
  assert.equal(focusedLine(app), null);
  assert.equal(announced(app), "Downstairs is deleted.");
  await new Promise((resolve) => setTimeout(resolve, 150));
  await rendered(app);
  assert.equal(announced(app), "");
});

test("a save refused after its group has gone shows the refusal and keeps the text", async () => {
  const server = groupsServer();
  const app = await mount(server);
  await click(app, `Save ${LIVE} as a group`);
  await type(app, "Party");
  // The answer waits until the group has gone.
  const store = stores[0];
  let answer;
  const held = new Promise((resolve) => (answer = resolve));
  server.answer = refuses("error-group-save-room-id.json");
  const command = store.command;
  store.command = async (body) => {
    await held;
    return command(body);
  };
  await click(app, `Save ${LIVE} under this name`);
  server.send(house(5, {}));
  await rendered(app);
  answer();
  await rendered(app);
  const { detail } = JSON.parse(fixture("error-group-save-room-id.json"));
  assert.equal(text(formOf(app).shadowRoot.querySelector("[role=alert]")), `Refused: ${detail}`);
  assert.equal(field(app).value, "Party");
});

test("Save group pressed again goes back to the field and loses nothing", async () => {
  const app = await mount(groupsServer());
  await click(app, `Save ${LIVE} as a group`);
  await type(app, "Party");
  const button = getByLabel(app, `Save ${LIVE} as a group`);
  button.focus();
  await click(app, `Save ${LIVE} as a group`);
  assert.equal(field(app).value, "Party");
  assert.equal(formOf(app).shadowRoot.activeElement, field(app));
});

test("a live group saved under a name that spells its own id is not turned into the saved one", async () => {
  const server = groupsServer();
  const app = await mount(server);
  await saveAs(app, "Live 1");
  assert.equal(JSON.parse(server.commands[0]).group, "live-1-2");
  assert.equal(part(app, "live-1", "[data-kind]"), "Live group");
});

test("a group left with one room by a client of catalog 1 cannot be saved", async () => {
  const server = groupsServer({ kitchen: "party" });
  const app = await mount(server);
  await click(app, "Save Kitchen as a group");
  assert.equal(text(formOf(app).shadowRoot.querySelector("[role=status]")), "A saved group has two rooms or more.");
  assert.equal(getByLabel(app, "Save Kitchen under this name").disabled, true);
});

test("Delete asks first, and only Yes sends the command", async () => {
  const server = groupsServer({}, [DOWNSTAIRS]);
  const app = await mount(server);
  assert.deepEqual(queryAllByLabel(app, "Save Downstairs as a group"), [], "a saved group is not saved again");
  await click(app, "Delete Downstairs");
  assert.equal(part(app, "downstairs", "[data-delete-question]"), "Delete Downstairs? Its rooms stay as they are and keep playing.");
  const question = "Delete Downstairs? Its rooms stay as they are and keep playing.";
  assert.equal(cardOf(app, "downstairs").shadowRoot.activeElement, getByLabel(app, "Keep Downstairs"));
  assert.equal(describedBy(getByLabel(app, "Keep Downstairs")), question, "the focused button is read with the question");
  assert.equal(describedBy(getByLabel(app, "Yes, delete Downstairs")), question);
  await click(app, "Keep Downstairs");
  assert.equal(part(app, "downstairs", "[data-delete-question]"), "");
  assert.equal(cardOf(app, "downstairs").shadowRoot.activeElement, getByLabel(app, "Delete Downstairs"));
  assert.deepEqual(server.commands, []);
  await click(app, "Delete Downstairs");
  await click(app, "Yes, delete Downstairs");
  assert.deepEqual(server.commands, [fixture("group_delete.json")]);
  assert.deepEqual(cards(app), []);
  // The card took its focus with it: the line that says so has it.
  assert.equal(text(focusedLine(app)), "Downstairs is deleted.");
  const line = focusedLine(app);
  assert.equal(region(app).shadowRoot.activeElement, line);
  // It is read because it has the focus, and is not announced as well.
  assert.equal(line.hasAttribute("role"), false);
  assert.equal(announced(app), "");
  line.blur();
  await rendered(app);
  assert.equal(focusedLine(app), null);
});

test("a saved group deleted while it plays goes on as a live group, with no question left open", async () => {
  const together = { kitchen: "downstairs", den: "downstairs" };
  const server = groupsServer(together, [DOWNSTAIRS]);
  const app = await mount(server);
  await click(app, "Delete Downstairs");
  await click(app, "Yes, delete Downstairs");
  assert.equal(part(app, "downstairs", "[data-kind]"), "Live group");
  assert.equal(part(app, "downstairs", "[data-delete-question]"), "");
  assert.equal(text(focusedLine(app)), "Downstairs is deleted.");
  // Saved again under its old name it is a group beside the live one.
  await saveAs(app, "Downstairs", "Kitchen + Den");
  assert.equal(JSON.parse(server.commands.at(-1)).group, "downstairs-2");
  assert.equal(part(app, "downstairs", "[data-kind]"), "Live group");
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
  assert.match(describedBy(getByLabel(app, "Keep Downstairs")), /^Downstairs is still the place for/);
  // Moved elsewhere by another client, the open question becomes the ordinary one.
  server.send(house(5, {}, [DOWNSTAIRS]));
  await rendered(app);
  await click(app, "Yes, delete Downstairs");
  assert.deepEqual(server.commands, [fixture("group_delete.json")]);
});
