// One room: its name, its bonded set with each member's channel role, its
// volume and its mute, and where it plays: alone, or in a group.
//
// Everything it shows is the room as the server last said it (state.js); the
// card keeps no value of its own. A volume or mute change is asked for with a
// `chorus-command` event carrying the control message, and the card changes
// when the state that resulted comes back.
//
// The one thing held back from the server's state is the slider's position
// while a person has hold of it: Lit patches the card in place, so an update
// never replaces the slider, and while the slider has focus an update does
// not move it either. The figure beside it follows the finger during a drag
// and otherwise says the server's volume, so the two never disagree in
// silence; the slider takes the server's value again when it loses focus, and
// at once when the server refuses a command.

//
// While the room is alone it also shows what it plays and what is playing,
// and offers the server's inputs (playing.js); a room in a group is shown
// that on the group's card, where a choice is the whole group's.
//
// Moving the room has two paths to the same commands (grouping.js). The
// handle beside the name is what the drag gesture picks the room up by
// (drag.js, Pointer Events: `touch-action: none` keeps a finger on it from
// scrolling the page instead). The "Plays with" list is the path with no
// drag, for a keyboard, a switch or a screen reader: it says where the room
// is as the server has it, and choosing another place asks for the move.
// Pressing the handle without dragging it goes to that list.
//
// "Rename" opens a field for the room's name under the head (name-form.js)
// and nothing of it is sent until "Save name". The name is the room's alone:
// its id, which groups, alarms and addresses use, stays.
//
// The "Sound" and "Limits" links open the room's sound screen (sound.js) and
// its volume limit and quiet hours (limits.js): each a link to that screen's
// address, which the shell opens as an entry of the browser's history
// (routes.js); "Correction" opens its room correction (room-correction.js)
// the same way. A room with a TV input or a theater set has a "Theater" link
// too, to its A/V trim, TV autoplay, TV upmix and bass management
// (theater.js); a room with neither has none.

import { LitElement, css, html, nothing } from "lit";

import { muteCommand, roomNameCommand, volumeCommand } from "./api.js";
import { placeOfValue } from "./grouping.js";
import "./name-form.js";
import "./playing.js";
import { addressOf } from "./routes.js";
import { LIMITS_SCREEN } from "./limits.js";
import { CORRECTION_SCREEN } from "./room-correction.js";
import { SOUND_SCREEN } from "./sound.js";
import { THEATER_SCREEN } from "./theater.js";

/** The subject a room's `name` is sent under: its refusal is shown at the field. */
export const roomNameSubject = (id) => `name:${id}`;

// The channel roles of docs/protocol.md's channel map, as words.
export const ROLE_NAMES = {
  FL: "Front left",
  FR: "Front right",
  FC: "Centre",
  LFE: "Subwoofer",
  BL: "Rear left",
  BR: "Rear right",
  SL: "Surround left",
  SR: "Surround right",
};

const percent = (thousandths) => `${Math.round(thousandths / 10)}%`;

export class ChorusRoomCard extends LitElement {
  static properties = {
    // The room, as state.js reads it: { id, name, volume, muted, bond,
    // source, nowPlaying }.
    room: { attribute: false },
    // The inputs the server offers, as state.js reads them.
    inputs: { attribute: false },
    // The server's words for the last command of this room it refused, or "".
    refusal: { type: String },
    // The same for the last name of this room it refused.
    nameRefusal: { type: String },
    // The places the room can play, [{ value, label }], and the one it is in
    // now (grouping.js: placesFor, placeOf).
    places: { attribute: false },
    place: { type: String },
    // The slider's position during a drag, in thousandths; null otherwise.
    _dragged: { state: true },
    // Whether the room's name is being typed.
    _naming: { state: true },
  };

  static styles = css`
    :host {
      display: block;
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
    }
    h2 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
    }
    /* The name and the room's controls. In a narrow card (a phone, a kiosk's
     * sizes) the controls that do not fit beside the name take a further
     * line: the card is never wider than its column. */
    .head {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
    }
    /* A name that is one long word takes a line of its own and breaks in it;
     * the words of any other stay whole. */
    .head h2 {
      flex: 1;
      max-width: 100%;
      overflow-wrap: break-word;
    }
    .handle {
      cursor: grab;
      touch-action: none;
      user-select: none;
    }
    select {
      flex: 1;
      min-width: var(--shrink-min);
      height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    h3 {
      margin: var(--reset-margin);
      color: var(--muted);
      font-size: var(--meta-size);
    }
    ul {
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
      color: var(--muted);
      font-size: var(--meta-size);
    }
    .row {
      display: flex;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    label {
      min-width: var(--label-min-width);
    }
    /* The slider keeps a width a finger can travel: in a narrow card, or at
     * the kiosk's sizes, the row wraps and the slider takes a line. */
    .row {
      flex-wrap: wrap;
    }
    input[type="range"] {
      flex: 1 1 var(--slider-min-width);
      min-width: var(--slider-min-width);
      height: var(--control-size);
      margin: var(--reset-margin);
      accent-color: var(--accent);
    }
    .figure {
      min-width: var(--figure-min-width);
      font-family: var(--face-figure);
      text-align: end;
    }
    button {
      min-width: var(--control-basis);
      height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    button[aria-pressed="true"] {
      background: var(--control-selected-fill);
      color: var(--control-selected-ink);
    }
    button:disabled {
      color: var(--control-disabled-ink);
    }
    /* A link to a further screen is a control like the buttons beside it. */
    a {
      display: inline-flex;
      box-sizing: border-box;
      align-items: center;
      justify-content: center;
      min-width: var(--control-basis);
      min-height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      text-decoration: none;
    }
    a:focus-visible,
    input:focus-visible,
    select:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    [role="alert"] {
      margin: var(--reset-margin);
      color: var(--bad);
    }
  `;

  constructor() {
    super();
    this.room = null;
    this.inputs = [];
    this.refusal = "";
    this.nameRefusal = "";
    this._naming = false;
    this.places = [];
    this.place = "alone";
    this._dragged = null;
    this._sliderHeld = false;
  }

  get _slider() {
    return this.renderRoot.querySelector("input[type=range]");
  }

  // The slider takes the server's volume unless a person has hold of it. A
  // refusal overrides that: the command did not happen, and the control goes
  // back to what the server still holds.
  updated(changed) {
    // The list says where the server has the room, after every update.
    const list = this._list;
    if (list) list.value = this.place;
    const slider = this._slider;
    if (!slider || this.room.volume === null) return;
    const refused = changed.has("refusal") && Boolean(this.refusal);
    if (refused) this._dragged = null;
    if (!this._sliderHeld || refused) slider.value = String(this.room.volume);
  }

  _ask(body) {
    this.dispatchEvent(
      new CustomEvent("chorus-command", { detail: { room: this.room.id, body }, bubbles: true, composed: true }),
    );
  }

  _onSliderFocus() {
    this._sliderHeld = true;
  }

  _onSliderBlur() {
    this._sliderHeld = false;
    this._dragged = null;
    if (this.room.volume !== null) this._slider.value = String(this.room.volume);
  }

  _onSliderInput(event) {
    this._dragged = Number(event.target.value);
  }

  // The gesture is over: ask for the volume it ended on.
  _onSliderChange(event) {
    this._dragged = null;
    this._ask(volumeCommand(this.room.id, Number(event.target.value)));
    // Back to the server's volume: a state that says the same paints nothing.
    this.requestUpdate();
  }

  get _list() {
    return this.renderRoot.querySelector("select");
  }

  // Ask for the move, and put the list back on where the room is: it follows
  // when the state that resulted comes back, and stays if the server refuses.
  _onPlace(event) {
    const value = event.target.value;
    event.target.value = this.place;
    if (value === this.place) return;
    const destination = placeOfValue(value);
    if (!destination) return;
    this.dispatchEvent(
      new CustomEvent("chorus-move", { detail: { room: this.room.id, destination }, bubbles: true, composed: true }),
    );
  }

  // The handle pressed and not dragged (a click, Enter or Space): the path
  // with no drag is the list.
  _onHandle() {
    this._list?.focus();
  }

  _onMute() {
    this._ask(muteCommand(this.room.id, !this.room.muted));
  }

  // Pressed again while the field is open, it goes back to the field: only
  // "Cancel" and Escape give up what is typed.
  _onRename() {
    if (this._naming) this.renderRoot.querySelector("chorus-name-form")?.focus();
    this._naming = true;
  }

  _onName(event) {
    const { name, done } = event.detail;
    this.dispatchEvent(
      new CustomEvent("chorus-command", {
        detail: { subject: roomNameSubject(this.room.id), body: roomNameCommand(this.room.id, name), done },
        bubbles: true,
        composed: true,
      }),
    );
  }

  // The field goes, and the focus it had goes back to the button that opened it.
  _onNameClose() {
    this._naming = false;
    this.renderRoot.querySelector("[data-rename]")?.focus();
  }

  render() {
    const room = this.room;
    if (!room) return nothing;
    const figure = room.volume === null ? "Unavailable" : percent(this._dragged ?? room.volume);
    return html`
      <div class="head">
        <h2>${room.name}</h2>
        <button
          type="button"
          class="handle"
          data-drag-room=${room.id}
          aria-label="Move ${room.name}"
          title="Drag onto a room or a group, or press to choose from the list"
          @click=${this._onHandle}
        >
          Move
        </button>
        <button
          type="button"
          data-rename
          aria-label="Rename ${room.name}"
          aria-expanded=${this._naming ? "true" : "false"}
          @click=${this._onRename}
        >
          Rename
        </button>
        <a href=${addressOf(SOUND_SCREEN, { room: room.id })} data-route aria-label="Sound for ${room.name}">Sound</a>
        <a href=${addressOf(LIMITS_SCREEN, { room: room.id })} data-route aria-label="Limits for ${room.name}">Limits</a>
        <a href=${addressOf(CORRECTION_SCREEN, { room: room.id })} data-route aria-label="Correction for ${room.name}">Correction</a>
        ${room.theater?.offered
          ? html`<a href=${addressOf(THEATER_SCREEN, { room: room.id })} data-route aria-label="Theater for ${room.name}">Theater</a>`
          : nothing}
      </div>
      ${this._naming
        ? html`<chorus-name-form
            .start=${room.name}
            .held=${room.name}
            .label=${`New name for ${room.name}`}
            .actionLabel=${`Save the new name of ${room.name}`}
            .cancelLabel=${`Keep the name ${room.name}`}
            .refusal=${this.nameRefusal}
            @chorus-name=${this._onName}
            @chorus-name-close=${this._onNameClose}
          ></chorus-name-form>`
        : nothing}
      ${room.bond.length === 0
        ? nothing
        : html`
            <h3 id="bond">Bonded set</h3>
            <ul aria-labelledby="bond">
              ${room.bond.map(
                (member) =>
                  html`<li data-endpoint=${member.endpoint} data-role=${member.role}>
                    ${ROLE_NAMES[member.role] ?? member.role}: ${member.name}
                  </li>`,
              )}
            </ul>
          `}
      ${room.source
        ? html`<chorus-playing
            .target=${room.id}
            .name=${room.name}
            .source=${room.source}
            .nowPlaying=${room.nowPlaying}
            .inputs=${this.inputs}
            pick
          ></chorus-playing>`
        : nothing}
      <div class="row">
        <label for="volume">Volume</label>
        ${room.volume === null
          ? nothing
          : html`<input
              id="volume"
              type="range"
              min="0"
              max="1000"
              step="1"
              aria-label="Volume for ${room.name}"
              aria-valuetext=${figure}
              @focus=${this._onSliderFocus}
              @blur=${this._onSliderBlur}
              @input=${this._onSliderInput}
              @change=${this._onSliderChange}
            />`}
        <span class="figure" data-volume>${figure}</span>
      </div>
      <div class="row">
        <button
          type="button"
          aria-label="Mute ${room.name}"
          aria-pressed=${room.muted === true ? "true" : "false"}
          ?disabled=${room.muted === null}
          @click=${this._onMute}
        >
          Mute
        </button>
        <span data-mute>${room.muted === null ? "Unavailable" : room.muted ? "Muted" : "Not muted"}</span>
      </div>
      <div class="row">
        <label for="place">Plays with</label>
        <select id="place" aria-label="Group for ${room.name}" @change=${this._onPlace}>
          ${this.places.map(
            (place) => html`<option value=${place.value} ?selected=${place.value === this.place}>${place.label}</option>`,
          )}
        </select>
      </div>
      <p role="alert">${this.refusal ? `Refused: ${this.refusal}` : nothing}</p>
    `;
  }
}

customElements.define("chorus-room-card", ChorusRoomCard);
