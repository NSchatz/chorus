// The groups region: every saved group, active or not (K59), then every live
// group, one card each (group-card.js), in the order state.js gives them.
//
// Each card is a drop target of the drag gesture (drag.js): a room dropped on
// it joins that group. While a room that is in a group is being dragged, one
// more target is offered: dropping the room there takes it out to play alone.
//
// "Save group" on a live group's card opens a form here, under the cards
// (name-form.js), and the form owns what it saves: the rooms that were in the
// group when it was opened. They are named above the field and are exactly
// what `group_save` carries. The form follows no group, because a live group
// has no lasting identity: rooms join and leave it, it dissolves, and the
// server gives its id to the next one. So nothing that happens to the groups
// closes the form, changes its rooms or loses what is typed. To save other
// rooms, press "Save group" again: it opens a form for those.
//
// The live group goes on as it was. The saved one is a definition beside it,
// and forming it is "Group these rooms", because that is a `take` and a
// person asked only to save.
//
// What was done to a group whose card may be gone (deleted, saved) is said
// above the cards. That line takes the focus only when the focus was lost
// with the control that had it.

import { LitElement, css, html, nothing } from "lit";
import { repeat } from "lit/directives/repeat.js";

import { groupSaveCommand } from "./api.js";
import { focusIsLost } from "./focus.js";
import { wordList } from "./group-card.js";
import "./name-form.js";
import { isName, newGroupId } from "./names.js";

// The subject one form's `group_save` is sent under: its refusal is shown at
// its field.
const saveSubject = (key) => `save:${key}`;

const sameRooms = (some, others) => some.length === others.length && some.every((room) => others.some((other) => other.id === room.id));

export class ChorusGroups extends LitElement {
  static properties = {
    // The groups as state.js reads them, or null before the first state.
    groups: { attribute: false },
    // The house's rooms, [{ id, name }]: what a form's rooms are called now.
    rooms: { attribute: false },
    // The inputs the server offers, as state.js reads them.
    inputs: { attribute: false },
    // Refusal words by group id.
    refusals: { attribute: false },
    // The identifiers no new saved group may take, and what plays in each
    // group by itself (state.js: takenGroupIds, usesOf).
    taken: { attribute: false },
    uses: { attribute: false },
    // The room being dragged, { id, name, grouped }, or null.
    moving: { attribute: false },
    // The destination under the pointer during a drag (grouping.js), or null.
    over: { attribute: false },
    // The open forms: { key, rooms, saved }, the rooms the group each was
    // opened for had then, and whether its save has just been accepted.
    _forms: { state: true },
    // What was last done, { words, focused }, or null.
    _said: { state: true },
  };

  // How long a line that did not take the focus stays.
  static NOTICE_MS = 10_000;

  static styles = css`
    :host {
      display: block;
    }
    ul {
      display: flex;
      flex-direction: column;
      gap: var(--surface-gap);
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
    }
    p {
      margin: var(--reset-margin);
      overflow-wrap: anywhere;
      color: var(--muted);
      font-size: var(--meta-size);
    }
    /* It holds the focus so that what follows it is next, and is no control. */
    [data-said-here]:focus {
      outline: none;
    }
    [data-said]:not(:empty),
    [data-said-here] {
      margin-bottom: var(--surface-gap);
    }
    section {
      margin-top: var(--surface-gap);
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
      overflow-wrap: anywhere;
    }
    h2 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
    }
    [data-drop="alone"] {
      display: flex;
      align-items: center;
      min-height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) dashed var(--border);
      border-radius: var(--surface-radius);
    }
    [hidden] {
      display: none;
    }
    [data-over] {
      outline: var(--focus-ring-width) solid var(--accent);
      outline-offset: var(--focus-ring-offset);
    }
  `;

  constructor() {
    super();
    this.groups = null;
    this.rooms = [];
    this.inputs = [];
    this.refusals = {};
    this.taken = [];
    this.uses = new Map();
    this._forms = [];
    this._opened = 0;
    this._said = null;
    this._quiet = undefined;
    this.moving = null;
    this.over = null;
  }

  // --- the forms -----------------------------------------------------------

  // One form for each set of rooms: asked for again, it is gone back to.
  async _onSave(event) {
    const { rooms } = event.detail;
    let form = this._forms.find((open) => sameRooms(open.rooms, rooms));
    if (!form) {
      this._opened += 1;
      form = { key: String(this._opened), rooms: rooms.map((room) => ({ id: room.id, name: room.name })) };
      this._forms = [...this._forms, form];
    }
    await this.updateComplete;
    this.renderRoot.querySelector(`[data-form="${form.key}"] chorus-name-form`)?.focus();
  }

  // The identifier is none that a room or any group has, the live ones
  // included: a definition under a live group's own id would turn that group
  // into the saved one.
  _onName(form, event) {
    const { name, done } = event.detail;
    const group = newGroupId(name, [...this.taken, ...(this.groups ?? []).map((other) => other.id)]);
    const body = groupSaveCommand(group, name, form.rooms.map((room) => room.id));
    this.dispatchEvent(
      new CustomEvent("chorus-command", {
        detail: {
          subject: saveSubject(form.key),
          body,
          done: (accepted) => {
            // Read while `done` closes the form. One that stays open, because
            // a person typed on, has not saved what it holds now.
            form.saved = accepted;
            done(accepted);
            form.saved = false;
            if (accepted) this._say(`Saved as ${name}, listed with the saved groups.`);
          },
        },
        bubbles: true,
        composed: true,
      }),
    );
  }

  // Given up, the focus goes back to the button for the same rooms, or, when
  // no group has them now, to a line that says what became of the form.
  async _onClose(form) {
    this._forms = this._forms.filter((open) => open !== form);
    if (form.saved) return;
    await this.updateComplete;
    const card = [...this.renderRoot.querySelectorAll("chorus-group-card")].find(
      ({ group }) => group.kind === "live" && sameRooms(group.rooms, form.rooms),
    );
    if (card) card.focusSave();
    else this._say(`${this._namesIn(form).join(" + ")} was not saved.`);
  }

  // What the form's rooms are called now, or were when it was opened for a
  // room that has gone since.
  _namesIn(form) {
    return form.rooms.map(({ id, name }) => this.rooms?.find((room) => room.id === id)?.name ?? name);
  }

  // --- what was done -------------------------------------------------------

  // Say what was done. The state that came with the answer is held by now and
  // is painted before the next task, so whether the focus was lost with a
  // card is known then. If it was, the line takes it and is read for that; if
  // not, it is announced where a person is, and goes by itself. It is never
  // both, which would read it twice. Given to the cards as a function: a card
  // that has gone can send no event.
  _say = async (words) => {
    clearTimeout(this._quiet);
    await new Promise((resolve) => setTimeout(resolve, 0));
    if (!this.isConnected) return;
    const focused = focusIsLost();
    this._said = { words, focused };
    await this.updateComplete;
    if (focused) this.renderRoot.querySelector("[data-said-here]")?.focus({ preventScroll: true });
    else this._quiet = setTimeout(() => (this._said = null), ChorusGroups.NOTICE_MS);
  };

  disconnectedCallback() {
    super.disconnectedCallback();
    clearTimeout(this._quiet);
    this._said = null;
  }

  // The focused line goes when the focus moves on, and not when the browser's
  // window alone loses it.
  _onSaidBlur(event) {
    if (event.target !== this.renderRoot.activeElement) this._said = null;
  }

  _form(form, saved, groups) {
    const together = groups.some((group) => group.kind === "live" && sameRooms(group.rooms, form.rooms));
    const names = this._namesIn(form);
    const name = names.join(" + ");
    return html`
      <section data-form=${form.key} aria-label="Save ${name}">
        <h2>Save ${name}</h2>
        <p data-saves>Saves ${wordList(names)} as a group you can form again.</p>
        <p role="status" data-apart>
          ${together ? nothing : "These rooms are no longer a live group of their own. They can still be saved."}
        </p>
        <chorus-name-form
          .start=${isName(name) ? name : ""}
          .label=${`Name to save ${name} under`}
          .action=${"Save group"}
          .actionLabel=${`Save ${name} under this name`}
          .cancelLabel=${`Do not save ${name}`}
          .blocked=${form.rooms.length < 2 ? "A saved group has two rooms or more." : ""}
          .others=${saved}
          .refusal=${this.refusals[saveSubject(form.key)] ?? ""}
          @chorus-name=${(event) => this._onName(form, event)}
          @chorus-name-close=${() => this._onClose(form)}
        ></chorus-name-form>
      </section>
    `;
  }

  render() {
    const groups = this.groups ?? [];
    const saved = groups.filter((group) => group.kind === "saved").map((group) => group.name);
    const over = this.over;
    return html`
      <p role="status" data-said>${this._said && !this._said.focused ? this._said.words : nothing}</p>
      ${this._said?.focused
        ? html`<p data-said-here tabindex="-1" @blur=${this._onSaidBlur}>${this._said.words}</p>`
        : nothing}
      ${this.groups !== null && groups.length === 0
        ? html`<p data-empty>No groups yet. Drag a room onto another room to play them together.</p>`
        : nothing}
      <ul>
        ${repeat(
          groups,
          (group) => group.id,
          (group) =>
            html`<li
              data-group=${group.id}
              data-drop="group"
              data-drop-id=${group.id}
              ?data-over=${over?.kind === "group" && over.id === group.id}
            >
              <chorus-group-card
                .group=${group}
                .inputs=${this.inputs}
                .refusal=${this.refusals[group.id] ?? ""}
                .uses=${this.uses.get(group.id) ?? null}
                .say=${this._say}
                @chorus-group-save=${this._onSave}
              ></chorus-group-card>
            </li>`,
        )}
      </ul>
      ${repeat(
        this._forms,
        (form) => form.key,
        (form) => this._form(form, saved, groups),
      )}
      <p data-drop="alone" ?hidden=${!this.moving?.grouped} ?data-over=${over?.kind === "alone"}>
        ${this.moving ? `Drop here to play ${this.moving.name} alone.` : nothing}
      </p>
    `;
  }
}

customElements.define("chorus-groups", ChorusGroups);
