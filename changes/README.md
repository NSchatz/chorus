# Change fragments

A pull request that changes what a user gets adds one file here, and the next release puts it in
[`CHANGELOG.md`](../CHANGELOG.md) and removes it (`docs/release.md`). Only the release's own pull
request edits `CHANGELOG.md`.

- **Name:** `changes/<branch>.<kind>.md`. In `<branch>`, every character that is not a letter, a
  digit, `-` or `_` becomes `-`: the branch `task/290` writes `changes/task-290.fix.md`.
- **Kind:** `fix`, `feature`, or `major` for a change that asks something of the user (a setting
  renamed, a state file or a speaker that must move with the server). A pull request with two
  kinds adds two files.
- **Content:** one line per change, starting with `- `, in words a user understands. Nothing else:
  no heading, no blank line, and no HTML tag or comment, which could hide the notes after it (in
  code too: write `NAME`, not the word between angle brackets).

```
- An alarm that is ringing can be snoozed from the app.
```

The kinds make the next version, from the newest: a `fix` raises z of x.y.z, a `feature` raises
y, and a `major` raises x, or y while x is 0. 1.0.0 is only released when asked for by name.

## When none is needed

A pull request that touches only these changes nothing for a user, and needs no fragment:

- docs: `docs/`, and every `.md` file, but for the ones that are shipped: the
  `THIRD-PARTY-NOTICES.md` files of `deploy/`, and `docs/control-page.md`, which the server serves;
- tests: the `tests/` of a crate, the firmware and the Home Assistant integration, `web/test`,
  `web/live`, `web/smoke`, `firmware/check`, `fixtures/`, a crate's `examples/`,
  `crates/soloist-fake`, and the files under `config/` and at the root that only tests read;
- tools, CI and conventions: `tools/`, `.github/`, `Makefile`, the pinned tools and the linters'
  settings, and the integration's test harness.

Any other path needs one (`tools/conventions/check-changes.sh` holds the list). When such a
change still does nothing for a user (a refactor, a unit test beside the code), say so in a
commit message of the pull request, on a line of its own:

```
No-user-change: <why>
```

The same line lets a pull request that reverts an unreleased change remove that change's fragment.
Without it, a fragment that is on `main` cannot be removed or renamed: it waits for the release.

A change to `tools/` that does alter what is shipped, such as a new base image, adds a fragment
though the check does not ask for it.
