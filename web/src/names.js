// The names a person gives (a room, a saved group, an input), as pure logic:
// what the catalog takes for one, and the identifier the app makes for a new
// saved group (docs/control-plane.md; crates/control/src/catalog.rs,
// `is_display_name` and `is_identifier`).
//
// The server decides. What is checked here only says sooner what it would
// refuse, so a person reads it beside the field while typing.

/** The most characters a name has (the catalog's bound: characters, not bytes and not UTF-16 units). */
export const MAX_NAME = 64;

/** The most characters an identifier has (the catalog's bound). */
export const MAX_ID = 32;

const lengthOf = (text) => [...text].length;

/** A name as typed, without the spaces around it, which the catalog refuses. */
export const tidyName = (text) => String(text ?? "").trim();

/**
 * Why the server would refuse this name, in words, or "" when it would not.
 * An empty name says nothing: a field that is still empty is no mistake, and
 * its button waits.
 *
 * @param {string} text the name as typed
 * @returns {string}
 */
export function nameProblem(text) {
  const name = tidyName(text);
  const length = lengthOf(name);
  if (length > MAX_NAME) return `A name has at most ${MAX_NAME} characters, and this one has ${length}.`;
  if (/\p{Cc}/u.test(name)) return "A name has no tab or other control character in it.";
  return "";
}

/** Whether this name can be sent. */
export const isName = (text) => tidyName(text) !== "" && nameProblem(text) === "";

/**
 * An identifier for a new saved group, made from its name: lower-case
 * letters, digits and hyphens, at most 32, and none of `taken`. An accent is
 * dropped ("Café" is "cafe"); a name with no such letter or digit in it is
 * "group". One that is taken gets a number: "upstairs-2".
 *
 * @param {string} name
 * @param {Iterable<string>} taken every identifier it may not be
 * @returns {string}
 */
export function newGroupId(name, taken) {
  const used = new Set(taken);
  const cut = (text, length) => text.slice(0, length).replace(/-+$/, "");
  const word = String(name)
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-/, "");
  const base = cut(word, MAX_ID) || "group";
  for (let n = 1; ; n += 1) {
    const end = n === 1 ? "" : `-${n}`;
    const id = `${cut(base, MAX_ID - end.length)}${end}`;
    if (!used.has(id)) return id;
  }
}
