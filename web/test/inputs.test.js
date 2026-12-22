// The inputs screen (src/inputs.js) in the shell over a scripted server: every
// offered input and every labelled one is listed, a label is a name and a role
// sent as one command, removing one asks first, and what a person is typing is
// left alone until the server has taken it.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { afterEach, test } from "node:test";

import { createClient } from "../src/api.js";
import "../src/chorus-app.js";
import { INPUTS_SCREEN } from "../src/inputs.js";
import { addressOf, routeOf } from "../src/routes.js";
import { createStore, namedInputsOf } from "../src/state.js";
import { fakeServer, fakeTimers, settle, stateOf, zone } from "./fake-server.js";
import { getByLabel, queryAllByLabel } from "./label-query.js";

let stores = [];

afterEach(() => {
  for (const store of stores) store.stop();
  stores = [];
  document.body.replaceChildren();
  history.replaceState(null, "", "/");
});

const fixture = (name) => readFileSync(new URL(`../../fixtures/control/v2/${name}`, import.meta.url), "utf8").trim();

const DECK = "endpoint-c/line-1";
const TV = "hub/tv";
const GONE = "attic-amp/line-1";
const ATTIC = { input: GONE, name: "Attic Deck", role: "line-in" };
const house = (serial, labels = [], inputs = [DECK, TV]) =>
  stateOf(serial, [zone("living"), zone("kitchen")], {
    inputs,
    ...(labels.length > 0 ? { input_labels: labels } : {}),
    input_kinds: inputs.map((input) => ({ input, kind: input === TV ? "optical" : "line_in", tv: input === TV })),
  });

// A scripted server that keeps labels as the real one does.
function labelsServer(start = [], inputs = [DECK, TV]) {
  let labels = start;
  const server = fakeServer(house(1, labels, inputs));
  server.answer = (body) => {
    const { input, name, role } = JSON.parse(body);
    labels = [...labels.filter((label) => label.input !== input), ...(name ? [{ input, name, role }] : [])];
    labels.sort((a, b) => (a.input < b.input ? -1 : 1));
    server.snapshot = house(server.snapshot.serial + 1, labels, inputs);
    return { status: 200, body: JSON.stringify(server.snapshot) };
  };
  return server;
}

const screen = (app) => app.shadowRoot.querySelector("chorus-inputs");

async function rendered(app) {
  for (let turn = 0; turn < 2; turn += 1) {
    await settle();
    await app.updateComplete;
    await screen(app)?.updateComplete;
  }
}

async function mount(server, address = addressOf(INPUTS_SCREEN)) {
  history.replaceState(null, "", `/app/${address}`);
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
const rows = (app) => [...screen(app).shadowRoot.querySelectorAll("li[data-input]")];
const row = (app, input) => rows(app).find((item) => item.dataset.input === input);
const nameOf = (app, called) => getByLabel(app, `Name of input ${called}`);
const roleOf = (app, called) => getByLabel(app, `What is wired to input ${called}`);
const saveOf = (app, called) => getByLabel(app, `Save the label of ${called}`);

async function click(app, label) {
  getByLabel(app, label).click();
  await rendered(app);
}
async function type(app, called, name) {
  const field = nameOf(app, called);
  field.value = name;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  await rendered(app);
}
async function choose(app, called, role) {
  const list = roleOf(app, called);
  list.value = role;
  list.dispatchEvent(new Event("change", { bubbles: true }));
  await rendered(app);
}

test("the state's inputs are the offered ones and the labelled ones, sorted by id", () => {
  assert.deepEqual(namedInputsOf(house(1, [ATTIC, { input: DECK, name: "Record Deck", role: "streamer" }])), [
    { id: GONE, name: "Attic Deck", role: "line-in", offered: false, kind: null },
    { id: DECK, name: "Record Deck", role: "streamer", offered: true, kind: null },
    { id: TV, name: null, role: null, offered: true, kind: "optical" },
  ]);
  assert.deepEqual(namedInputsOf(null), []);
  assert.deepEqual(namedInputsOf({ input_labels: [null, { input: DECK }, { name: "x" }], inputs: "none" }), []);
  const held = JSON.parse(fixture("state-inputs.json"));
  assert.deepEqual(namedInputsOf(held).map(({ id, name, role }) => ({ input: id, name, role })), held.input_labels);
});

test("the screen has an address, is linked from the home and lists each input", async () => {
  assert.equal(addressOf(INPUTS_SCREEN), "#/inputs");
  assert.equal(routeOf("#/inputs").screen, INPUTS_SCREEN);
  const app = await mount(labelsServer([ATTIC]), "#/");
  getByLabel(app, "Inputs and their names").click();
  await rendered(app);
  assert.equal(location.hash, "#/inputs");
  assert.deepEqual(rows(app).map((item) => item.dataset.input), [GONE, DECK, TV]);
  assert.equal(text(row(app, GONE).querySelector("[data-absent]")), "Not offered now: its speaker is not connected.");
  assert.equal(row(app, DECK).querySelector("[data-absent]"), null);
  assert.equal(text(row(app, TV).querySelector("[data-kind]")), "Optical");
  // An input nobody named is called by its id, has no name yet and nothing to remove.
  assert.equal(nameOf(app, DECK).value, "");
  assert.equal(roleOf(app, DECK).value, "line-in");
  assert.equal(saveOf(app, DECK).disabled, true);
  assert.deepEqual(queryAllByLabel(app, `Remove the label ${DECK}`), []);
});

test("a house with no input says so", async () => {
  const app = await mount(labelsServer([], []));
  assert.equal(text(screen(app).shadowRoot.querySelector("[data-none]")), "This server offers no input now, and none has a label.");
});

test("a name and a role are sent as one label, and nothing before Save", async () => {
  const server = labelsServer();
  const app = await mount(server);
  await type(app, DECK, " Living room streamer ");
  await choose(app, DECK, "streamer");
  assert.match(text(row(app, DECK).querySelector("[data-streamer]")), /plays in its speaker's room by itself/);
  assert.deepEqual(server.commands, []);
  await click(app, `Save the label of ${DECK}`);
  assert.deepEqual(server.commands, [fixture("input_label.json")]);
  assert.equal(text(row(app, DECK).querySelector("h3")), "Living room streamer");
  assert.equal(nameOf(app, "Living room streamer").value, "Living room streamer");
  assert.equal(roleOf(app, "Living room streamer").value, "streamer");
  assert.equal(saveOf(app, "Living room streamer").disabled, true);
  // The role alone can change, and the name goes with it; Enter sends too.
  await choose(app, "Living room streamer", "line-in");
  nameOf(app, "Living room streamer").dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, isComposing: true }));
  assert.equal(server.commands.length, 1);
  nameOf(app, "Living room streamer").dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  await rendered(app);
  assert.equal(server.commands[1], '{"v":2,"t":"input_label","input":"endpoint-c/line-1","name":"Living room streamer","role":"line-in"}');
});

test("an emptied, blank or over-long name is not sent", async () => {
  const server = labelsServer([{ input: DECK, name: "Record Deck", role: "line-in" }]);
  const app = await mount(server);
  for (const name of ["", "   ", "x".repeat(65)]) {
    await type(app, "Record Deck", name);
    assert.equal(saveOf(app, "Record Deck").disabled, true);
  }
  assert.equal(text(row(app, DECK).querySelector("[role=status]")), "A name has at most 64 characters, and this one has 65.");
  await type(app, "Record Deck", 'The "Deck" 🎶');
  await click(app, "Save the label of Record Deck");
  assert.deepEqual(server.commands.map((body) => JSON.parse(body).name), ['The "Deck" 🎶']);
});

test("removing a label asks first and sends the empty name", async () => {
  const server = labelsServer([{ input: DECK, name: "Streamer", role: "streamer" }]);
  const app = await mount(server);
  await click(app, "Remove the label Streamer");
  assert.equal(
    text(row(app, DECK).querySelector("[data-remove-question]")),
    `Remove the label Streamer? The input is then called ${DECK}. With no autoplay rule, it no longer plays by itself when its signal appears.`,
  );
  const keep = getByLabel(app, "Keep the label Streamer");
  assert.equal(screen(app).shadowRoot.activeElement, keep);
  const question = screen(app).shadowRoot.getElementById(keep.getAttribute("aria-describedby"));
  assert.match(text(question), /^Remove the label Streamer\?/, "the focused button is read with the question");
  await click(app, "Keep the label Streamer");
  assert.deepEqual(server.commands, []);
  await click(app, "Remove the label Streamer");
  await click(app, "Yes, remove the label Streamer");
  assert.deepEqual(server.commands, [fixture("input_label-clear.json")]);
  assert.equal(text(row(app, DECK).querySelector("h3")), DECK);
  assert.equal(nameOf(app, DECK).value, "");
  assert.equal(roleOf(app, DECK).value, "line-in");
});

test("a label of an input that is not offered can be changed, and removed it leaves the list", async () => {
  const server = labelsServer([ATTIC]);
  const app = await mount(server);
  await type(app, "Attic Deck", "Attic");
  await click(app, "Save the label of Attic Deck");
  assert.equal(text(row(app, GONE).querySelector("h3")), "Attic");
  await click(app, "Remove the label Attic");
  await click(app, "Yes, remove the label Attic");
  assert.deepEqual(rows(app).map((item) => item.dataset.input), [DECK, TV]);
  // The row took its focus with it: the screen's heading has it.
  assert.equal(screen(app).shadowRoot.activeElement?.localName, "h2");
});

test("a refusal is shown on its input alone, with what was typed kept", async () => {
  const server = labelsServer();
  server.answer = () => ({ status: 400, body: fixture("error-input-label-role.json") });
  const app = await mount(server);
  await type(app, DECK, "Mic");
  await click(app, `Save the label of ${DECK}`);
  const { detail } = JSON.parse(fixture("error-input-label-role.json"));
  assert.equal(text(row(app, DECK).querySelector("[role=alert]")), `Refused: ${detail}`);
  assert.equal(text(row(app, TV).querySelector("[role=alert]")), "");
  assert.equal(nameOf(app, DECK).value, "Mic");
  assert.equal(saveOf(app, DECK).disabled, false);
});

test("a state that arrives while a person is typing changes no field they touched", async () => {
  const server = labelsServer();
  const app = await mount(server);
  const input = nameOf(app, DECK);
  input.focus();
  await type(app, DECK, "Rec");
  server.send(house(5, [{ input: DECK, name: "Someone else's", role: "streamer" }]));
  await rendered(app);
  assert.equal(nameOf(app, "Someone else's"), input);
  assert.equal(input.value, "Rec");
  assert.equal(roleOf(app, "Someone else's").value, "streamer", "the role nobody touched follows the server");
  // Put back to what the server has, the field is nobody's again.
  await type(app, "Someone else's", "Someone else's");
  server.send(house(6, [{ input: DECK, name: "Deck", role: "line-in" }]));
  await rendered(app);
  assert.equal(nameOf(app, "Deck").value, "Deck");
});

test("an input that goes while its name is typed stays listed with it, and can still be saved", async () => {
  const server = labelsServer();
  const app = await mount(server);
  const input = nameOf(app, DECK);
  input.focus();
  await type(app, DECK, "Record Deck");
  server.send(house(5, [], [TV]));
  await rendered(app);
  assert.equal(nameOf(app, DECK), input);
  assert.equal(screen(app).shadowRoot.activeElement, input);
  assert.equal(input.value, "Record Deck");
  assert.ok(row(app, DECK).querySelector("[data-absent]"));
  assert.deepEqual(rows(app).map((item) => item.dataset.input), [DECK, TV]);
  await click(app, `Save the label of ${DECK}`);
  assert.equal(JSON.parse(server.commands[0]).name, "Record Deck");
});
