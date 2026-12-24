#!/usr/bin/env bash
# Whether a BUILT image leaves a running speaker enough internal RAM.
#
#   tools/firmware-ram-check.sh <builddir>     after `idf.py -B <builddir> build`
#   tools/firmware-ram-check.sh --self-test    no build, no toolchain
#
# v0.3.0's images passed every test and gate there was and could not play a
# note on a real board: the jitter buffer, the sound chain and the session's
# stack came from the heap at boot, which had no room for them, and nothing
# added the figures up. The emulated board has no audio output, so no run saw
# it either. This adds them up, from the image itself:
#
#   what the heap gets   from `_heap_start` in the linked ELF to the end of each
#                        region the ESP32-S3's heap has;
#   what a speaker needs firmware/check/internal-ram.list, one line per task,
#                        buffer and driver, with where its number comes from;
#   what has to be left  CHORUS_INTERNAL_RAM_FLOOR_BYTES, firmware/main/esp_memory.h.
#
# Refused: a large object the image should hold and does not (it is on the heap
# then, where running out is a silent speaker instead of a failed link), and
# less left than the floor, while the speaker starts or once it runs.
#
# What this cannot see: a need missing from the list. The emulated board's boot
# says how much was really free, and tools/qemu-boot-run.sh holds this sum to it;
# the W5500, the audio output and the radio are not in the emulator, and their
# lines are read from the drivers' sources or ASSUMED, as each one says.

source "$(dirname "$0")/lib.sh"

CRITERION="an image leaves a running speaker the internal RAM it needs"
NEEDS="$REPO_ROOT/firmware/check/internal-ram.list"
FLOOR_FILE="$REPO_ROOT/firmware/main/esp_memory.h"

# The heap's regions on this chip (components/heap/port/esp32s3/memory_layout.c
# in the pinned v6.1; a boot prints the same four as `heap_init: At ...`). Code
# and static data fill the first from its start, and the linker's
# `_heap_start` is where the heap takes over. The second is what the ROM's own
# start-up used. The third is there while the data cache is 32 KB. Not counted:
# 8 KB of RTC memory, which the heap gives out last and no DMA can reach.
SHARED_START=3fc88000
SHARED_END=3fce9710
ROM_END=3fceee34
UPPER_BYTES=32768

floor_bytes() {
    sed -n 's/^#define CHORUS_INTERNAL_RAM_FLOOR_BYTES \([0-9]\{1,\}\)u$/\1/p' "$FLOOR_FILE"
}

# grade <nm -S listing> <sdkconfig.json> <board words> <label>: the sum, one
# line per item, then the verdict line, then one FAIL line per finding.
grade() {
    awk -v floor="$(floor_bytes)" -v boards=" $3 " -v label="$4" -v needs="${NEEDS#"$REPO_ROOT"/}" \
        -v shared_start="$SHARED_START" -v shared_end="$SHARED_END" -v rom_end="$ROM_END" \
        -v upper="$UPPER_BYTES" '
        function hex(text,    i, value) {
            value = 0
            for (i = 1; i <= length(text); i++) {
                value = value * 16 + index("0123456789abcdef", tolower(substr(text, i, 1))) - 1
            }
            return value
        }
        # "2*CONFIG_A+500": numbers and the build configuration, with + and *.
        function bytes(text,    n, m, i, j, term, factor, sum, product) {
            sum = 0
            n = split(text, term, "+")
            for (i = 1; i <= n; i++) {
                product = 1
                m = split(term[i], factor, "*")
                for (j = 1; j <= m; j++) {
                    if (factor[j] ~ /^[0-9]+$/) {
                        product *= factor[j]
                    } else if (factor[j] in config) {
                        product *= config[factor[j]]
                    } else {
                        fail("internal-ram-need-unreadable", "\"" text "\" names " factor[j] ", which is no number and not in this build'\''s configuration")
                        return 0
                    }
                }
                sum += product
            }
            return sum
        }
        function fail(rule, text) { failure[++failures] = "FAIL " rule " :: " label ": " text }
        function item(amount, text) { printf "  %7d  %s\n", amount, text }

        FILENAME == ARGV[1] {
            if (NF == 4) { address[$4] = hex($1); size[$4] = hex($2) }
            else if (NF == 3) { address[$3] = hex($1) }
            next
        }
        FILENAME == ARGV[2] {
            if ($0 ~ /^[ \t]*"[A-Za-z0-9_]+"[ \t]*:[ \t]*[0-9]+,?[ \t]*$/) {
                split($0, part, "\"")
                value = part[3]
                gsub(/[^0-9]/, "", value)
                config["CONFIG_" part[2]] = value
            }
            next
        }
        /^[ \t]*(#|$)/ { next }
        {
            n = split($0, field, /[ \t]*\|[ \t]*/)
            kind = field[1]; board = field[2]
            sub(/^[ \t]+/, "", kind)
            if (board !~ /^(every|wired|wireless|emulated|plays|amplifier|knobs)$/ ||
                !((kind == "object" && n == 5) || (kind ~ /^(always|start|run)$/ && n == 4 && field[4] ~ / :: /))) {
                fail("internal-ram-list-unreadable", needs " line " FNR ": " $0)
                next
            }
            if (board != "every" && index(boards, " " board " ") == 0) { next }
            count++
            what[count] = field[n]
            sub(/ :: .*/, "", what[count])
            if (kind == "object") {
                symbol = field[3]
                kind_of[count] = "object"
                amount[count] = bytes(field[4])
                name[count] = symbol
            } else {
                kind_of[count] = kind
                amount[count] = bytes(field[3])
            }
        }
        END {
            if (!("_heap_start" in address) || !("_data_start" in address)) {
                fail("internal-ram-image-unreadable", "the image names no _heap_start or no _data_start")
            }
            pool = config["CONFIG_SPIRAM_MALLOC_RESERVE_INTERNAL"]
            if (config["CONFIG_ESP32S3_DATA_CACHE_SIZE"] != 32768 || pool == "") {
                fail("internal-ram-map-unknown", "this check knows the heap of an image with a 32 KB data cache and external RAM, and this configuration is another")
            }
            if (floor !~ /^[0-9]+$/) { fail("internal-ram-floor-unreadable", "no CHORUS_INTERNAL_RAM_FLOOR_BYTES in firmware/main/esp_memory.h") }
            if (failures) { report(); exit 1 }

            above = hex(shared_end) - address["_heap_start"]
            rom = hex(rom_end) - hex(shared_end)
            heap = above + rom + upper
            piece = above - pool
            if (pool > piece) { piece = pool }

            printf "the image itself, from 0x%s\n", shared_start
            item(address["_data_start"] - hex(shared_start), "code that runs from RAM")
            item(address["_heap_start"] - address["_data_start"], "static data, and in it")
            for (i = 1; i <= count; i++) {
                if (kind_of[i] != "object") { continue }
                at = address[name[i]]
                if (at >= hex(shared_start) && at < hex(shared_end)) {
                    item(size[name[i]], "  " name[i] ", " what[i])
                    continue
                }
                fail("internal-ram-object-not-static", name[i] " (" what[i] ") is not a static object in this image'\''s internal RAM, so the heap has to find its " amount[i] " bytes in one piece, and the largest it starts with is " piece)
                moved[++moves] = i
                always += amount[i]
            }
            print "the heap"
            item(above, "after the image, " pool " of it set aside for DMA before app_main")
            item(rom, "the ROM'\''s start-up memory")
            item(upper, "above it")
            print "what is taken from the heap"
            for (i = 1; i <= moves; i++) { item(amount[moved[i]], name[moved[i]] ", which should be in the image") }
            for (i = 1; i <= count; i++) {
                if (kind_of[i] == "object") { continue }
                item(amount[i], what[i] (kind_of[i] == "always" ? "" : ", only " (kind_of[i] == "start" ? "while it starts" : "once it runs")))
                if (kind_of[i] == "always") { always += amount[i] }
                if (kind_of[i] == "start") { start += amount[i] }
                if (kind_of[i] == "run") { run += amount[i] }
            }
            starting = heap - always - start
            running = heap - always - run
            least = (starting < running) ? starting : running
            if (least < floor) {
                fail("internal-ram-short", least " bytes would be left " (starting < running ? "while the speaker starts" : "once it runs") ", and firmware/main/esp_memory.h keeps " floor)
            }
            printf "internal RAM: %s: heap %d, left while it starts %d, left once it runs %d, kept free %d: %s\n", label, heap, starting, running, floor, (failures ? "FAIL" : "pass")
            report()
            exit (failures ? 1 : 0)
        }
        function report(    i) { for (i = 1; i <= failures; i++) { print failure[i] } }
    ' "$1" "$2" "$NEEDS"
}

# --- self-test ----------------------------------------------------------------
#
# The grader a real run uses, on listings written here: v0.3.0's own numbers
# have to go red, and so does each way back to them.

self_test() {
    local scratch failures=0
    scratch="$(mktemp -d "${TMPDIR:-/tmp}/chorus-ram-check.XXXXXX")"

    expect() { # expect <green|red> <what> <needle> <nm> <boards>
        local want="$1" what="$2" needle="$3" out got=green
        out="$(grade "$4" "$scratch/sdkconfig.json" "$5" self-test)" || got=red
        if [ "$got" = "$want" ] && printf '%s\n' "$out" | grep -q -- "$needle"; then
            say "  pass  $what is $want: $(printf '%s\n' "$out" | grep -m1 -- "$needle" | cut -c1-200)"
        else
            say "  FAIL  $what is not $want with \"$needle\": $(printf '%s\n' "$out" | tail -n 3)"
            failures=$((failures + 1))
        fi
    }

    cat >"$scratch/sdkconfig.json" <<'EOF'
{
    "ESP32S3_DATA_CACHE_SIZE": 32768,
    "SPIRAM_MALLOC_ALWAYSINTERNAL": 4096,
    "SPIRAM_MALLOC_RESERVE_INTERNAL": 32768,
    "FREERTOS_IDLE_TASK_STACKSIZE": 1536,
    "FREERTOS_TIMER_TASK_STACK_DEPTH": 2048,
    "ESP_IPC_TASK_STACK_SIZE": 1280,
    "ESP_TIMER_TASK_STACK_SIZE": 3584,
    "ESP_SYSTEM_EVENT_TASK_STACK_SIZE": 2304,
    "ESP_MAIN_TASK_STACK_SIZE": 8192,
    "LWIP_TCPIP_TASK_STACK_SIZE": 3072,
    "LWIP_TCP_WND_DEFAULT": 5760,
    "LWIP_TCP_SND_BUF_DEFAULT": 5760,
    "ESP_WIFI_STATIC_RX_BUFFER_NUM": 6,
    "ESP_WIFI_STATIC_TX_BUFFER_NUM": 6,
    "ESP_WIFI_RX_MGMT_BUF_NUM_DEF": 5
}
EOF
    # An image that holds its large objects (sizes in hex, as nm prints them).
    cat >"$scratch/fits" <<'EOF'
3fc98000 D _data_start
3fc99000 00008000 b session_stack
3fca1000 0000e100 b playout_ring
3fcaf100 00000290 b playout_chunks
3fcaf390 00012510 b sound_chain
3fcc18a0 00001000 b writer_stack
3fcc28a0 00001000 b fault_stack
3fcc38a0 00000c00 b knob_stack
3fcd5800 B _heap_start
EOF
    # v0.3.0's devkitc-s3-louderhat-wired: both addresses are read out of the
    # released image's own table of reserved memory.
    cat >"$scratch/v0.3.0" <<'EOF'
3fc9ca00 D _data_start
3fcd4b00 B _heap_start
EOF
    say "chorus: firmware-ram-check self-test"
    expect green "an image that holds its large objects" "^internal RAM: self-test: .*: pass$" "$scratch/fits" "wired plays amplifier"
    expect red "the image released as v0.3.0" "playout_ring .* 57600 bytes in one piece, and the largest it starts with is 52240$" "$scratch/v0.3.0" "wired plays amplifier"
    expect red "the image released as v0.3.0" "FAIL internal-ram-short :: self-test: -[0-9]* bytes" "$scratch/v0.3.0" "wired plays amplifier"

    grep -v knob_stack "$scratch/fits" >"$scratch/no-knob"
    expect green "a board without knobs and no knob stack" ": pass$" "$scratch/no-knob" "wired plays"
    expect red "a board with knobs and no knob stack" "FAIL internal-ram-object-not-static :: self-test: knob_stack" "$scratch/no-knob" "wired plays knobs"
    sed 's/^3fcaf390 \(.*\)$/3c1a0000 \1/' "$scratch/fits" >"$scratch/outside"
    expect red "a sound chain in external RAM" "FAIL internal-ram-object-not-static :: self-test: sound_chain" "$scratch/outside" "wired plays amplifier"
    sed 's/^3fcd5800 /3fce2000 /' "$scratch/fits" >"$scratch/grown"
    expect red "an image 50 KB larger" "FAIL internal-ram-short" "$scratch/grown" "wired plays amplifier"
    grep -v _heap_start "$scratch/fits" >"$scratch/no-heap-start"
    expect red "an image without _heap_start" "FAIL internal-ram-image-unreadable" "$scratch/no-heap-start" "wired"

    # A line counts for the boards it names, and with the build's own numbers.
    sed 's/\("ESP_WIFI_STATIC_RX_BUFFER_NUM"\): 6/\1: 25/' "$scratch/sdkconfig.json" >"$scratch/more" &&
        mv "$scratch/more" "$scratch/sdkconfig.json"
    expect red "a radio with 25 receive buffers" "FAIL internal-ram-short" "$scratch/fits" "wireless plays amplifier"
    expect green "the same configuration without a radio" ": pass$" "$scratch/fits" "wired plays amplifier"

    sed 's/"LWIP_TCP_WND_DEFAULT"/"RENAMED"/' "$scratch/sdkconfig.json" >"$scratch/renamed" &&
        mv "$scratch/renamed" "$scratch/sdkconfig.json"
    expect red "a configuration that no longer has an option the list names" "FAIL internal-ram-need-unreadable .*CONFIG_LWIP_TCP_WND_DEFAULT" "$scratch/fits" "wired"

    rm -rf "$scratch"
    if [ "$failures" -ne 0 ]; then
        say "FAIL firmware-ram-check-self-test: $failures demonstration(s) did not behave"
        return 1
    fi
    say "pass firmware-ram-check-self-test: an image that holds its large objects is green; v0.3.0's numbers, an object that left the image, a larger image and an unreadable one go red by name"
}

# --- a real build -------------------------------------------------------------

# board_words <builddir>: which lines of the list are this board's, from the
# profile the build recorded, then endpoint.conf.
board_words() {
    local dir="$1" words output knob
    build_value() {
        sed -n "s/^[[:space:]]*$1[[:space:]]*=[[:space:]]*\([^#[:space:]]*\).*/\1/p" \
            "$dir/board_profile.conf" "$REPO_ROOT/firmware/config/endpoint.conf" | head -n 1
    }
    words="$(build_value link_transport)"
    output="$(build_value board_audio_output)"
    [ "$output" = none ] || words="$words plays"
    [ "$output" != amplifier ] || words="$words amplifier"
    for knob in pin_knob_level pin_knob_phase; do
        case "$(build_value "$knob")" in [0-9]*) words="$words knobs" ;; esac
    done
    printf '%s' "$words"
}

check_build() {
    local dir="$1" elf="$1/chorus-endpoint.elf" input listing rc=0
    for input in "$elf" "$dir/config/sdkconfig.json" "$dir/board_profile.conf" "$NEEDS" "$FLOOR_FILE"; do
        if [ ! -r "$input" ]; then
            note "FAIL internal-ram-input-missing :: $input is not readable; build first with tools/firmware-image.sh"
            return 2
        fi
    done
    if ! command -v xtensa-esp32s3-elf-nm >/dev/null 2>&1; then
        missing_prerequisite "$CRITERION" "xtensa-esp32s3-elf-nm, from the ESP-IDF esp32s3 toolchain" \
            ". \$IDF_PATH/export.sh, the same environment the image was built in"
    fi
    say "chorus: firmware-ram-check over $dir"
    listing="$(mktemp "${TMPDIR:-/tmp}/chorus-ram-check.XXXXXX")"
    xtensa-esp32s3-elf-nm -S "$elf" >"$listing"
    grade "$listing" "$dir/config/sdkconfig.json" "$(board_words "$dir")" \
        "${CHORUS_BOARD_PROFILE:-$(basename "$dir")}" || rc=1
    rm -f "$listing"
    return "$rc"
}

case "${1:-}" in
    --self-test)
        self_test
        ;;
    "" | -h | --help)
        say "usage: tools/firmware-ram-check.sh <idf.py build dir> | --self-test"
        exit 2
        ;;
    *)
        check_build "$1"
        ;;
esac
