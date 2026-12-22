// Renaming a room (src/room-card.js, src/name-form.js) in the shell over a
// scripted server: the field on the room's card, the one `name` command it
// sends, a refusal in the server's words, and what a person is typing left
// alone by every state that arrives meanwhile.

import assert from "node:assert/strict";
import { afterEach, test } from "node:test";

import { createClient } from "../src/api.js";
import "../src/chorus-app.js";
import { createStore } from "../src/state.js";
import { fakeServer, fakeTimers, settle, stateOf, zone } from "./fake-server.js";
import { getByLabel, queryAllByLabel } from "./label-query.js";

let stores = [];

afterEach(() => {
  for (const store of stores) store.stop();
  stores = [];
  document.body.replaceChildren();
});

const house = (serial, name = "Kitchen", more = {}) => stateOf(serial, [zone("kitchen", { name, ...more }), zone("den")]);

// A scripted server that takes a `name` as the real one does.
function namingServer() {
  const server = fakeServer(house(1));
  server.answer = (body) => {
    server.snapshot = house(server.snapshot.serial + 1, JSON.parse(body).name);
    return { status: 200, body: JSON.stringify(server.snapshot) };
  };
  return server;
}

const refuses = (field, detail) => () => ({ status: 400, body: JSON.stringify({ v: 1, t: "error", field, detail }) });

async function rendered(app) {
  // Twice: an answer closes the form in an update of its own.
  for (let turn = 0; turn < 2; turn += 1) {
    await settle();
    await app.updateComplete;
    const rooms = app.shadowRoot.querySelector("chorus-rooms");
    await rooms.updateComplete;
    for (const card of rooms.shadowRoot.querySelectorAll("chorus-room-card")) {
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

const cardOf = (app, id = "kitchen") =>
  app.shadowRoot.querySelector("chorus-rooms").shadowRoot.querySelector(`li[data-room="${id}"] chorus-room-card`);
const formOf = (app) => cardOf(app).shadowRoot.querySelector("chorus-name-form");
const heading = (app) => cardOf(app).shadowRoot.querySelector("h2").textContent;
const alertOf = (app) => formOf(app).shadowRoot.querySelector("[role=alert]").textContent.trim();
const about = (app) => formOf(app).shadowRoot.querySelector("[role=status]").textContent.trim();
const field = (app, name = "Kitchen") => getByLabel(app, `New name for ${name}`);
const save = (app, name = "Kitchen") => getByLabel(app, `Save the new name of ${name}`);

async function open(app, name = "Kitchen") {
  getByLabel(app, `Rename ${name}`).click();
  await rendered(app);
}
async function type(app, text, name = "Kitchen") {
  const input = field(app, name);
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await rendered(app);
}
async function press(app, key, more = {}) {
  const target = formOf(app).shadowRoot.querySelector("input");
  target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, composed: true, ...more }));
  await rendered(app);
}

test("the card shows no field until Rename is pressed, and Cancel sends nothing", async () => {
  const server = namingServer();
  const app = await mount(server);
  assert.equal(formOf(app), null);
  const button = getByLabel(app, "Rename Kitchen");
  assert.equal(button.getAttribute("aria-expanded"), "false");
  await open(app);
  assert.equal(button.getAttribute("aria-expanded"), "true");
  assert.equal(field(app).value, "Kitchen");
  assert.equal(formOf(app).shadowRoot.activeElement, field(app), "the field has the focus");
  await type(app, "Something else");
  getByLabel(app, "Keep the name Kitchen").click();
  await rendered(app);
  assert.equal(formOf(app), null);
  assert.equal(cardOf(app).shadowRoot.activeElement, button, "and the button has it back");
  assert.deepEqual(server.commands, []);
  // Opened again it starts from the room's name, not from what was given up.
  await open(app);
  assert.equal(field(app).value, "Kitchen");
  await press(app, "Escape");
  assert.equal(formOf(app), null);
});

test("Rename pressed again goes back to the field and loses nothing", async () => {
  const app = await mount(namingServer());
  await open(app);
  await type(app, "Scull");
  const button = getByLabel(app, "Rename Kitchen");
  button.focus();
  button.click();
  await rendered(app);
  assert.equal(field(app).value, "Scull");
  assert.equal(formOf(app).shadowRoot.activeElement, field(app));
});

test("a name with quotes, an emoji and spaces around it is sent once, tidied, and shown when the server has it", async () => {
  const server = namingServer();
  const app = await mount(server);
  await open(app);
  await type(app, '  Ann\'s "big" kitchen 🍳 ');
  save(app).click();
  save(app).click();
  await rendered(app);
  assert.deepEqual(server.commands, ['{"v":1,"t":"name","zone":"kitchen","name":"Ann\'s \\"big\\" kitchen 🍳"}']);
  assert.equal(heading(app), 'Ann\'s "big" kitchen 🍳');
  assert.equal(formOf(app), null, "the field closes once the server has the name");
});

test("Enter saves, and does not while an input method is composing", async () => {
  const server = namingServer();
  const app = await mount(server);
  await open(app);
  await type(app, "台所");
  await press(app, "Enter", { isComposing: true });
  await press(app, "Escape", { isComposing: true });
  assert.deepEqual(server.commands, []);
  assert.ok(formOf(app));
  await press(app, "Enter");
  assert.equal(heading(app), "台所");
  assert.equal(server.commands.length, 1);
});

test("an empty name, the name it has and one over 64 characters are not sent", async () => {
  const server = namingServer();
  const app = await mount(server);
  await open(app);
  for (const text of ["Kitchen", " Kitchen ", "", "   "]) {
    await type(app, text);
    assert.equal(save(app).disabled, true, JSON.stringify(text));
    assert.equal(about(app), "");
    await press(app, "Enter");
  }
  await type(app, "k".repeat(65));
  assert.equal(save(app).disabled, true);
  assert.equal(about(app), "A name has at most 64 characters, and this one has 65.");
  assert.equal(field(app).getAttribute("aria-invalid"), "true");
  await press(app, "Enter");
  assert.deepEqual(server.commands, []);
  await type(app, "k".repeat(64));
  assert.equal(save(app).disabled, false);
  assert.equal(about(app), "");
});

test("a refused name keeps the field, what was typed and the server's words", async () => {
  const server = namingServer();
  const taken = server.answer;
  const app = await mount(server);
  server.answer = refuses("name", "the server's own words");
  await open(app);
  await type(app, "Scullery");
  save(app).click();
  await rendered(app);
  assert.equal(alertOf(app), "Refused: the server's own words");
  assert.equal(field(app).value, "Scullery");
  assert.equal(heading(app), "Kitchen");
  // The card's own line, at its foot, is for its other commands.
  assert.equal(cardOf(app).shadowRoot.querySelector("[role=alert]").textContent.trim(), "");
  // Opened again, the old refusal is not about the new name.
  await press(app, "Escape");
  await open(app);
  assert.equal(alertOf(app), "");
  // And a second try that is taken goes through.
  server.answer = taken;
  await type(app, "Scullery");
  save(app).click();
  await rendered(app);
  assert.equal(heading(app), "Scullery");
  assert.equal(formOf(app), null);
});

test("a state that arrives while a person is typing changes the card and not the field", async () => {
  const server = namingServer();
  const app = await mount(server);
  await open(app);
  const input = field(app);
  await type(app, "Scull");
  server.send(house(5, "Kitchen", { volume: 0.2 }));
  await rendered(app);
  assert.equal(field(app), input, "the field is the element it was");
  assert.equal(input.value, "Scull");
  // Even another client's name for the same room.
  server.send(house(6, "Galley"));
  await rendered(app);
  assert.equal(heading(app), "Galley");
  assert.equal(field(app, "Galley").value, "Scull");
  assert.equal(formOf(app).shadowRoot.activeElement, input);
  assert.deepEqual(server.commands, []);
});

test("what is typed after Save was pressed is not thrown away by the answer", async () => {
  const server = namingServer();
  const app = await mount(server);
  await open(app);
  await type(app, "Scullery");
  save(app).click();
  const input = formOf(app).shadowRoot.querySelector("input");
  input.value = "Scullery two";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await rendered(app);
  assert.equal(heading(app), "Scullery");
  assert.equal(field(app, "Scullery").value, "Scullery two");
  assert.deepEqual(queryAllByLabel(app, "Rename Kitchen"), []);
});
