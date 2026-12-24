# 0336: the firmware's host suites run a second time under the address and undefined-behaviour sanitizers

- Status: decided, 2026-12-24 (chorus's lead session; cheap to reverse: one gate step)
- Recorded by: the pull request that adds it
- Implemented in: `firmware/Makefile` (`SANITIZE=1`, `sanitize`), `firmware/tests/sanitized.sh`,
  `firmware/tests/sanitizer_canary.c`, `Makefile` (`firmware-sanitize`), `tools/gate.sh` (the step),
  `firmware/main/CMakeLists.txt` (`-fwrapv` for dr_flac)

## Context

The endpoint's C reads by hand what a network sends it: frames, handshakes, multicast DNS packets,
firmware chunks, coded audio. The host suites hold every verdict it reaches and `cppcheck` reads the
source, but nothing looked at how a right verdict was reached. A read one byte past a buffer
usually finds a harmless byte on a host, and arithmetic C leaves undefined usually does what was
meant, so both pass a suite and wait for the board.

## Decision

1. **A second build, never the first one.** `make firmware-sanitize` compiles the same units, the
   crypto library and the vendored decoders again, in `firmware/build/sanitize`, with
   `-fsanitize=address,undefined,float-cast-overflow -fno-sanitize-recover=all`. The build of
   `make firmware-check`, its flags (conventions rule 4) and its bit-exact verdicts are untouched,
   but for dr_flac's `-fwrapv` (below). Warnings are not errors in this one: gcc's manual says the
   sanitizers raise false ones.
2. **Every suite, and one real session.** It runs every host suite `firmware/Makefile` builds, a new
   one without being named again, and then `firmware/tests/identity-session.sh`: five boots of the
   session binary against a real `chorus-server`, because `session.c` has no suite of its own. Left
   out: the source scanner's suite, which reads only this repository's files and takes minutes under
   a sanitizer, and two session scripts, `session-outage.sh` and `dsp-session.sh`. The protocol and
   the discovery suites hand a decoder each frame in a heap block of the frame's own size
   (`chorus_alone` in `harness.h`): in the larger arrays the frames are kept in, a read past a
   frame's end is no report. `test_noise.c` still reads out of such arrays.
3. **It shows it can fail before it passes.** Every object has to be instrumented, and a canary with
   one planted fault per detector (a read past a block, a leak, a signed overflow, a double outside
   its integer) has to end with that detector's own report. A flag lost, or a host where leak
   detection does not work, is red by name.
4. **A gate step of its own**, `firmware-sanitize`, after `firmware-check` in the full gate's
   `endpoint` part, and in the gate of a pull request that touches the firmware. It took 32.8 s there
   (CI run 51537043967).

## What it found

One thing, on its first run. dr_flac predicts a sample with a 32-bit sum that overflows an `int`
when the frame is damaged; the CRC at the frame's end then refuses the frame. The decoder relies on
the sum wrapping, and says so to clang's sanitizer only (`no_sanitize("signed-integer-overflow")`
on `drflac__calculate_prediction_32`). It is now compiled with `-fwrapv` on the host and in the
image, which makes the wrap defined C. The flag also ends the reports of signed overflow and of
shifts of negative numbers for the whole of `dr_flac.c`, so another one there is not seen. The test
that shows it was there already: `test_console` decodes a corrupted chunk, and under the sanitizers
it ends there without the flag. No unit of chorus's own made a report.

## Not chosen

- **Only at night.** A fault would be on main before anything looked, for half a minute saved.
- **An exception for dr_flac** (`-fno-sanitize=signed-integer-overflow`). It would silence the report
  and leave the image with the undefined sum.
- **valgrind.** It sees neither undefined arithmetic nor a read past an array on the stack.

## What was read

All on 2026-12-24.

- GCC 14.2.0's manual, "Program Instrumentation Options" (documentation only):
  <https://gcc.gnu.org/onlinedocs/gcc-14.2.0/gcc/Instrumentation-Options.html>. The sanitizers raise
  the rate of false positive warnings and are not to be combined with `-Werror`; `float-cast-overflow`
  is not part of `undefined`.
- GitHub's runner image setup (MIT):
  <https://raw.githubusercontent.com/actions/runner-images/main/images/ubuntu/scripts/build/configure-environment.sh>.
  It sets `vm.mmap_rnd_bits=28`.
- In this repository: dr_flac 0.13.3 (`third_party/dr_flac/dr_flac.h`, public domain or MIT-0),
  `tools/gate.sh`, `tools/gate-targets-test.sh`, `.github/workflows/ci.yml` and `nightly.yml`.
