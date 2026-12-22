// The groups region: every saved group, active or not (K59), then every live
// group, one card each (group-card.js), in the order state.js gives them.
//
// Each card is a drop target of the drag gesture (drag.js): a room dropped on
// it joins that group. While a room that is in a group is being dragged, one
// more target is offered: dropping the room there takes it out to play alone.
//
// A live group can go at any moment (another person takes a room out of it).
// When a name to save it under is being typed in its card, or was sent and is
// not answered, the card stays, where it was and marked as no longer a group,
// until the form closes: nothing typed is lost, a refusal is shown at the
// field, and the rooms it had can still be saved.
//
// What a card reports once it may be gone itself (a group deleted, one saved)
// is a line above the cards, which takes the focus the card's button had.

import { LitElement, css, html, nothing } from "lit";
import { repeat } from "lit/directives/repeat.js";

import { groupSaveSubject } from "./group-card.js";

export class ChorusGroups extends LitElement {
  static properties = {
    // The groups as state.js reads them, or null before the first state.
    groups: { attribute: false },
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
    // The groups that went while a name for them was being typed: { group, at },
    // the group as last seen, marked `gone`, and its place in the list.
    _kept: { state: true },
    // What was last done to a group whose card may be gone, or "".
    _said: { state: true },
  };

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
    [data-said]:focus {
      outline: none;
    }
    [data-said]:not(:empty) {
      margin-bottom: var(--surface-gap);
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
    this.inputs = [];
    this.refusals = {};
    this.taken = [];
    this.uses = new Map();
    this._kept = [];
    this._said = "";
    this.moving = null;
    this.over = null;
  }

  // The cards are still the last update's here, so each can be asked whether
  // its form is open.
  willUpdate(changed) {
    if (!this.hasUpdated || !changed.has("groups")) return;
    const now = new Set((this.groups ?? []).map((group) => group.id));
    const kept = [];
    [...this.renderRoot.querySelectorAll("chorus-group-card")].forEach((card, at) => {
      if (card.saving && !now.has(card.group.id)) kept.push({ group: { ...card.group, gone: true }, at });
    });
    this._kept = kept;
  }

  // The groups listed: the server's, and the kept ones where they were.
  _listed() {
    const listed = [...(this.groups ?? [])];
    for (const { group, at } of this._kept) listed.splice(at, 0, group);
    return listed;
  }

  // A card's form has closed: a group that is gone goes now.
  _onClosed(event) {
    this._kept = this._kept.filter(({ group }) => group.id !== event.detail.group);
  }

  // Say what was done, and take the focus, unless a person has moved on to
  // something else meanwhile. Given to the cards as a function: a card that
  // has gone can send no event.
  _say = async (words) => {
    this._said = words;
    await this.updateComplete;
    const active = this.getRootNode().activeElement ?? null;
    if (active !== null && active !== this && active !== document.body) return;
    this.renderRoot.querySelector("[data-said]")?.focus({ preventScroll: true });
  };

  _onSaidBlur() {
    this._said = "";
  }

  render() {
    const groups = this._listed();
    const saved = groups.filter((group) => group.kind === "saved").map(({ id, name }) => ({ id, name }));
    const over = this.over;
    return html`
      <p role="status" data-said tabindex="-1" @blur=${this._onSaidBlur}>${this._said || nothing}</p>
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
              data-drop=${group.gone ? nothing : "group"}
              data-drop-id=${group.gone ? nothing : group.id}
              ?data-over=${over?.kind === "group" && over.id === group.id}
            >
              <chorus-group-card
                .group=${group}
                .inputs=${this.inputs}
                .refusal=${this.refusals[group.id] ?? ""}
                .saveRefusal=${this.refusals[groupSaveSubject(group.id)] ?? ""}
                .saved=${saved}
                .taken=${[...this.taken, ...groups.map((other) => other.id)]}
                .uses=${this.uses.get(group.id) ?? null}
                .say=${this._say}
                @chorus-group-closed=${this._onClosed}
              ></chorus-group-card>
            </li>`,
        )}
      </ul>
      <p data-drop="alone" ?hidden=${!this.moving?.grouped} ?data-over=${over?.kind === "alone"}>
        ${this.moving ? `Drop here to play ${this.moving.name} alone.` : nothing}
      </p>
    `;
  }
}

customElements.define("chorus-groups", ChorusGroups);
