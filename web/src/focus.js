// Whether the focus was lost: a control that had it has gone from the page,
// and a keyboard or a screen reader would start again from the top. An
// element that moves the focus after a change asks this first, so that a
// person who has moved on to another control keeps it.

/**
 * Whether no control has the focus, looking through shadow roots: the
 * document says only which host the focus is under.
 *
 * @param {Document} [doc]
 * @returns {boolean}
 */
export function focusIsLost(doc = document) {
  let active = doc.activeElement;
  while (active?.shadowRoot?.activeElement) active = active.shadowRoot.activeElement;
  if (!active || !active.isConnected || active === doc.body || active === doc.documentElement) return true;
  // A host with nothing focused in it is where the focus was: none of the
  // app's elements takes the focus itself.
  return active.shadowRoot !== null;
}
