# 0235: CI cuts the release from a version tag on main, building with a read-only token and publishing from a separate job

- Status: decided, 2026-10-06 (harness task 259, project 37; the plan the owner approved that day);
  decisions 1 to 4 amended by the two notes of 2026-12-21 below
- Recorded by: the owner's agent harness, in the pull request that adds this record
- Implemented in: `.github/workflows/release.yml`; `docs/release.md` ("Cutting one") says the same

## Context

Goal 27 (the finale) needs a release carrying every artifact. `docs/release.md` still cut one by
running `make release` on a workstation under the heavy lock, then `gh release create` by hand.
chorus CLAUDE.md forbids release and image builds on the agent host, and CI is already the gate
(ADR 0140) and already publishes the images from a release tag (ADR 0222). A release built by
hand was also one nobody else could see being built.

## Decision

1. **`.github/workflows/release.yml` builds the release.** A pushed tag `v<x.y.z>` runs
   `make release VERSION=<x.y.z>` on the tagged commit, with the same pinned toolchains
   `nightly.yml` provisions: mise from `mise.toml` and `mise.lock` (zig, cargo-zigbuild),
   `rust-toolchain.toml`, and ESP-IDF v6.1 at the commit `firmware/config/endpoint.conf` pins.
   `tools/release.sh` keeps every refusal it had (dirty tree, commit not on main, version not
   `Cargo.toml`'s, ESP-IDF not the pinned one, a directory that is not `--list`); the workflow
   adds only that the tag is a version and that a publish runs on a tag.
2. **Two jobs, and only the second can write.** The build job runs with `contents: read` and no
   credential left in `.git/config`, since the build runs third-party build scripts; it uploads
   `dist/v<ver>/` as the artifact `chorus-v<ver>`. The publish job, `contents: write` and nothing
   else, downloads that artifact, runs `gh release create v<ver> --verify-tag` with `NOTES.md` as
   the body and every other file attached, and fails unless the release lists exactly them. It
   never creates or moves a tag.
3. **A dry run by hand.** `workflow_dispatch` with `dry-run` (the default) builds the release of
   a commit on main (release.sh refuses any other) with `Cargo.toml`'s version and stops after the upload. `dry-run: false`
   publishes only when run on a `v<x.y.z>` tag, to retry a release whose tag run failed; a release or draft a failed `gh release create`
   left behind is deleted first.
4. **Tagging stays a deliberate act.** Pushing the tag is what publishes, as before; the same push
   has `publish-images.yml` push the images.

## Note, 2026-12-21: one workflow, the release last

A tag used to start this workflow and `publish-images.yml` side by side, so the images could be
public while the release build failed, and the images pushed were a second build of the ones the
release attached. Amended:

1. **The tag starts `release.yml` alone.** `gate` (item 7) and `build` (read-only tokens), then `images`
   (`packages: write`), then `release` (`contents: write`), each only when all before it
   succeeded. The GitHub release is created last, so it exists only when everything before it
   worked. `publish-images.yml` runs by hand only (amends decision 4 here and decision 2 of 0222).
2. **The images pushed are the ones the build tested**, taken from its artifact, not built again:
   umoci is not always reproducible (0222), so two builds may differ.
3. **Nothing published is published again.** `tools/push-images.sh` asks the registry about every
   image before pushing any: the same digest is done, another refuses, an unclear answer refuses.
   `tools/publish-release.sh` fills a draft and publishes it once it holds exactly the build's
   files by sha256; it completes a draft a failed run left (amends decision 3, which had it
   deleted), and never changes a published release.
4. **A failed run is finished by re-running its failed jobs**, which keeps the build's files. A
   new run on the tag builds again and refuses if an image already public differs.
5. **`publish-images.yml` is split the same way**: its build no longer holds `packages: write`.
   It refuses a release's version as its tag, so no version is public before its gate.
6. **Going back** is pinning the previous version, never deleting, moving or replacing a tag, a
   release or an image (`docs/release.md`).
7. **Only a commit whose full gate is green is released.** What counts is the newest run of
   `nightly.yml` (schedule or by hand, not a soak) on exactly that commit: it is the one workflow
   that runs `make gate-full` on a commit of main. A push runs the changed-only gate, and a
   `full-gate` pull request runs on a test merge, not on the squash commit. No run, one in
   progress, a red one and an API error each refuse by name (`tools/full-gate-green.sh`). A dry
   run asks and only warns, so it stays possible without one. Since the full gate runs as parallel
   jobs (0112's note of 2026-12-21), green means the run and each of its parts by name: one that
   is missing, skipped, cancelled, renamed or not in `tools/gate.sh`'s list refuses, and so does a
   run of the old single job.
8. **`tools/release.sh` names no machine's ESP-IDF.** It fell back to a path that exists on one
   host; it now refuses first of all when neither `CHORUS_IDF_ENV` nor `IDF_PATH` is set.
9. **The tag must still name the built commit** just before the images are pushed and again just
   before the release is published (`tools/release-tag-check.sh`); a tag moved, gone or
   unreadable refuses.

`tools/release-path-test.sh` (`make verify`) holds the two scripts, on a stub registry and a stub
`gh`, and the order and permissions of the jobs; `tools/full-gate-green-test.sh` holds item 7.

Not chosen: `publish-images.yml` called from here as a reusable workflow (it would build the
images a second time); the images pushed after the release (the release would name images that
may not exist); accepting a green ancestor, or a pull request's run whose tree equals the
commit's (more to prove for a run by hand saved); the release starting the gate itself (it would
need `actions: write`).

Read for this note, on 2026-12-21: `action.yml` of jdx/mise-action at the pinned commit (its
`install` and `cache` inputs); `gh release create`, `edit` and `upload` help of gh 2.105.0; what
crane 0.22.1 prints for a tag ghcr.io does not have.

## Second note, 2026-12-21: a changelog from fragments, and one command for the next step

What a release changed was written nowhere but in the pull requests, its version was raised by
hand in three places, and the tag was typed by hand, on whatever commit was named. Amended:

1. **Each pull request that changes what a user gets brings a fragment**,
   `changes/<branch>.<fix|feature|major>.md`, and `check-changes.sh` refuses one that does not
   (conventions rule 27; `changes/README.md`). Paths that are docs, tests, or tools, CI and
   conventions need none, by a list in the check, and a path not on the list does. A change on another path
   that no user can notice says `No-user-change: <why>` in a commit message: a refactor must
   not invent a line for users. Of the pull requests open that day, #292, #293, #295, #296 and #297
   are not asked, by number: a closed list.
2. **`CHANGELOG.md`'s first heading is the version** (rule 28), written with every other version
   file by the release's own pull request.
3. **`make release` is the next unfinished step** (`tools/release-next.sh`): it opens that pull
   request, or tags its merge commit once the full gate is green there, and follows the workflow.
   It keeps no state of its own, so it can be run again after any failure. This amends decision
   4: the tag is still a deliberate act by a person's own command, now with the checks in front.
   The build that publishes nothing, which this workflow runs, is `make release-dry` (it was
   `make release`; decision 1).
4. **`make release-status` and `make release-verify`** only read. The second checks a published
   release from outside, and says what the notes of v0.1.0 and v0.2.0 do not carry.
5. **The notes begin with the version's section of `CHANGELOG.md`.**

6. **A version is given up only by name**, never reused and never by the script's own judgement:
   a red gate, a failed build or a commit that still holds uncounted fragments stops `make
   release`, and `make release VERSION=<next>` gives the version up. The next section takes over
   its changes and says that it was never released, which `make release` checks again before it
   goes on, and which the tag's workflow obeys: it refuses to publish such a version. An untagged
   version could have been prepared again under its own number; one rule for both is simpler, and
   costs a gap in the numbers.
7. **The commit tagged is the one GitHub says the release pull request was merged at.** This
   repository allows rebase merges, and the first commit with the new heading is then not the last.

The rules and the tests are `tools/changes-test.sh` and `tools/release-next-test.sh` (`make
verify`), against a git origin in a temporary directory and a stub `gh`: the pull request, the
tag and the workflow run on GitHub itself are first proven by the next release.

Not chosen: the fragments of an open release pull request refreshed as `main` moves (a pushed
branch is not rewritten; it is closed and opened again); starting the full gate from
`make release` (it needs a branch when `main` has moved, which it prints instead); a fragment
kind for "nothing for users" (a file that the release must then drop).

## Not chosen

- **A job in `publish-images.yml`:** it holds `packages: write`, and a release job beside it would
  either share that or need its own permissions block anyway; a separate workflow also keeps a
  release retry from pushing images again.
- **One job that builds and publishes:** the build would run third-party build scripts with a
  token that can write releases.
- **The workflow creating the tag:** the tag would then be made by whoever can dispatch, from
  whatever ref they name; a pushed annotated tag is the existing, visible step.

## What was read

- GitHub CLI manual, `gh release create`: "--verify-tag Abort in case the git tag doesn't already
  exist in the remote repository", https://cli.github.com/manual/gh_release_create (read
  2026-10-06).
- GitHub Docs, "Controlling permissions for GITHUB_TOKEN": permissions set on a job apply to that
  job alone,
  https://docs.github.com/en/actions/writing-workflows/choosing-what-your-workflow-does/controlling-permissions-for-github_token
  (read 2026-10-06).
