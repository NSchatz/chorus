// The live test of the inputs screen (`make web-live`): the app's own
// elements, navigation and state layer, in node under happy-dom with no
// browser, against a real chorus-server.
//
// The input is a real one: an endpoint's session offers its line-in
// (endpoint.js). The screen is opened from the home, the input is labelled,
// its session ends and the label stays, and the label is removed, each step
// through the screen and read back from the server's own `GET /api/state`.
//
// CHORUS_SERVER_BIN names the built chorus-server; tools/web.sh refuses to
// run this file without it.

import assert from "node:assert/strict";
import { after, before, test } from "node:test";

import { createClient } from "../src/api.js";
import "../src/chorus-app.js";
import { createStore } from "../src/state.js";
import { getByLabel, queryAllByLabel } from "../test/label-query.js";
import { offerLineIn } from "./endpoint.js";
import { startHouse, until } from "./house.js";

const ENDPOINT = "live-test-amp";
const INPUT = `${ENDPOINT}/line-1`;
const NAME = 'Live "Test" Deck';

let house;
let endpoint;
let store;
let app;

const screen = () => app.shadowRoot.querySelector("chorus-inputs");
const rows = () => [...(screen()?.shadowRoot.querySelectorAll("li[data-input]") ?? [])].map((row) => row.dataset.input);
const labels = async () => (await house.state()).input_labels ?? [];
const there = (label) => () => queryAllByLabel(app, label).length;

function set(control, type, value) {
  control.value = value;
  control.dispatchEvent(new Event(type, { bubbles: true }));
}

before(async () => {
  assert.ok(process.env.CHORUS_SERVER_BIN, "CHORUS_SERVER_BIN names a built chorus-server");
  // `--slots`: a server lists an endpoint's line-in only when it has slots
  // to play one in (as live/playing.live.js starts it).
  house = await startHouse(["kitchen", "den"], { extra: ["--slots", "4"] });
  store = createStore(createClient({ base: `${house.origin}/` }));
  app = document.createElement("chorus-app");
  app.store = store;
  document.body.append(app);
  store.start();
});

after(async () => {
  store?.stop();
  app?.remove();
  await endpoint?.stop();
  await house?.stop();
});

test("the inputs screen opens from the home and lists the input a real endpoint offers", async () => {
  await until("the link on the home", there("Inputs and their names"), 1);
  getByLabel(app, "Inputs and their names").click();
  await until("the inputs screen", () => Boolean(screen()), true);
  assert.equal(location.hash, "#/inputs");
  await until("the screen with no input", () => Boolean(screen().shadowRoot.querySelector("[data-none]")), true);
  const [, port] = await house.said(/chorus-server: listening on=\S*?:(\d+)/);
  endpoint = await offerLineIn({ host: "127.0.0.1", port: Number(port), endpoint: ENDPOINT });
  await until("the input on the screen", rows, [INPUT]);
});

test("a label is saved, kept while the input is away, and removed, as /api/state has it", async () => {
  set(getByLabel(app, `Name of input ${INPUT}`), "input", NAME);
  set(getByLabel(app, `What is wired to input ${INPUT}`), "change", "streamer");
  await until("the save button", () => getByLabel(app, `Save the label of ${INPUT}`).disabled, false);
  getByLabel(app, `Save the label of ${INPUT}`).click();
  await until("the label on the server", labels, [{ input: INPUT, name: NAME, role: "streamer" }]);
  await until("the label on the screen", there(`Name of input ${NAME}`), 1);

  await endpoint.stop();
  endpoint = null;
  await until("the inputs on the server", async () => (await house.state()).inputs, []);
  await until("the input, not offered", () => Boolean(screen().shadowRoot.querySelector("[data-absent]")), true);
  assert.deepEqual(rows(), [INPUT]);

  getByLabel(app, `Remove the label ${NAME}`).click();
  await until("the question", there(`Yes, remove the label ${NAME}`), 1);
  getByLabel(app, `Yes, remove the label ${NAME}`).click();
  await until("the labels on the server", labels, []);
  await until("the screen with no input", rows, []);
});
