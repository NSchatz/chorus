// Keep what has not changed. Every state message is a complete state, so
// everything read from it is new objects, and an element that is given a new
// object paints again. `keep(before, now)` is `now` with every part that says
// the same as in `before` replaced by the part of `before`: what did not
// change is the same object, and its element has nothing to do.
//
// For what the state layer has just made, and it is changed in place: plain
// objects, arrays, Maps and values. In an array an entry with an `id` is
// compared with the one of that id.

export function keep(before, now) {
  if (before === now) return before;
  if (typeof before !== "object" || typeof now !== "object" || before === null || now === null) return now;
  if (Array.isArray(now)) return Array.isArray(before) ? keepList(before, now) : now;
  if (now instanceof Map) return before instanceof Map ? keepMap(before, now) : now;
  if (Array.isArray(before) || before instanceof Map) return now;
  let same = true;
  let count = 0;
  for (const key in now) {
    count += 1;
    const was = before[key];
    const is = now[key];
    if (was === is && (is !== undefined || key in before)) continue;
    const kept = keep(was, is);
    if (kept !== is) now[key] = kept;
    if (kept !== was || kept === undefined) same = false;
  }
  if (!same) return now;
  for (const _ in before) count -= 1;
  return count === 0 ? before : now;
}

function keepList(before, now) {
  let same = before.length === now.length;
  for (let at = 0; at < now.length; at += 1) {
    const is = now[at];
    const id = is?.id;
    let was = before[at];
    if (id !== undefined && was?.id !== id) was = before.find((entry) => entry?.id === id);
    const kept = keep(was, is);
    if (kept !== is) now[at] = kept;
    if (kept !== before[at]) same = false;
  }
  return same ? before : now;
}

function keepMap(before, now) {
  let same = before.size === now.size;
  for (const [key, is] of now) {
    const kept = keep(before.get(key), is);
    if (kept !== is) now.set(key, kept);
    if (!before.has(key) || kept !== before.get(key)) same = false;
  }
  return same ? before : now;
}
