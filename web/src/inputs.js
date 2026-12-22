// The house's inputs and their labels: what a person calls each input, and
// what is wired to it (docs/control-plane.md: the `input_label` command and
// the state's `inputs` and `input_labels`; docs/inputs.md, "A streamer on a
// line-in").
//
// It is one of the app's further screens and registers itself with the
// navigation (routes.js) at `#/inputs`; the home links to it.
//
// It lists every input the server offers now and every one that has a label
// and is not offered now: a label is the house's configuration and is kept
// while its speaker is away, so it can be changed and removed then too. An
// input that goes while a person is typing its label stays listed with what
// was typed.
//
// The catalog's command replaces an input's whole label, so the name and the
// role are one draft, and nothing of it is sent until "Save label". "Remove
// label" asks first, then sends the empty name that removes it. What is typed
// is kept until the server has taken it: a new state changes no field a
// person has touched, and a refusal is shown under the input it was for.

import { LitElement, css, html, nothing } from "lit";
import { repeat } from "lit/directives/repeat.js";

import { INPUT_ROLES, inputLabelCommand } from "./api.js";
import { focusIsLost } from "./focus.js";
import { isName, nameProblem, tidyName } from "./names.js";
import { registerScreen } from "./routes.js";
import { namedInputsOf } from "./state.js";

/** The subject an input's label commands are sent under: its refusals are shown on its row. */
export const inputSubject = (input) => `input:${input}`;

const ROLE_NAMES = { "line-in": "Line-in", streamer: "Network streamer" };
const KIND_NAMES = { optical: "Optical", hdmi_arc: "HDMI ARC" };

export class ChorusInputs extends LitElement {
  static properties = {
    // The inputs (state.js, namedInputsOf), or null before a state has been read.
    inputs: { attribute: false },
    // The server's words for the last refused command, by subject.
    refusals: { attribute: false },
    // What a person has changed and the server has not taken, by input id:
    // { name, role }, either of them absent when it was not touched.
    _drafts: { state: true },
    // The input whose "Remove label" was pressed and waits for its answer.
    _removing: { state: true },
  };

  // The input whose label was removed from here, until it is painted: it may
  // have left the list, and the focus with it.
  _removed = null;

  static styles = css`
    :host {
      display: block;
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
    }
    h2,
    h3 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
      overflow-wrap: anywhere;
    }
    h2:focus {
      outline: none;
    }
    h3 {
      font-size: var(--body-size);
    }
    p {
      margin: var(--reset-margin);
      overflow-wrap: anywhere;
      color: var(--muted);
      font-size: var(--meta-size);
    }
    [data-id] {
      font-family: var(--font-mono);
      overflow-wrap: anywhere;
    }
    [data-remove-question] {
      margin-top: var(--surface-gap);
    }
    [data-problem] {
      color: var(--warn);
    }
    ul {
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
    }
    li {
      margin-top: var(--surface-gap);
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
    }
    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
      margin-top: var(--surface-gap);
    }
    label {
      min-width: var(--label-min-width);
    }
    button,
    select,
    input {
      box-sizing: border-box;
      min-width: var(--control-basis);
      min-height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    select,
    input {
      flex: 1 1 var(--control-basis);
      min-width: var(--shrink-min);
    }
    button:disabled {
      color: var(--control-disabled-ink);
    }
    button[data-remove="yes"] {
      border-color: var(--bad);
      color: var(--bad);
    }
    select:focus-visible,
    input:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    [role="alert"] {
      color: var(--bad);
      font-size: var(--body-size);
    }
  `;

  constructor() {
    super();
    this.inputs = null;
    this.refusals = {};
    this._drafts = {};
    this._removing = null;
  }

  // A question about a label that has gone goes with it.
  willUpdate(changed) {
    if (!changed.has("inputs") || this._removing === null) return;
    if (this._input(this._removing).name === null) this._removing = null;
  }

  // The list says what is chosen, after every update: an option's `selected`
  // is only where a list starts.
  updated() {
    if (this._removed !== null && this._input(this._removed).name === null) {
      const listed = this._listed().some((input) => input.id === this._removed);
      this._removed = null;
      if (!listed && focusIsLost()) this.renderRoot.querySelector("h2")?.focus({ preventScroll: true });
    }
    for (const list of this.renderRoot.querySelectorAll("select[data-input]")) {
      const { role } = this._shown(this._input(list.dataset.input));
      if (list.value !== role) list.value = role;
    }
  }

  // An input as the server has it. One that is not listed is one nobody named
  // and whose speaker went.
  _input(id) {
    return (this.inputs ?? []).find((input) => input.id === id) ?? { id, name: null, role: null, offered: false, kind: null };
  }

  // Every input listed: the server's, and any other a person is still naming.
  _listed() {
    const inputs = this.inputs ?? [];
    const known = new Set(inputs.map((input) => input.id));
    const left = Object.keys(this._drafts).filter((id) => !known.has(id));
    if (left.length === 0) return inputs;
    return [...inputs, ...left.map((id) => this._input(id))].sort((a, b) => (a.id < b.id ? -1 : 1));
  }

  // The label as its fields show it: what a person changed over what the
  // server holds.
  _shown(input) {
    const draft = this._drafts[input.id] ?? {};
    return { name: draft.name ?? input.name ?? "", role: draft.role ?? input.role ?? INPUT_ROLES[0] };
  }

  _ready(input) {
    const { name, role } = this._shown(input);
    return isName(name) && (tidyName(name) !== input.name || role !== input.role);
  }

  _drop(id) {
    const { [id]: _gone, ...rest } = this._drafts;
    this._drafts = rest;
  }

  _ask(id, body, done) {
    this.dispatchEvent(
      new CustomEvent("chorus-command", {
        detail: { subject: inputSubject(id), body, done },
        bubbles: true,
        composed: true,
      }),
    );
  }

  // Hold what a person changed. Put back to what the server has, a listed
  // input's fields are nobody's and follow the server again.
  _change(id, change) {
    const draft = { ...this._drafts[id], ...change };
    const input = this._input(id);
    const { name, role } = { ...this._shown(input), ...change };
    const listed = (this.inputs ?? []).includes(input);
    if (listed && name === (input.name ?? "") && role === (input.role ?? INPUT_ROLES[0])) this._drop(id);
    else this._drafts = { ...this._drafts, [id]: draft };
  }

  _onName(event) {
    this._change(event.target.dataset.input, { name: event.target.value });
  }

  _onRole(event) {
    this._change(event.target.dataset.input, { role: event.target.value });
  }

  // Send the label, and let the fields follow the server again once it has
  // taken it, unless a person changed them meanwhile.
  _save(id) {
    const input = this._input(id);
    if (!this._ready(input)) return;
    const sent = this._drafts[id];
    const { name, role } = this._shown(input);
    this._ask(id, inputLabelCommand(id, tidyName(name), role), (accepted) => {
      if (accepted && this._drafts[id] === sent) this._drop(id);
    });
  }

  _onSave(event) {
    this._save(event.currentTarget.dataset.input);
  }

  _onKey(event) {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    this._save(event.target.dataset.input);
  }

  // "Remove label" only asks; "Yes, remove it" alone sends the command. The
  // focus follows: to the question's safe answer, and back.
  async _onRemove(event) {
    const { input: id, remove } = event.currentTarget.dataset;
    this._removing = remove === "ask" ? id : null;
    if (remove === "yes") {
      const sent = this._drafts[id];
      this._ask(id, inputLabelCommand(id, ""), (accepted) => {
        if (!accepted) return;
        if (this._drafts[id] === sent) this._drop(id);
        this._removed = id;
        this.requestUpdate();
      });
    }
    await this.updateComplete;
    const row = [...this.renderRoot.querySelectorAll("li[data-input]")].find((item) => item.dataset.input === id);
    row?.querySelector(remove === "ask" ? '[data-remove="no"]' : '[data-remove="ask"]')?.focus();
  }

  // The button that asks, or, while it is asked, nothing in its place: the
  // question and its two answers are under the row.
  _remove({ id, name }) {
    if (name === null || this._removing === id) return nothing;
    return html`<button type="button" data-input=${id} data-remove="ask" aria-label="Remove the label ${name}" @click=${this._onRemove}>
      Remove label
    </button>`;
  }

  _question({ id, name, role }) {
    if (name === null || this._removing !== id) return nothing;
    return html`
      <p id="question-${id}" data-remove-question>
        Remove the label ${name}? The input is then called ${id}.
        ${role === "streamer" ? "With no autoplay rule, it no longer plays by itself when its signal appears." : nothing}
      </p>
      <div class="row">
        <button type="button" data-input=${id} data-remove="yes" aria-label="Yes, remove the label ${name}" aria-describedby="question-${id}" @click=${this._onRemove}>
          Yes, remove it
        </button>
        <button type="button" data-input=${id} data-remove="no" aria-label="Keep the label ${name}" aria-describedby="question-${id}" @click=${this._onRemove}>
          Keep it
        </button>
      </div>
    `;
  }

  _row(input) {
    const { id, offered, kind } = input;
    const called = input.name ?? id;
    const { name, role } = this._shown(input);
    const problem = nameProblem(name);
    const refusal = this.refusals?.[inputSubject(id)] ?? "";
    return html`
      <li data-input=${id}>
        <h3>${called}</h3>
        ${input.name === null ? nothing : html`<p data-id>${id}</p>`}
        ${kind ? html`<p data-kind>${KIND_NAMES[kind] ?? kind}</p>` : nothing}
        ${offered ? nothing : html`<p data-absent>Not offered now: its speaker is not connected.</p>`}
        <div class="row">
          <label for="name-${id}">Name</label>
          <input
            id="name-${id}"
            type="text"
            autocomplete="off"
            data-input=${id}
            aria-label="Name of input ${called}"
            aria-describedby="about-${id}"
            aria-invalid=${problem ? "true" : "false"}
            .value=${name}
            @input=${this._onName}
            @keydown=${this._onKey}
          />
        </div>
        <p id="about-${id}" role="status" ?data-problem=${Boolean(problem)}>${problem || nothing}</p>
        <div class="row">
          <label for="role-${id}">Wired to it</label>
          <select id="role-${id}" data-input=${id} aria-label="What is wired to input ${called}" @change=${this._onRole}>
            ${INPUT_ROLES.map((word) => html`<option value=${word} ?selected=${word === role}>${ROLE_NAMES[word]}</option>`)}
          </select>
        </div>
        ${role === "streamer"
          ? html`<p data-streamer>
              It plays in its speaker's room by itself when its signal appears, unless it has an autoplay rule.
            </p>`
          : nothing}
        <div class="row">
          <button type="button" data-input=${id} aria-label="Save the label of ${called}" ?disabled=${!this._ready(input)} @click=${this._onSave}>
            Save label
          </button>
          ${this._remove(input)}
        </div>
        ${this._question(input)}
        <p role="alert">${refusal ? `Refused: ${refusal}` : nothing}</p>
      </li>
    `;
  }

  render() {
    if (this.inputs === null) return html`<p role="status" data-missing>Reading this server's inputs.</p>`;
    const inputs = this._listed();
    return html`
      <h2 tabindex="-1">Inputs</h2>
      <p>Name an input for what is plugged into it. The rooms, the groups, the alarms and autoplay then call it that.</p>
      ${inputs.length === 0
        ? html`<p role="status" data-none>This server offers no input now, and none has a label.</p>`
        : html`<ul aria-label="Inputs">
            ${repeat(inputs, (input) => input.id, (input) => this._row(input))}
          </ul>`}
    `;
  }
}

customElements.define("chorus-inputs", ChorusInputs);

/** The id this screen is registered under (routes.js): `addressOf(INPUTS_SCREEN)` is `#/inputs`. */
export const INPUTS_SCREEN = "inputs";

registerScreen({
  id: INPUTS_SCREEN,
  path: "inputs",
  title: () => "Inputs",
  render: (_params, { view, refusals }) => html`
    <chorus-inputs .inputs=${view.state === null ? null : namedInputsOf(view.state)} .refusals=${refusals}></chorus-inputs>
  `,
});
