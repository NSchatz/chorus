// One group: a saved group (always shown, active or not: K59) or a live one.
// Its name, its rooms, a way to take each room out, for a saved group that
// is not active a way to form it, and the group volume (K77, Sonos-style).
//
// The group volume is the server's: `volume` is the figure the state message
// gives for the group (the average of its rooms as the server rounds it),
// and moving the slider asks for a group volume with `group_volume` and
// nothing more. The server scales every room, clamps each to its own limit
// and says what resulted; the card and the room cards then show that. The
// app scales no room and averages nothing, so it has no figure that could
// disagree with the server's.
//
// A group that is formed also shows what it plays and what is playing
// (playing.js). The inputs can be chosen for a live group and for a saved
// group that is active: a `take` naming a saved group that is only partly
// formed would also pull the rest of its rooms in, which is "Group these
// rooms", not a choice of input.
//
// "Save group" on a live group opens a field for a name (name-form.js) and
// sends `group_save` with that name, the rooms playing in it at that moment
// and an identifier made from the name (names.js). The live group goes on as
// it was: the saved one is a definition beside it, and forming it is "Group
// these rooms", because that is a `take` and a person asked only to save.
//
// "Delete group" on a saved group asks first, then sends `group_delete`. While
// an alarm or an autoplay rule plays in the group there is no "Yes": the
// server refuses that delete (docs/control-plane.md), and the question says
// sooner, and by name, what to move first.
//
// The command is sent when the slider is let go, not while it moves: the
// server scales from the rooms' volumes as they stand, so a run of commands
// during one gesture would round the balance away step by step, and passing
// through zero would lose it. As on a room's card, the slider is not moved
// by an update while a person has hold of it, and the figure follows the
// finger meanwhile.

import { LitElement, css, html, nothing } from "lit";

import { groupDeleteCommand, groupSaveCommand, groupVolumeCommand, takeCommand } from "./api.js";
import "./name-form.js";
import { isName, newGroupId } from "./names.js";
import "./playing.js";

/** The subject a live group's `group_save` is sent under: its refusal is shown at the field. */
export const groupSaveSubject = (id) => `save:${id}`;

// Words in a list: "a", "a and b", "a, b and c".
const listed = (words) => (words.length < 2 ? words.join("") : `${words.slice(0, -1).join(", ")} and ${words.at(-1)}`);

const percent = (thousandths) => `${Math.round(thousandths / 10)}%`;

export class ChorusGroupCard extends LitElement {
  static properties = {
    // The group, as state.js reads it: { id, name, kind, active, defined,
    // rooms, volume, source, nowPlaying }. One that groups.js keeps while a
    // name for it is typed, though the server no longer has it, is `gone`.
    group: { attribute: false },
    // The inputs the server offers, as state.js reads them.
    inputs: { attribute: false },
    // The server's words for the last command of this group it refused, or "".
    refusal: { type: String },
    // The same for the last `group_save` of this live group it refused.
    saveRefusal: { type: String },
    // The saved groups there are, [{ id, name }], and every identifier a new
    // one made from this group may not take.
    saved: { attribute: false },
    taken: { attribute: false },
    // What plays in this group by itself (state.js, usesOf), or null.
    uses: { attribute: false },
    // groups.js's way to say what was done once this card may be gone:
    // `say(words)`, or null.
    say: { attribute: false },
    // The slider's position during a drag, in thousandths; null otherwise.
    _dragged: { state: true },
    // Whether the name to save a live group under is being typed, and the id
    // it was last saved under from here, or "".
    _saving: { state: true },
    _savedAs: { state: true },
    // Whether "Delete group" was pressed and waits for its answer.
    _deleting: { state: true },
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
      overflow-wrap: anywhere;
    }
    p,
    ul {
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
      overflow-wrap: anywhere;
      color: var(--muted);
      font-size: var(--meta-size);
    }
    li,
    .row {
      display: flex;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    li span:first-child {
      flex: 1;
      color: var(--fg);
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
    input:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    [data-saves],
    [data-delete-question] {
      margin: var(--surface-gap) var(--reset-margin);
    }
    button[data-delete="yes"] {
      border-color: var(--bad);
      color: var(--bad);
    }
    [role="alert"] {
      color: var(--bad);
    }
  `;

  constructor() {
    super();
    this.group = null;
    this.inputs = [];
    this.refusal = "";
    this.saveRefusal = "";
    this.saved = [];
    this.taken = [];
    this.uses = null;
    this.say = null;
    this._saving = false;
    this._savedAs = "";
    this._deleting = false;
    this._kind = null;
    this._dragged = null;
    this._sliderHeld = false;
  }

  get _slider() {
    return this.renderRoot.querySelector("input[type=range]");
  }

  // A saved group that is deleted while it plays goes on as a live group under
  // the same id, in this same card: what was open was about the other kind.
  willUpdate() {
    if (this.group?.kind === this._kind) return;
    this._kind = this.group?.kind ?? null;
    this._saving = false;
    this._savedAs = "";
    this._deleting = false;
  }

  /** Whether a name for this live group is being typed or waits for its answer: groups.js keeps the card then. */
  get saving() {
    return this._saving;
  }

  // The slider takes the server's group volume unless a person has hold of
  // it; a refusal puts it back at once.
  updated(changed) {
    const slider = this._slider;
    if (!slider || !this.group || this.group.volume === null) return;
    const refused = changed.has("refusal") && Boolean(this.refusal);
    if (refused) this._dragged = null;
    if (!this._sliderHeld || refused) slider.value = String(this.group.volume);
  }

  _ask(body, done) {
    this.dispatchEvent(
      new CustomEvent("chorus-command", { detail: { subject: this.group.id, body, ...(done ? { done } : {}) }, bubbles: true, composed: true }),
    );
  }

  _onSliderFocus() {
    this._sliderHeld = true;
  }

  _onSliderBlur() {
    this._sliderHeld = false;
    this._dragged = null;
    if (this._slider && this.group.volume !== null) this._slider.value = String(this.group.volume);
  }

  _onSliderInput(event) {
    this._dragged = Number(event.target.value);
  }

  // The gesture is over: ask the server for the group volume it ended on.
  _onSliderChange(event) {
    this._dragged = null;
    this._ask(groupVolumeCommand(this.group.id, Number(event.target.value)));
  }

  // Form a saved group: `take` on it moves every one of its rooms into it.
  _onActivate() {
    this._ask(takeCommand(this.group.id));
  }

  // Pressed again while the field is open, it goes back to the field: only
  // "Cancel" and Escape give up what is typed.
  _onSave() {
    if (this._saving) this.renderRoot.querySelector("chorus-name-form")?.focus();
    this._saving = true;
    this._savedAs = "";
  }

  // Save the rooms playing in it now. Its own id is in `taken` too: a
  // definition under it would turn this group into the saved one.
  _onSaveName(event) {
    const { name, done } = event.detail;
    const { id, rooms } = this.group;
    const group = newGroupId(name, this.taken);
    this.dispatchEvent(
      new CustomEvent("chorus-command", {
        detail: {
          subject: groupSaveSubject(id),
          body: groupSaveCommand(group, name, rooms.map((room) => room.id)),
          done: (accepted) => {
            if (accepted) this._savedAs = group;
            const gone = this.group.gone === true;
            done(accepted);
            if (accepted && gone) this.say?.(`Saved as ${name}, listed with the saved groups.`);
          },
        },
        bubbles: true,
        composed: true,
      }),
    );
  }

  _onSaveClose() {
    this._saving = false;
    this.renderRoot.querySelector("[data-save]")?.focus();
    this.dispatchEvent(new CustomEvent("chorus-group-closed", { detail: { group: this.group.id } }));
  }

  // What still plays in this group by itself, in words, or "".
  _usedBy() {
    const quoted = (names) => listed(names.map((name) => `"${name}"`));
    const { alarms = [], inputs = [] } = this.uses ?? {};
    const words = [];
    if (alarms.length > 0) words.push(`the ${alarms.length === 1 ? "alarm" : "alarms"} ${quoted(alarms)}`);
    if (inputs.length > 0) words.push(`the autoplay ${inputs.length === 1 ? "rule" : "rules"} of ${quoted(inputs)}`);
    return words.join(" and ");
  }

  // "Delete group" only asks; "Yes, delete it" alone sends the command. The
  // focus follows: to the question's safe answer, and back. Once the group is
  // deleted this card, or its button, is gone, and the region says so.
  async _onDelete(event) {
    const answer = event.currentTarget.dataset.delete;
    this._deleting = answer === "ask";
    if (answer === "yes" && !this._usedBy()) {
      const { id, name } = this.group;
      this._ask(groupDeleteCommand(id), (accepted) => accepted && this.say?.(`${name} is deleted.`));
    }
    await this.updateComplete;
    this.renderRoot.querySelector(answer === "ask" ? '[data-delete="no"]' : '[data-delete="ask"]')?.focus();
  }

  _onRemove(room) {
    this.dispatchEvent(
      new CustomEvent("chorus-move", {
        detail: { room: room.id, destination: { kind: "alone" } },
        bubbles: true,
        composed: true,
      }),
    );
  }

  // What the line under the name says.
  _kindText() {
    const group = this.group;
    if (group.gone) return "No longer a group. Its rooms can still be saved.";
    if (group.kind === "live") return "Live group";
    if (group.active) return "Saved group, active";
    return group.rooms.length > 0 ? "Saved group, partly formed" : "Saved group, not active";
  }

  // The rooms listed: a saved group's own rooms in its order, then any other
  // room playing in it now; a live group's rooms.
  _listed() {
    const group = this.group;
    const playing = new Set(group.rooms.map((room) => room.id));
    const defined = group.defined ?? [];
    const definedIds = new Set(defined.map((room) => room.id));
    return [
      ...defined.map((room) => ({ ...room, playing: playing.has(room.id) })),
      ...group.rooms.filter((room) => !definedIds.has(room.id)).map((room) => ({ ...room, playing: true })),
    ];
  }

  // The name a live group is saved under, being typed.
  _saveForm() {
    const { name, rooms } = this.group;
    return html`
      <p data-saves>Saves ${listed(rooms.map((room) => room.name))} as a group you can form again.</p>
      <chorus-name-form
        .start=${isName(name) ? name : ""}
        .label=${`Name to save ${name} under`}
        .action=${"Save group"}
        .actionLabel=${`Save ${name} under this name`}
        .cancelLabel=${`Do not save ${name}`}
        .blocked=${rooms.length < 2 ? "A saved group has two rooms or more." : ""}
        .others=${this.saved.map((other) => other.name)}
        .refusal=${this.saveRefusal}
        @chorus-name=${this._onSaveName}
        @chorus-name-close=${this._onSaveClose}
      ></chorus-name-form>
    `;
  }

  // What can be done with the group itself: save a live one, form a saved one
  // that is not active, delete a saved one.
  _manage() {
    const group = this.group;
    if (group.kind === "live") {
      const saved = this.saved.find((other) => other.id === this._savedAs);
      return html`
        ${group.gone
          ? nothing
          : html`<div class="row">
              <button
                type="button"
                data-save
                aria-label="Save ${group.name} as a group"
                aria-expanded=${this._saving ? "true" : "false"}
                @click=${this._onSave}
              >
                Save group
              </button>
            </div>`}
        ${this._saving ? this._saveForm() : nothing}
        <p role="status" data-saved>${saved ? `Saved as ${saved.name}, listed with the saved groups.` : nothing}</p>
      `;
    }
    const usedBy = this._usedBy();
    return html`
      ${this._deleting
        ? html`<p id="question" data-delete-question>
            ${usedBy
              ? `${group.name} is still the place for ${usedBy}. Choose another place first, on the Alarms or the Autoplay screen, then delete it.`
              : `Delete ${group.name}? Its rooms stay as they are and keep playing.`}
          </p>`
        : nothing}
      <div class="row">
        ${group.active || this._deleting
          ? nothing
          : html`<button type="button" aria-label="Group the rooms of ${group.name}" @click=${this._onActivate}>
              Group these rooms
            </button>`}
        ${this._deleting
          ? html`${usedBy
                ? nothing
                : html`<button type="button" data-delete="yes" aria-label="Yes, delete ${group.name}" aria-describedby="question" @click=${this._onDelete}>
                    Yes, delete it
                  </button>`}
              <button type="button" data-delete="no" aria-label="Keep ${group.name}" aria-describedby="question" @click=${this._onDelete}>Keep it</button>`
          : html`<button type="button" data-delete="ask" aria-label="Delete ${group.name}" @click=${this._onDelete}>
              Delete group
            </button>`}
      </div>
    `;
  }

  render() {
    const group = this.group;
    if (!group) return nothing;
    const figure = group.volume === null ? "" : percent(this._dragged ?? group.volume);
    return html`
      <h2>${group.name}</h2>
      <p role=${group.kind === "live" ? "status" : nothing} data-kind=${group.kind} data-active=${group.active === null ? nothing : String(group.active)}>
        ${this._kindText()}
      </p>
      <ul aria-label="Rooms of ${group.name}">
        ${this._listed().map(
          (room) =>
            html`<li data-member=${room.id} data-playing=${String(room.playing)}>
              <span>${room.name}</span>
              ${group.gone
                ? nothing
                : room.playing
                ? html`<button
                    type="button"
                    aria-label="Remove ${room.name} from ${group.name}"
                    @click=${() => this._onRemove(room)}
                  >
                    Remove
                  </button>`
                : html`<span>Not in the group now</span>`}
            </li>`,
        )}
      </ul>
      ${group.source && !group.gone
        ? html`<chorus-playing
            .target=${group.id}
            .name=${group.name}
            .source=${group.source}
            .nowPlaying=${group.nowPlaying}
            .inputs=${this.inputs}
            ?pick=${group.kind === "live" || group.active === true}
          ></chorus-playing>`
        : nothing}
      ${group.volume === null || group.gone
        ? nothing
        : html`<div class="row">
            <label for="volume">Group volume</label>
            <input
              id="volume"
              type="range"
              min="0"
              max="1000"
              step="1"
              aria-label="Group volume for ${group.name}"
              aria-valuetext=${figure}
              @focus=${this._onSliderFocus}
              @blur=${this._onSliderBlur}
              @input=${this._onSliderInput}
              @change=${this._onSliderChange}
            />
            <span class="figure" data-volume>${figure}</span>
          </div>`}
      ${this._manage()}
      <p role="alert">${this.refusal ? `Refused: ${this.refusal}` : nothing}</p>
    `;
  }
}

customElements.define("chorus-group-card", ChorusGroupCard);
