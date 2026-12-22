// One name being typed: a field, the button that sends it and "Cancel". A
// room's card opens it to rename the room, and a live group's card to save
// the group (room-card.js, group-card.js).
//
// It is open only while a person is naming something. It takes the name it
// starts from once, when it opens: a state that arrives while a person is
// typing changes nothing in the field. Enter sends the name and Escape
// cancels, except while an input method is composing a character, when both
// are the input method's.
//
// It sends no command: it asks the card with a `chorus-name` event whose
// detail is `{ name, done }`, and the card's command carries `done`, which
// the shell calls with whether the server accepted it. Accepted, the form
// says it is finished with `chorus-name-close`, as "Cancel" does; refused,
// it stays open with what was typed and shows the server's words.

import { LitElement, css, html, nothing } from "lit";

import { isName, nameProblem, tidyName } from "./names.js";

export class ChorusNameForm extends LitElement {
  static properties = {
    // The name the field starts from.
    start: { type: String },
    // The name held already, which there is no use in sending again, or "".
    held: { type: String },
    // What the field, the button that sends and "Cancel" are called; `action`
    // is the word on the button.
    label: { type: String },
    action: { type: String },
    actionLabel: { type: String },
    cancelLabel: { type: String },
    // Why the name cannot be sent now, whatever it is, or "".
    blocked: { type: String },
    // The names there are already: one of them is said, and is not refused.
    others: { attribute: false },
    // The server's words for the last name it refused, or "".
    refusal: { type: String },
    // What is typed, or null before the field has been touched.
    _draft: { state: true },
    // Whether a name has been sent since the form opened: an older refusal
    // is not about this one.
    _sent: { state: true },
  };

  static styles = css`
    :host {
      display: block;
      margin-top: var(--surface-gap);
    }
    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    label {
      min-width: var(--label-min-width);
    }
    input,
    button {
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
    /* The field has a width a name can be read in: in a narrow card it takes
     * a line of its own. */
    input {
      flex: 1 1 var(--surface-column-min);
      min-width: var(--shrink-min);
    }
    button:disabled {
      color: var(--control-disabled-ink);
    }
    input:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    p {
      margin: var(--reset-margin);
      overflow-wrap: anywhere;
      color: var(--muted);
      font-size: var(--meta-size);
    }
    [data-problem] {
      color: var(--warn);
    }
    [role="alert"] {
      color: var(--bad);
    }
  `;

  constructor() {
    super();
    this.start = "";
    this.held = "";
    this.label = "Name";
    this.action = "Save name";
    this.actionLabel = "Save name";
    this.cancelLabel = "Cancel";
    this.blocked = "";
    this.others = [];
    this.refusal = "";
    this._draft = null;
    this._sent = false;
    this._waiting = false;
  }

  /** Put the focus back in the field, with what is typed as it is. */
  focus() {
    this.renderRoot.querySelector("input")?.focus();
  }

  willUpdate() {
    if (this._draft === null) this._draft = this.start;
  }

  firstUpdated() {
    const field = this.renderRoot.querySelector("input");
    field.focus();
    field.select();
  }

  get _ready() {
    return isName(this._draft) && tidyName(this._draft) !== this.held && !this.blocked;
  }

  _onInput(event) {
    this._draft = event.target.value;
  }

  _onKey(event) {
    if (event.isComposing) return;
    if (event.key === "Enter") {
      event.preventDefault();
      this._send();
    } else if (event.key === "Escape") {
      event.preventDefault();
      this._close();
    }
  }

  _close() {
    this.dispatchEvent(new CustomEvent("chorus-name-close"));
  }

  // One name at a time: a second press before the server has answered sends
  // nothing. What a person typed on meanwhile keeps the form open.
  _send() {
    if (!this._ready || this._waiting) return;
    const name = tidyName(this._draft);
    this._waiting = true;
    this._sent = true;
    const done = (accepted) => {
      this._waiting = false;
      if (accepted && this.isConnected && tidyName(this._draft) === name) this._close();
    };
    this.dispatchEvent(new CustomEvent("chorus-name", { detail: { name, done } }));
  }

  render() {
    const problem = nameProblem(this._draft) || this.blocked;
    const twin = !problem && this.others.includes(tidyName(this._draft));
    return html`
      <div class="row">
        <label for="name">Name</label>
        <input
          id="name"
          type="text"
          autocomplete="off"
          aria-label=${this.label}
          aria-describedby="about"
          aria-invalid=${problem ? "true" : "false"}
          .value=${this._draft}
          @input=${this._onInput}
          @keydown=${this._onKey}
        />
        <button type="button" aria-label=${this.actionLabel} ?disabled=${!this._ready} @click=${this._send}>
          ${this.action}
        </button>
        <button type="button" aria-label=${this.cancelLabel} @click=${this._close}>Cancel</button>
      </div>
      <p id="about" role="status" ?data-problem=${Boolean(problem)}>
        ${problem || (twin ? "There is one with this name already. This makes a second." : nothing)}
      </p>
      <p role="alert">${this._sent && this.refusal && !problem ? `Refused: ${this.refusal}` : nothing}</p>
    `;
  }
}

customElements.define("chorus-name-form", ChorusNameForm);
