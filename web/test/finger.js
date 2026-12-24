// A finger on a slider, as a browser tells a page of it. It gives the slider no
// focus, which a keyboard does, and a mouse in most browsers. What comes, and in
// what order, is Chromium 156's, read off a page driven with touch events on
// 2026-12-24:
//
//   it lands            pointerdown, touchstart, and an `input` where the slider
//                       did not stand under it already: the thumb jumps to it
//   it drags            an `input` for each place
//   it is lifted        pointerup, touchend, and a `change` where the slider then
//                       stands elsewhere than before the finger came
//   it scrolls instead  pointercancel; when it leaves, touchend and that `change`
//   the system takes it pointercancel, touchcancel, and no `change`
//
// The touchstart of a finger that lands on a page still scrolling by itself, and
// stops it, cannot be cancelled. Every other one can.
//
// happy-dom moves no slider by itself, so a move here writes the slider's value,
// as the browser does before it says `input`.

export class Finger {
  /** Land on `slider` where it stands at `value`. `stops`: the page was still scrolling. */
  constructor(slider, value = slider.value, { stops = false } = {}) {
    this._slider = slider;
    this._before = slider.value;
    this._pointer("pointerdown");
    this._touch("touchstart", !stops);
    if (String(value) !== slider.value) this.to(value);
  }

  _pointer(type) {
    this._slider.dispatchEvent(new PointerEvent(type, { bubbles: true, composed: true, pointerId: 5, pointerType: "touch", isPrimary: true })); // prettier-ignore
  }

  _touch(type, cancelable = true) {
    this._slider.dispatchEvent(new Event(type, { bubbles: true, composed: true, cancelable }));
  }

  /** Drag the slider to `value`. */
  to(value) {
    this._slider.value = String(value);
    this._slider.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
  }

  /** Let go. */
  lift() {
    this._pointer("pointerup");
    this.leave();
  }

  /** Go on to scroll the page. */
  scroll() {
    this._pointer("pointercancel");
  }

  /** Leave the glass, after a scroll. */
  leave() {
    this._touch("touchend");
    if (this._slider.value !== this._before) this._slider.dispatchEvent(new Event("change", { bubbles: true }));
  }

  /** Taken by the system: a call, a gesture of its own. */
  taken() {
    this._pointer("pointercancel");
    this._touch("touchcancel", false);
  }
}
