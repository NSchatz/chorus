// The sliders of one element: who has hold of each, and what it is let go at.
//
// A slider stands at the value the element gives for it, and every update puts
// it there, except while a person has hold of it (docs/decisions/0185, decision
// 5). A person has hold of it
//
//   while it has the focus, which a keyboard gives it, and a mouse in most
//     browsers. Losing the focus gives it back at once;
//   from a finger, or a mouse's button, coming down on it until it leaves. A
//     finger gives a slider no focus: held by the focus alone, each update put
//     the slider back under the finger, and a drag ended where it had begun;
//   from then until what was asked for is answered, or the slider would jump to
//     the old value for as long as the answer takes. An answer that does not
//     come is waited for ANSWER_MS, and no longer.
//
// While a person moves it `at(id)` is where it is, for the figure beside it. Once
// it is let go the figure is the server's again: a value asked for is not one the
// server holds.
//
// Not every finger on a slider chooses a value. A page is scrolled by fingers that
// come down anywhere, and a slider's thumb jumps to one as it lands. After two
// kinds the slider goes back to where it stood, and nothing is asked for:
//
//   one that goes on to scroll the page. The browser takes it from the slider,
//     with `pointercancel`, and still says `change` when it leaves;
//   one that stops a page still scrolling by itself. The browser says so by a
//     `touchstart` that cannot be cancelled, which only a listener that is not
//     passive can tell. Dragged on from there it is a finger like any other.
//
// Which events come, and in what order, was read off Chromium 156 driven with
// touch events on 2026-12-24; web/test/finger.js has it. A drag along a slider
// stayed the slider's, two fingers on two of them too, and one up or down the
// page's, with `touch-action: pan-y` and without, so no style says it.

/** How long a slider that was let go waits for its answer. ASSUMED, not measured. */
export const ANSWER_MS = 10_000;

const HEARD = ["focus", "blur", "pointerdown", "touchstart", "input", "pointerup", "pointercancel", "change"];

export class Sliders {
  /**
   * @param {import("lit").LitElement} host the element whose sliders they are
   * @param {object} options
   * @param {(slider: HTMLInputElement) => (number | string | null | undefined)} options.value
   *   the value a slider stands at, in its own unit; null or undefined where
   *   there is none, and the slider is left as it is
   * @param {(slider: HTMLInputElement, value: number, done: () => void) => void} options.ask
   *   ask for the value a slider was let go at; `done` is called once that is
   *   answered and the answer is held
   */
  constructor(host, { value, ask }) {
    this._host = host;
    this._value = value;
    this._ask = ask;
    this._holds = new Map();
    host.addController(this);
  }

  /** Where the slider with this id is while a person moves it, or null. */
  at(id) {
    return this._holds.get(this._host.renderRoot?.querySelector(`#${id}`))?.at ?? null;
  }

  /** Every slider back to its value, whoever has hold of it: what was asked for is refused. */
  putBack() {
    for (const [slider, hold] of this._holds) {
      if (hold.at !== null) this._host.requestUpdate();
      hold.at = null;
      this._write(slider, hold);
    }
  }

  // --- what Lit calls: this is a reactive controller of the element ---

  hostUpdated() {
    for (const slider of this._host.renderRoot.querySelectorAll("input[type=range]")) {
      const hold = this._hold(slider);
      const held = hold.focused || hold.down || hold.at !== null || hold.waiting !== null;
      if (!held) this._write(slider, hold);
    }
  }

  // Out of the page nobody has hold of anything.
  hostDisconnected() {
    for (const hold of this._holds.values()) clearTimeout(hold.waiting);
    this._holds.clear();
  }

  // --- one slider ---

  // What is known of a slider:
  //   focused, down  whether it has the focus, and a finger or a button on it
  //   stopping       whether that finger came down to stop the page
  //   at             where a person has moved it, not let go yet; or null
  //   from           where it stood before that, or was last let go at
  //   waiting        the timer of the answer it waits for, or null
  _hold(slider) {
    let hold = this._holds.get(slider);
    if (!hold) {
      hold = { focused: false, down: false, stopping: false, at: null, from: slider.value, waiting: null };
      this._holds.set(slider, hold);
      for (const type of HEARD) slider.addEventListener(type, this);
    }
    return hold;
  }

  // `from` is read back: the browser rounds what is written to the slider's step.
  _write(slider, hold) {
    const value = this._value(slider) ?? null;
    if (value === null) return;
    slider.value = String(value);
    hold.from = slider.value;
  }

  handleEvent(event) {
    const slider = event.currentTarget;
    // A finger's events go on coming to a slider that has left the page.
    if (!slider.isConnected) return;
    const hold = this._hold(slider);
    switch (event.type) {
      case "focus":
        hold.focused = true;
        break;
      case "blur":
        clearTimeout(hold.waiting);
        Object.assign(hold, { focused: false, down: false, at: null, waiting: null });
        break;
      case "pointerdown":
        // A mouse's other buttons move no slider.
        if (event.button === 0) hold.down = true;
        break;
      case "touchstart":
        hold.stopping = !event.cancelable;
        break;
      case "input":
        if (hold.stopping) slider.value = hold.from;
        else hold.at = Number(slider.value);
        hold.stopping = false;
        break;
      case "pointercancel":
        slider.value = hold.from;
        Object.assign(hold, { down: false, stopping: false, at: null });
        break;
      case "pointerup":
      case "change":
        this._letGo(slider, hold);
        break;
    }
    this._host.requestUpdate();
  }

  // A drag ends with `pointerup` and then `change`, a step of a key or a screen
  // reader with `change` alone, and a drag back to where it began with no
  // `change` at all. So the first of the two that comes lets go, and there is
  // nothing left for the other to ask for.
  _letGo(slider, hold) {
    Object.assign(hold, { down: false, stopping: false, at: null });
    if (slider.value === hold.from) return;
    hold.from = slider.value;
    clearTimeout(hold.waiting);
    // Only the last question holds the slider: `done` of one before it, or of
    // one that was given up, changes nothing.
    const done = () => {
      if (hold.waiting !== timer) return;
      clearTimeout(timer);
      hold.waiting = null;
      this._host.requestUpdate();
    };
    const timer = setTimeout(done, ANSWER_MS);
    hold.waiting = timer;
    this._ask(slider, Number(slider.value), done);
  }
}
