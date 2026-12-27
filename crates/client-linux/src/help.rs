//! What `chorus-client --help` prints.

/// Every option of [`crate::config::ClientConfig::from_args`], the ones a
/// speaker in a house needs first.
pub const TEXT: &str = "\
usage: chorus-client [options]

A speaker in a house needs only these:
  chorus-client --server ADDRESS:4010 --control ADDRESS:4020 --zone ROOM --endpoint SPEAKER \\
      --identity-dir DIR --rejoin --no-delay-log

the server and the room:
  --server <host:port>        the server's address for sound (its port 4010)
  --discover                  look for a server by multicast DNS first, for a second, and use
                              --server when none answers
  --discover-ms <ms>          the same, for this long
  --no-server                 have no fixed address, only what --discover finds
  --control <host:port>       the server's control address (its port 4020): the room's volume and
                              mute, and which group the room plays in
  --zone <id>                 the room this speaker plays (default: default)
  --endpoint <id>             this speaker's own id, which it keeps (default: endpoint)
  --endpoint-id <id>          the id the server knows its key by, if not --endpoint's
  --transport <wired|wireless>  the kind of room, as the server's --zone says it (default wired)
  --rejoin                    connect again whenever the connection ends (default: run once)
  --rejoin-max-ms <ms>        the longest wait before connecting again (default 2000)

identity (to play, one of the two):
  --identity-dir <dir>        where this speaker's key and the server's are kept; without them the
                              server refuses it as somebody else
  --ephemeral-identity        a key for this run only (tests)

sound:
  --device <name>             the ALSA device to play on (default: default; `aplay -L` lists them)
  --max-volume <0.000-1.000>  never play louder than this, whatever the server says (default 1.000)
  --two-way crossover-hz=<hz>,woofer=<n>,tweeter=<n>
                              this device drives a woofer and a tweeter, split here
  --output-channels <n>       open the device with n channels, each fed by an --output
  --output <n>=<source>[,gain-db=<db>][,delay-us=<us>]
                              what device channel n plays, for example 0=FL or 2=FL+FR (repeatable)
  --low-latency <on|off>      play a TV with the short delay, on a wired speaker (default on)
  --low-latency-target-us <us>  the device's own delay then (default 4000)
  --rt-priority <n>           play under a real-time priority (default: none)
  --rttime-us <us>            the CPU time that priority may take at once (default 200000)

inputs and controls:
  --line-in <device>          offer this ALSA capture device as an input any room can play
  --line-in-name <name> --line-in-kind <line_in|optical|hdmi_arc>
  --line-in-rate-hz <hz> --line-in-channels <1|2>
  --line-in-format <pcm_s16le|pcm_s24le|pcm_f32le>
                              what it is called, what it is and how it is captured
                              (default line_in, 48000, 2, pcm_s16le)
  --cec <device>              follow the TV's remote and power through this /dev/cecN
  --cec-arc --cec-autoplay-on-power <on|off> --cec-osd-name <name>
                              ask the TV for its sound (off), play it when the TV comes on (on),
                              the name the TV shows (chorus)
  --front-panel <file>        the buttons and the light this file describes
  --visualizer-bands <n>      ask for the visualizer's data, 0 to 64 bands, and log it (default 0)

records and checks:
  --delay-log <file>          where the delay log goes; it only grows (default chorus-delay.log)
  --no-delay-log              write none
  --probe-device              say whether --device opens, then exit
  --require-pacing            with it: fail if the device reports no delay
  --probe-line-in             say whether --line-in captures, then exit

for tests and measurements (the defaults are what a speaker needs):
  --min-us <us> --max-us <us> --start-fill-us <us> --device-target-us <us>
  --playout-latency-us <us> --overflow-skew-ppm <ppm>
  --sync-interval-ms <ms> --filter-window <n> --smoothing-alpha <x>
  --hard-resync-threshold-us <us> --max-correction-ppm <x> --staleness-limit-ms <ms>
  --max-rtt-us <us> --mute-us <us> --run-seconds <n> --offsets-out <file> --free-run

  -h, --help                  print this and exit 0

docs/linux-endpoint.md is the guide to a speaker that is a small Linux computer.
";

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::TEXT;

    #[test]
    fn the_help_names_the_flags_the_parser_takes_and_no_others() {
        // The parser's own list is a `match`, so it is read out of the source.
        let arms = include_str!("config.rs")
            .split_once("match arg.as_str() {")
            .and_then(|(_, rest)| rest.split_once("other =>"))
            .map(|(arms, _)| arms)
            .expect("the parser matches on each argument");
        let mut taken: BTreeSet<&str> = arms
            .split('"')
            .filter(|word| word.starts_with("--"))
            .collect();
        assert!(taken.contains("--server") && taken.contains("--max-volume"));
        // `main` answers this one before anything is parsed.
        taken.insert("--help");

        let named: BTreeSet<&str> = TEXT
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .filter(|word| word.starts_with("--"))
            .collect();
        assert_eq!(named, taken);
    }
}
