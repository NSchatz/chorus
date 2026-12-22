// The groups region: every saved group, active or not (K59), then every live
// group, one card each (group-card.js), in the order state.js gives them.
//
// Each card is a drop target of the drag gesture (drag.js): a room dropped on
// it joins that group. While a room that is in a group is being dragged, one
// more target is offered: dropping the room there takes it out to play alone.
//
// A live group can go at any moment (another person takes a room out of it),
// and its card goes with it. When a name to save it under was being typed
// there, a line here says that the group went and that nothing was saved.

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
    // The name of a group that went while it was being saved, or "".
    _gone: { state: true },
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
      color: var(--muted);
      font-size: var(--meta-size);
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
    this._gone = "";
    this.moving = null;
    this.over = null;
  }

  // The cards are still the last update's here, so the one of a group that is
  // no longer listed can be asked. What it says stays until the groups listed
  // change again.
  willUpdate(changed) {
    const before = changed.get("groups");
    if (!before) return;
    const now = new Set((this.groups ?? []).map((group) => group.id));
    if (now.size === before.length && before.every((group) => now.has(group.id))) return;
    const gone = [...this.renderRoot.querySelectorAll("chorus-group-card")].find((card) => !now.has(card.group.id) && card.unsent);
    this._gone = gone?.group.name ?? "";
  }

  render() {
    const groups = this.groups ?? [];
    const saved = groups.filter((group) => group.kind === "saved").map(({ id, name }) => ({ id, name }));
    const over = this.over;
    return html`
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
                .saveRefusal=${this.refusals[groupSaveSubject(group.id)] ?? ""}
                .saved=${saved}
                .taken=${[...this.taken, ...groups.filter((other) => other.id !== group.id).map((other) => other.id)]}
                .uses=${this.uses.get(group.id) ?? null}
              ></chorus-group-card>
            </li>`,
        )}
      </ul>
      <p role="status" data-gone>${this._gone ? `${this._gone} is no longer a group, so it was not saved.` : nothing}</p>
      <p data-drop="alone" ?hidden=${!this.moving?.grouped} ?data-over=${over?.kind === "alone"}>
        ${this.moving ? `Drop here to play ${this.moving.name} alone.` : nothing}
      </p>
    `;
  }
}

customElements.define("chorus-groups", ChorusGroups);
