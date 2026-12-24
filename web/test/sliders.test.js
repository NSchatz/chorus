// Every slider of the app under a finger, which gives it no focus (finger.js),
// through the shell and over a scripted server; then what src/sliders.js holds
// of a finger, a mouse, a keyboard and a screen reader on one element.

import assert from "node:assert/strict";
import { afterEach, test } from "node:test";

import { ALARMS_SCREEN } from "../src/alarms.js";
import {
  avTrimCommand,
  bassManagementCommand,
  createClient,
  groupVolumeCommand,
  limitCommand,
  quietHoursCommand,
  soundCommand,
  volumeCommand,
} from "../src/api.js";
import "../src/chorus-app.js";
import { LIMITS_SCREEN } from "../src/limits.js";
import { addressOf } from "../src/routes.js";
import { ANSWER_MS } from "../src/sliders.js";
import { SOUND_SCREEN } from "../src/sound.js";
import { createStore } from "../src/state.js";
import { THEATER_SCREEN } from "../src/theater.js";
import { fakeServer, fakeTimers, settle, stateOf, zone } from "./fake-server.js";
import { Finger } from "./finger.js";
import { getByLabel } from "./label-query.js";

let stores = [];

afterEach(() => {
  for (const store of stores) store.stop();
  stores = [];
  document.body.replaceChildren();
  history.replaceState(null, "", "/");
});

// --- every slider of the app --------------------------------------------------

const SOUND = { bass: 0, treble: 0, loudness: false, night: false, speech: false, tv_upmix: "off" };
const BASS = { crossover_hz: 80, sub_level_db: 0, sub_polarity: "normal", active: true };
const NIGHT = { days: ["sat"], start: "22:00", end: "07:00", limit: 250 };
const quiet = (limit) => [{ ...NIGHT, limit: limit / 1000, active: false }];

// A house that has them all: a room with a limit, a quiet-hours window and a
// sub, in a saved group that plays. `room` is what its zone says beyond that.
const house = (serial, room = {}, groupVolume = 0.5) =>
  stateOf(
    serial,
    [
      zone("living", {
        name: "Living Room",
        group: "downstairs",
        limit: 1,
        effective_limit: 1,
        quiet: quiet(250),
        quiet_enabled: true,
        bond: [{ endpoint: "sub", role: "LFE" }],
        sound: SOUND,
        av_trim_ms: 0,
        bass_management: BASS,
        ...room,
      }),
      zone("den", { group: "downstairs" }),
    ],
    {
      groups: [{ id: "downstairs", kind: "saved", zones: ["living", "den"], volume: groupVolume, source: "stream" }],
      saved_groups: [{ id: "downstairs", name: "Downstairs", zones: ["living", "den"], active: true }],
      chimes: ["bell"],
    },
  );

// The app at `address`, over a server that answers a command only when the
// test says so: `asked` is what has been asked for, `answer(state)` the answer.
async function open(server, address = "") {
  history.replaceState(null, "", `/app/${address}`);
  const asked = [];
  let release;
  const fetch = async (url, options) => {
    if (String(url).endsWith("api/command")) {
      asked.push(options.body);
      await new Promise((resolve) => (release = resolve));
    }
    return server.fetch(url, options);
  };
  const store = createStore(createClient({ fetch, base: server.base, timers: fakeTimers() }));
  stores.push(store);
  const app = document.createElement("chorus-app");
  app.store = store;
  document.body.append(app);
  store.start();
  await settle();
  const answer = async (state) => {
    server.answer = () => ({ status: 200, body: JSON.stringify(state) });
    release();
    await settle();
  };
  return { app, asked, answer };
}

const percent = (value) => `${Math.round(value / 10)}%`;
const signed = (unit, places = 0) => (value) => `${value > 0 ? "+" : ""}${value.toFixed(places)} ${unit}`;
const ofRoom = (screen) => addressOf(screen, { room: "living" });

// `held(value)` is the house with the slider at `value`, in the slider's own
// unit, and `says` that value in the words beside it.
const SLIDERS = [
  {
    label: "Volume for Living Room",
    held: (value) => [{ volume: value / 1000 }],
    says: percent,
    drag: [440, 520, 610],
    command: volumeCommand("living", 610),
  },
  {
    label: "Group volume for Downstairs",
    held: (value) => [{}, value / 1000],
    says: percent,
    drag: [440, 520, 610],
    command: groupVolumeCommand("downstairs", 610),
  },
  {
    label: "Volume limit for Living Room",
    address: ofRoom(LIMITS_SCREEN),
    held: (value) => [{ limit: value / 1000 }],
    says: percent,
    drag: [440, 520, 610],
    command: limitCommand("living", 610),
  },
  {
    label: "Limit of window 1 for Living Room",
    address: ofRoom(LIMITS_SCREEN),
    held: (value) => [{ quiet: quiet(value) }],
    says: percent,
    drag: [440, 520, 610],
    command: quietHoursCommand("living", [{ ...NIGHT, limit: 610 }]),
  },
  {
    label: "Bass for Living Room",
    address: ofRoom(SOUND_SCREEN),
    held: (value) => [{ sound: { ...SOUND, bass: value } }],
    says: signed("dB"),
    drag: [1, 3, 4],
    command: soundCommand("living", { bass: 4 }),
  },
  {
    label: "Treble for Living Room",
    address: ofRoom(SOUND_SCREEN),
    held: (value) => [{ sound: { ...SOUND, treble: value } }],
    says: signed("dB"),
    drag: [-1, -3, -4],
    command: soundCommand("living", { treble: -4 }),
  },
  {
    label: "A/V trim for Living Room",
    address: ofRoom(THEATER_SCREEN),
    held: (value) => [{ av_trim_ms: value }],
    says: signed("ms"),
    drag: [10, 25, 40],
    command: avTrimCommand("living", 40),
  },
  {
    label: "Crossover for Living Room",
    address: ofRoom(THEATER_SCREEN),
    held: (value) => [{ bass_management: { ...BASS, crossover_hz: value } }],
    says: (value) => `${value} Hz`,
    drag: [90, 100, 120],
    command: bassManagementCommand("living", { crossover_hz: 120 }),
  },
  {
    label: "Sub level for Living Room",
    address: ofRoom(THEATER_SCREEN),
    held: (value) => [{ bass_management: { ...BASS, sub_level_db: value } }],
    says: signed("dB", 2),
    drag: [-1, -2.5, -3.5],
    command: bassManagementCommand("living", { sub_level_db: -350 }),
  },
];

for (const { label, address, held, says, drag, command } of SLIDERS) {
  test(`"${label}" follows a finger, asks once for where it is let go, and stays there until the server has answered`, async () => {
    const [first, second, last] = drag;
    // Where the slider is, and what is said beside it.
    const shown = () => [slider.value, slider.getAttribute("aria-valuetext")];
    const server = fakeServer(house(1, ...held(first)));
    const { app, asked, answer } = await open(server, address);
    const slider = getByLabel(app, label);
    assert.deepEqual(shown(), [String(first), says(first)]);

    const finger = new Finger(slider);
    for (const value of [second, last]) {
      finger.to(value);
      await settle();
      assert.deepEqual(shown(), [String(value), says(value)], "it is under the finger");
    }
    // Another client changes the same thing in the middle of it.
    server.send(house(2, ...held(first)));
    await settle();
    assert.deepEqual(shown(), [String(last), says(last)], "an update does not take it from the finger");
    assert.deepEqual(asked, [], "nothing is asked for on the way");

    finger.lift();
    await settle();
    assert.deepEqual(asked, [command]);
    assert.deepEqual(shown(), [String(last), says(first)], "let go it stays, and the figure is the server's");
    server.send(house(3, ...held(second)));
    await settle();
    assert.deepEqual(shown(), [String(last), says(second)], "whatever other change comes before the answer");

    // The answer is less than was asked for: the server's word is what stands.
    await answer(house(4, ...held(second)));
    assert.deepEqual(shown(), [String(second), says(second)]);
    server.send(house(5, ...held(first)));
    await settle();
    assert.deepEqual(shown(), [String(first), says(first)], "and it follows the server again");
    assert.deepEqual(asked, [command]);
  });
}

// The two that show no value of the server's: a draft's.
const DRAFTS = [
  {
    label: "Alarm volume",
    address: addressOf(ALARMS_SCREEN),
    // An alarm is saved under a name.
    first(app) {
      const name = getByLabel(app, "Alarm name");
      name.value = "wake";
      name.dispatchEvent(new Event("input", { bubbles: true }));
    },
    save: "Save alarm",
    sent: (body) => JSON.parse(body).volume,
  },
  {
    label: "Limit of the new window for Living Room",
    address: ofRoom(LIMITS_SCREEN),
    first() {},
    save: "Add window for Living Room",
    sent: (body) => JSON.parse(body).windows.at(-1).limit,
  },
];

for (const { label, address, first, save, sent } of DRAFTS) {
  test(`"${label}" follows a finger, and a scroll of the page that starts on it leaves the draft as it was`, async () => {
    const { app, asked } = await open(fakeServer(house(1)), address);
    first(app);
    const slider = getByLabel(app, label);
    const shown = () => [slider.value, slider.getAttribute("aria-valuetext")];
    const finger = new Finger(slider);
    finger.to(350);
    finger.to(420);
    await settle();
    assert.deepEqual(shown(), ["420", "42%"]);
    finger.lift();
    await settle();
    assert.deepEqual(shown(), ["420", "42%"]);

    const scrolling = new Finger(slider, 950);
    scrolling.scroll();
    await settle();
    scrolling.leave();
    await settle();
    assert.deepEqual(shown(), ["420", "42%"]);
    assert.deepEqual(asked, [], "a draft asks for nothing");
    getByLabel(app, save).click();
    await settle();
    assert.deepEqual(asked.map(sent), [0.42]);
  });
}

// --- one element ----------------------------------------------------------------

// An element of the app by itself, what it asks for, and a way to answer that.
async function mount(name, room) {
  const element = document.createElement(name);
  element.room = room;
  document.body.append(element);
  await element.updateComplete;
  const asked = [];
  element.addEventListener("chorus-command", ({ detail }) => asked.push(detail));
  return { element, bodies: () => asked.map(({ body }) => body), done: (at) => asked[at].done?.(true) };
}

const living = (volume) => ({ id: "living", name: "Living Room", volume, muted: false, bond: [] });
async function card(volume = 400) {
  const mounted = await mount("chorus-room-card", living(volume));
  const { element } = mounted;
  const slider = getByLabel(element, "Volume for Living Room");
  // The server's volume, as a state message brings it.
  const server = async (now) => {
    element.room = living(now);
    await element.updateComplete;
  };
  const shown = async () => {
    // Drawn, and drawn again where that asked for it, as a refusal does.
    while (!(await element.updateComplete));
    return [slider.value, element.shadowRoot.querySelector("[data-volume]").textContent];
  };
  return { ...mounted, slider, server, shown };
}
const volumes = (...values) => values.map((value) => volumeCommand("living", value));

test("a tap on the track asks for the volume there", async () => {
  const { bodies, slider, shown } = await card();
  new Finger(slider, 250).lift();
  assert.deepEqual(bodies(), volumes(250));
  assert.deepEqual(await shown(), ["250", "40%"]);
});

test("a finger resting on the slider holds it, moved or not", async () => {
  const { bodies, slider, server, shown } = await card();
  const finger = new Finger(slider);
  await server(100);
  assert.deepEqual(await shown(), ["400", "10%"]);
  finger.lift();
  assert.deepEqual(await shown(), ["100", "10%"]);
  assert.deepEqual(bodies(), []);
});

test("a finger that goes back to where the slider stood asks for nothing", async () => {
  const { bodies, slider, server, shown } = await card();
  const finger = new Finger(slider, 600);
  await server(250);
  finger.to(400);
  finger.lift();
  assert.deepEqual(await shown(), ["250", "25%"]);
  assert.deepEqual(bodies(), []);
});

test("a finger that scrolls the page, or that the system takes, asks for nothing, wherever on the slider it was", async () => {
  const { bodies, slider, server, shown } = await card();
  const scrolling = new Finger(slider, 900);
  assert.deepEqual(await shown(), ["900", "90%"], "the browser moves the thumb before it knows");
  scrolling.scroll();
  assert.deepEqual(await shown(), ["400", "40%"]);
  // The server's volume moves before the finger leaves, and the browser says `change`.
  await server(300);
  scrolling.leave();
  assert.deepEqual(await shown(), ["300", "30%"]);

  const taken = new Finger(slider);
  taken.to(700);
  taken.taken();
  assert.deepEqual(await shown(), ["300", "30%"]);
  await server(350);
  assert.deepEqual(await shown(), ["350", "35%"], "nothing holds it now");
  assert.deepEqual(bodies(), []);
});

test("a finger that scrolls the page leaves a slider that is held as it was: one that waits for its answer, or has the focus", async () => {
  const { bodies, done, slider, server, shown } = await card();
  const scroll = async () => {
    const finger = new Finger(slider, 900);
    finger.scroll();
    finger.leave();
    return shown();
  };
  new Finger(slider, 600).lift();
  assert.deepEqual(await scroll(), ["600", "40%"]);
  await server(600);
  done(0);
  assert.deepEqual(await shown(), ["600", "60%"]);
  slider.focus();
  await server(300);
  assert.deepEqual(await scroll(), ["600", "30%"]);
  assert.deepEqual(bodies(), volumes(600));
});

test("a finger that stops a page still scrolling chooses no volume, unless it goes on to drag", async () => {
  const { bodies, slider, shown } = await card();
  const stopping = new Finger(slider, 900, { stops: true });
  assert.deepEqual(await shown(), ["400", "40%"]);
  stopping.lift();
  assert.deepEqual(await shown(), ["400", "40%"]);
  assert.deepEqual(bodies(), []);

  const dragging = new Finger(slider, 900, { stops: true });
  dragging.to(800);
  assert.deepEqual(await shown(), ["800", "80%"]);
  dragging.to(300);
  dragging.lift();
  assert.deepEqual(bodies(), volumes(300));
  assert.deepEqual(await shown(), ["300", "40%"]);
});

test("two fingers on two sliders each move their own, and each is asked for by itself", async () => {
  const room = (bass, treble) => ({ id: "living", name: "Living Room", sound: { ...SOUND, bass, treble } });
  const { element, bodies, done } = await mount("chorus-room-sound", room(0, 0));
  const bass = getByLabel(element, "Bass for Living Room");
  const treble = getByLabel(element, "Treble for Living Room");
  const shown = async () => {
    await element.updateComplete;
    return [bass.value, treble.value];
  };
  const one = new Finger(bass, 2);
  const two = new Finger(treble, -2);
  one.to(3);
  two.to(-4);
  element.room = room(8, 8);
  assert.deepEqual(await shown(), ["3", "-4"]);

  one.lift();
  assert.deepEqual(bodies(), [soundCommand("living", { bass: 3 })]);
  element.room = room(3, 8);
  done(0);
  assert.deepEqual(await shown(), ["3", "-4"], "the answer to one leaves the other under its finger");
  element.room = room(1, 8);
  assert.deepEqual(await shown(), ["1", "-4"]);
  two.lift();
  assert.deepEqual(bodies().slice(1), [soundCommand("living", { treble: -4 })]);
  element.room = room(1, -4);
  done(1);
  assert.deepEqual(await shown(), ["1", "-4"]);
});

test("a second drag before the answer to the first is held until its own", async () => {
  const { bodies, done, slider, server, shown } = await card();
  new Finger(slider, 600).lift();
  new Finger(slider, 200).lift();
  assert.deepEqual(bodies(), volumes(600, 200));
  await server(600);
  done(0);
  assert.deepEqual(await shown(), ["200", "60%"]);
  await server(150);
  done(1);
  assert.deepEqual(await shown(), ["150", "15%"]);
});

test("a refusal puts the slider back, from under a finger too, which goes on from there", async () => {
  const { element, bodies, done, slider, server, shown } = await card();
  new Finger(slider, 600).lift();
  assert.deepEqual(await shown(), ["600", "40%"]);
  element.refusal = "there is no zone 'living'";
  assert.deepEqual(await shown(), ["400", "40%"]);
  done(0);
  await server(350);
  assert.deepEqual(await shown(), ["350", "35%"]);

  const finger = new Finger(slider, 700);
  element.refusal = "";
  assert.deepEqual(await shown(), ["700", "70%"]);
  element.refusal = "the mute was refused";
  assert.deepEqual(await shown(), ["350", "35%"]);
  finger.to(500);
  assert.deepEqual(await shown(), ["500", "50%"]);
  finger.lift();
  assert.deepEqual(bodies(), volumes(600, 500));
});

test("an answer that never comes is waited for so long and no longer", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { done, slider, server, shown } = await card();
  new Finger(slider, 600).lift();
  t.mock.timers.tick(ANSWER_MS - 1);
  assert.deepEqual(await shown(), ["600", "40%"]);
  t.mock.timers.tick(1);
  assert.deepEqual(await shown(), ["400", "40%"]);
  await server(300);
  assert.deepEqual(await shown(), ["300", "30%"]);

  // The answer comes after all, while the slider waits for another.
  new Finger(slider, 700).lift();
  done(0);
  assert.deepEqual(await shown(), ["700", "30%"]);
  t.mock.timers.tick(ANSWER_MS);
  assert.deepEqual(await shown(), ["300", "30%"]);
});

test("a card taken off the page under a finger asks for nothing, and is the server's when it is back", async () => {
  const { element, bodies, slider, server, shown } = await card();
  const finger = new Finger(slider, 600);
  element.remove();
  // A browser goes on telling the slider of the finger.
  finger.to(700);
  finger.to(800);
  finger.lift();
  assert.deepEqual(bodies(), []);
  document.body.append(element);
  await server(300);
  assert.deepEqual(await shown(), ["300", "30%"]);
  new Finger(slider, 500).lift();
  assert.deepEqual(bodies(), volumes(500), "asked for once");
});

// A key's step, and a screen reader's: the browser moves the slider and lets it
// go at once, and the page is drawn in between.
async function step({ slider, shown }, by) {
  slider.value = String(Number(slider.value) + by);
  slider.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
  await shown();
  slider.dispatchEvent(new Event("change", { bubbles: true }));
}

test("a keyboard's focus holds the slider, each step asks and starts from the one before, and leaving gives it back", async () => {
  const mounted = await card();
  const { bodies, done, slider, server, shown } = mounted;
  slider.focus();
  for (let press = 0; press < 3; press += 1) await step(mounted, 10);
  assert.deepEqual(bodies(), volumes(410, 420, 430));
  await server(430);
  done(2);
  assert.deepEqual(await shown(), ["430", "43%"]);
  await server(100);
  assert.deepEqual(await shown(), ["430", "10%"], "no update moves it from under the keys");
  await step(mounted, 10);
  assert.deepEqual(bodies().slice(3), volumes(440));
  // Answered or not.
  slider.blur();
  assert.deepEqual(await shown(), ["100", "10%"]);
});

test("a screen reader's step, which may give no focus, is asked for", async () => {
  const mounted = await card();
  const { bodies, done, server, shown } = mounted;
  await step(mounted, -50);
  assert.deepEqual(bodies(), volumes(350));
  assert.deepEqual(await shown(), ["350", "40%"]);
  await server(350);
  done(0);
  assert.deepEqual(await shown(), ["350", "35%"]);
});

test("a mouse drags the slider and keeps it by the focus it gives, and its other buttons do not hold it", async () => {
  const { bodies, done, slider, server, shown } = await card();
  const mouse = (type, button = 0) =>
    slider.dispatchEvent(new PointerEvent(type, { bubbles: true, composed: true, pointerType: "mouse", button }));
  // The right button opens a menu, and its release is the menu's.
  mouse("pointerdown", 2);
  await server(410);
  assert.deepEqual(await shown(), ["410", "41%"]);

  mouse("pointerdown");
  slider.focus();
  for (const value of [500, 600]) {
    slider.value = String(value);
    slider.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    assert.deepEqual(await shown(), [String(value), `${value / 10}%`]);
  }
  await server(100);
  assert.deepEqual(await shown(), ["600", "60%"]);
  mouse("pointerup");
  slider.dispatchEvent(new Event("change", { bubbles: true }));
  assert.deepEqual(bodies(), volumes(600));
  await server(550);
  done(0);
  assert.deepEqual(await shown(), ["600", "55%"], "held by its focus, and the figure says what the server has");
  slider.blur();
  assert.deepEqual(await shown(), ["550", "55%"]);
});
