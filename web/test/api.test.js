// The API client (src/api.js) against a scripted server: the command bodies
// are the catalog's bytes, a refusal is the server's words, and the event
// stream is read whole whatever way its bytes arrive and opened again when
// it ends or goes silent.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import {
  TONE_DB,
  soundCommand,
  RETRY_MS,
  SILENCE_MS,
  createClient,
  groupDeleteCommand,
  groupSaveCommand,
  groupVolumeCommand,
  inputLabelCommand,
  joinCommand,
  muteCommand,
  roomNameCommand,
  takeCommand,
  volumeCommand,
  volumeLiteral,
} from "../src/api.js";
import { fakeServer, fakeTimers, settle, stateOf, zone } from "./fake-server.js";

const fixture = (name) => readFileSync(new URL(`../../fixtures/control/${name}`, import.meta.url), "utf8").trim();

function clientOf(server, timers = fakeTimers()) {
  return createClient({ fetch: server.fetch, base: server.base, timers });
}

test("a volume is written with exactly three fractional digits", () => {
  assert.equal(volumeLiteral(500), "0.500");
  assert.equal(volumeLiteral(0), "0.000");
  assert.equal(volumeLiteral(1000), "1.000");
  assert.equal(volumeLiteral(7), "0.007");
  assert.equal(volumeLiteral(1200), "1.000");
  assert.equal(volumeLiteral(-3), "0.000");
});

test("the join, take and group volume commands are the catalog's own bytes", () => {
  assert.equal(joinCommand("kitchen", "study"), fixture("v2/join.json"));
  assert.equal(takeCommand("kitchen"), fixture("v2/take.json"));
  assert.equal(groupVolumeCommand("downstairs", 400), fixture("v2/group_volume.json"));
});

test("the volume and mute commands are the catalog's own bytes", () => {
  assert.equal(volumeCommand("kitchen", 500), fixture("volume.json"));
  assert.equal(muteCommand("kitchen", true), fixture("mute.json"));
  assert.equal(muteCommand("den", false), '{"v":1,"t":"mute","zone":"den","muted":false}');
});

test("the name, group save, group delete and input label commands are the catalog's own bytes", () => {
  assert.equal(roomNameCommand("kitchen", "Kitchen"), fixture("name.json"));
  assert.equal(groupSaveCommand("downstairs", "Downstairs #1", ["kitchen", "living"]), fixture("v2/group_save.json"));
  assert.equal(groupDeleteCommand("downstairs"), fixture("v2/group_delete.json"));
  assert.equal(inputLabelCommand("endpoint-c/line-1", "Living room streamer", "streamer"), fixture("v2/input_label.json"));
  assert.equal(inputLabelCommand("endpoint-c/line-1", ""), fixture("v2/input_label-clear.json"));
  // The catalog takes an empty name with the role "line-in" alone.
  assert.equal(inputLabelCommand("endpoint-c/line-1", "", "streamer"), fixture("v2/input_label-clear.json"));
  // A quote, a backslash, a space and an emoji are a name like any other.
  const name = 'The "Den" \\ 🎧 up';
  assert.equal(JSON.parse(roomNameCommand("den", name)).name, name);
  assert.equal(roomNameCommand("den", '"🎧"'), '{"v":1,"t":"name","zone":"den","name":"\\"🎧\\""}');
  assert.equal(JSON.parse(groupSaveCommand("den-2", name, ["den", "study"])).name, name);
  assert.equal(JSON.parse(inputLabelCommand("a/line-1", name)).name, name);
});

test("the sound command is the catalog's own bytes, and carries only the fields it is given", () => {
  assert.equal(
    soundCommand("living", { speech: true, night: true, loudness: false, treble: -2, bass: 3 }),
    fixture("v2/sound.json"),
  );
  assert.equal(soundCommand("kitchen", { night: true }), fixture("v2/sound-partial.json"));
  assert.equal(soundCommand("den", { bass: -10 }), '{"v":2,"t":"sound","zone":"den","bass":-10}');
  assert.equal(soundCommand("den", { treble: 0 }), '{"v":2,"t":"sound","zone":"den","treble":0}');
  assert.equal(soundCommand("den", { loudness: false }), '{"v":2,"t":"sound","zone":"den","loudness":false}');
  // A tone is a whole dB inside the catalog's range: the slider gives nothing else.
  assert.deepEqual(TONE_DB, { min: -10, max: 10 });
  assert.equal(soundCommand("den", { bass: 14 }), '{"v":2,"t":"sound","zone":"den","bass":10}');
});

test("an accepted command resolves to the state that resulted", async () => {
  const server = fakeServer(stateOf(4, [zone("kitchen")]));
  const result = await clientOf(server).command(volumeCommand("kitchen", 250));
  assert.deepEqual(server.commands, ['{"v":1,"t":"volume","zone":"kitchen","volume":0.250}']);
  assert.equal(result.ok, true);
  assert.equal(result.state.serial, 4);
});

test("a refused command resolves to the server's refusal text", async () => {
  const server = fakeServer(stateOf(1, []));
  const detail = "there is no zone 'attic'; the zones configured on this server are kitchen";
  server.answer = () => ({ status: 400, body: JSON.stringify({ v: 1, t: "error", field: "zone", detail }) });
  assert.deepEqual(await clientOf(server).command(muteCommand("attic", true)), { ok: false, refusal: detail, field: "zone" });

  // A refusal that is not a catalog message says its own text, and one with
  // no text its status.
  server.answer = () => ({ status: 403, body: "the Origin header names another server\n" });
  assert.equal((await clientOf(server).command("{}")).refusal, "the Origin header names another server");
  server.answer = () => ({ status: 503, body: "" });
  assert.equal((await clientOf(server).command("{}")).refusal, "the server answered 503");
});

test("a command to a server that cannot be reached says so and does not throw", async () => {
  const client = createClient({
    fetch: async () => {
      throw new TypeError("fetch failed");
    },
    base: "http://chorus.test/",
    timers: fakeTimers(),
  });
  assert.deepEqual(await client.command("{}"), { ok: false, refusal: "the server could not be reached" });
});

test("the event stream delivers each state message, however its bytes are cut", async () => {
  const server = fakeServer();
  const seen = [];
  const statuses = [];
  const close = clientOf(server).events({
    onState: (state) => seen.push(state.serial),
    onStatus: (status) => statuses.push(status),
  });
  await settle();
  assert.equal(server.streams, 1);
  assert.deepEqual(statuses, []);

  const first = `data: ${JSON.stringify(stateOf(1, [zone("kitchen")]))}\n\n`;
  server.write(first.slice(0, 20));
  await settle();
  assert.deepEqual(seen, []);
  server.write(first.slice(20));
  // The keepalive comment, then two events in one chunk, one with CRLF.
  server.write(`: keepalive\n\ndata: ${JSON.stringify(stateOf(2, []))}\r\n\r\ndata: ${JSON.stringify(stateOf(3, []))}\n\n`);
  await settle();
  assert.deepEqual(seen, [1, 2, 3]);
  assert.deepEqual([...new Set(statuses)], ["live"]);
  close();
});

test("a line end cut in two between chunks is one line end, whichever kind it is", async () => {
  // One state over several data lines, so a line end taken twice is a blank
  // line in the middle of the event and ends it early.
  const lines = JSON.stringify(stateOf(1, [zone("kitchen")]), null, 1).split("\n");
  for (const end of ["\r\n", "\n", "\r"]) {
    const event = `${lines.map((line) => `data: ${line}`).join(end)}${end}${end}`;
    for (let cut = 1; cut < event.length; cut += 1) {
      const server = fakeServer();
      const seen = [];
      const close = clientOf(server).events({ onState: (state) => seen.push(state.serial) });
      await settle();
      server.write(event.slice(0, cut));
      await settle();
      server.write(event.slice(cut));
      await settle();
      close();
      assert.deepEqual(seen, [1], `${JSON.stringify(end)} cut at ${cut}: ${JSON.stringify(event.slice(cut - 4, cut + 4))}`);
    }
  }
});

test("a stream the server closes is reported lost and opened again", async () => {
  const server = fakeServer();
  const timers = fakeTimers();
  const seen = [];
  const statuses = [];
  const close = clientOf(server, timers).events({
    onState: (state) => seen.push(state.serial),
    onStatus: (status) => statuses.push(status),
  });
  await settle();
  server.send(stateOf(1, []));
  await settle();
  server.drop();
  await settle();
  assert.deepEqual(statuses, ["live", "lost"]);
  assert.equal(server.streams, 1);

  timers.fire(RETRY_MS);
  await settle();
  assert.equal(server.streams, 2);
  server.send(stateOf(2, []));
  await settle();
  assert.deepEqual(seen, [1, 2]);
  assert.deepEqual(statuses, ["live", "lost", "live"]);

  // Closed for good: nothing more is opened.
  close();
  await settle();
  timers.fire(RETRY_MS);
  await settle();
  assert.equal(server.streams, 2);
  assert.equal(timers.pending(RETRY_MS), 0);
  assert.equal(timers.pending(SILENCE_MS), 0);
});

test("a stream that goes silent is reported lost and opened again", async () => {
  const server = fakeServer();
  const timers = fakeTimers();
  const statuses = [];
  const close = clientOf(server, timers).events({ onState: () => {}, onStatus: (status) => statuses.push(status) });
  await settle();
  server.send(stateOf(1, []));
  await settle();
  assert.equal(timers.pending(SILENCE_MS), 1);

  // Nothing arrives, not even the keepalive, for the whole of the bound.
  timers.fire(SILENCE_MS);
  await settle();
  assert.deepEqual(statuses, ["live", "lost"]);
  timers.fire(RETRY_MS);
  await settle();
  assert.equal(server.streams, 2);
  close();
});
