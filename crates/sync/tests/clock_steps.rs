//! A clock that steps under a running session: a paused or restarted server, an
//! endpoint that slept (`fixtures/sync/clock-steps`).
//!
//! `firmware/tests/test_sync.c` holds the C filter to the same files, line by
//! line. Nothing here writes into `fixtures/`.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use chorus_sync::crosscheck::{clock_step_cases, clock_step_dir};
use chorus_sync::OffsetFilter;

/// How far the filtered offset is from each exchange's own, that exchange's
/// round trip, and the clock steps counted by then.
fn follow(name: &str) -> Vec<(f64, f64, u32)> {
    let case = clock_step_cases()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no run named {}", name));
    let mut filter = OffsetFilter::new(case.filter.0, case.filter.1);
    case.exchanges
        .iter()
        .map(|x| {
            let (rtt, offset) = (x.rtt_ns() as f64, x.offset_ns() as f64);
            let filtered = filter.push(x.t3_ns as f64, rtt, offset);
            ((filtered - offset).abs(), rtt, filter.clock_steps())
        })
        .collect()
}

#[test]
fn regenerating_reproduces_every_committed_file_byte_for_byte() {
    let mut named = BTreeSet::new();
    for case in clock_step_cases() {
        let committed = fs::read_to_string(case.path()).unwrap_or_else(|e| {
            panic!(
                "{} is unreadable ({}); run `make sync-vectors`",
                case.path().display(),
                e
            )
        });
        assert!(
            committed == case.text(),
            "{} is not what this filter makes of its exchanges: run `make sync-vectors`, and \
             change the C filter with it",
            case.path().display()
        );
        named.insert(case.path());
    }
    let present: BTreeSet<_> = fs::read_dir(clock_step_dir())
        .expect("the directory is readable")
        .map(|entry| entry.expect("a readable entry").path())
        .collect();
    assert_eq!(present, named, "every file there is one this test reads");
}

#[test]
fn a_clock_that_stepped_is_followed_from_the_first_exchange_after_it() {
    // Sixty exchanges, then the step. With the exchanges from before it kept,
    // the filter goes on choosing them for up to a window and then moves over by
    // a sixteenth of the step at a time: a minute and more.
    for name in ["server-paused", "server-restarted", "endpoint-slept"] {
        for (i, (error_ns, rtt_ns, steps)) in follow(name).into_iter().enumerate() {
            assert_eq!(steps, u32::from(i >= 60), "{}: exchange {}", name, i);
            assert!(
                error_ns <= rtt_ns,
                "{}: after exchange {} the offset in use is {} ns from what it measured in a \
                 round trip of {} ns",
                name,
                i,
                error_ns,
                rtt_ns
            );
        }
    }
}

#[test]
fn a_network_however_bad_is_not_a_clock_that_stepped() {
    let followed = follow("wifi-bursts");
    let longest = followed.iter().map(|f| f.1).fold(0.0, f64::max);
    assert!(
        longest > 20e6,
        "the bursts are in it: the longest round trip is {} ns",
        longest
    );
    assert!(followed.iter().all(|f| f.2 == 0));
}

#[test]
fn the_filter_in_the_vectors_is_the_configured_one() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/sync.conf");
    let text = fs::read_to_string(&path).expect("config/sync.conf is readable");
    let configured = |key: &str| -> f64 {
        text.lines()
            .filter_map(|line| line.split('#').next().unwrap_or("").split_once('='))
            .find(|(k, _)| k.trim() == key)
            .unwrap_or_else(|| panic!("config/sync.conf has no {}", key))
            .1
            .trim()
            .parse()
            .expect("a number")
    };
    for case in clock_step_cases() {
        assert_eq!(configured("filter_window"), case.filter.0 as f64);
        assert_eq!(configured("smoothing_alpha"), case.filter.1);
    }
}
