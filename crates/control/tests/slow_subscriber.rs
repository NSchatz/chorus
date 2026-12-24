//! AC-11, the subscriber that stops reading.
//!
//! "IF a control subscriber stops reading, or disconnects mid-write THEN THE
//! SYSTEM SHALL drop that subscriber at a bounded queue ceiling, count what it
//! dropped, report the count, and SHALL NOT delay any other subscriber's
//! fanout and SHALL NOT block or reorder the audio path."
//!
//! Four clauses, four assertions. The last one is the one that could be waved
//! at rather than shown, so it is shown: a real `chorus_server::stream::Fanout`
//! carrying real audio items runs beside a control fanout whose subscriber has
//! stalled, and the audio subscriber's sequence is checked for both delay and
//! order.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use chorus_control::fanout::{ControlFanout, CONTROL_QUEUE_LIMIT};

#[test]
fn a_stalled_subscriber_is_dropped_at_the_ceiling_and_what_it_lost_is_counted() {
    let fanout = ControlFanout::new();
    let reading = fanout.subscribe();
    let stalled = fanout.subscribe();

    for index in 0..CONTROL_QUEUE_LIMIT {
        assert_eq!(
            fanout.broadcast(Arc::new(format!("state {}", index))),
            2,
            "at the ceiling and not past it, both are still attached"
        );
        assert!(reading.recv().is_ok());
    }
    assert_eq!(fanout.dropped_subscribers(), 0);

    assert_eq!(
        fanout.broadcast(Arc::new("one too many".to_string())),
        1,
        "past the ceiling the stalled subscriber is gone"
    );
    assert_eq!(fanout.dropped_subscribers(), 1);
    assert_eq!(
        fanout.dropped_messages(),
        CONTROL_QUEUE_LIMIT as u64 + 1,
        "what it never read is counted, not only the one that would not fit"
    );
    assert!(
        fanout.report().contains("dropped_subscribers=1"),
        "the count has to be REPORTED: {}",
        fanout.report()
    );
    assert!(
        fanout
            .report()
            .contains(&format!("dropped_messages={}", CONTROL_QUEUE_LIMIT + 1)),
        "{}",
        fanout.report()
    );

    // Everything the stalled one had queued is still readable from its end;
    // dropping a subscriber closes the sender, it does not empty the queue.
    let mut held = 0;
    // Empty and Disconnected both end it.
    while stalled.try_recv().is_ok() {
        held += 1;
    }
    assert_eq!(held, CONTROL_QUEUE_LIMIT, "it held exactly its ceiling");
}

#[test]
fn a_subscriber_that_disconnected_mid_write_is_dropped_and_nobody_else_notices() {
    let fanout = ControlFanout::new();
    let reading = fanout.subscribe();
    let gone = fanout.subscribe();
    drop(gone);
    assert_eq!(fanout.broadcast(Arc::new("state".to_string())), 1);
    assert_eq!(fanout.subscribers(), 1);
    assert_eq!(reading.recv().unwrap().as_str(), "state");
}

/// Rounds of the two timed tests. In each one a subscriber stalls, on fanouts
/// of its own, so a wait for it would be in every round's slowest broadcast. A
/// pause of the host is in a few rounds: it moves the slowest of them, and not
/// the middle one.
const ROUNDS: usize = 31;

/// The most the slowest broadcast of the middle round may take: far more than
/// handing one message to two queues does.
const MIDDLE_LIMIT: Duration = Duration::from_millis(10);

/// The middle one of `times`.
fn middle(mut times: Vec<Duration>) -> Duration {
    times.sort();
    times[times.len() / 2]
}

#[test]
fn a_stalled_subscriber_does_not_delay_another_ones_fanout() {
    let mut slowest = Vec::new();
    for _ in 0..ROUNDS {
        let fanout = ControlFanout::new();
        let reading = fanout.subscribe();
        let _stalled = fanout.subscribe();

        // Past the ceiling, so the stalled subscriber is filled, dropped, and
        // the last ones are served with it gone. Every broadcast is timed.
        let mut worst = Duration::ZERO;
        for index in 0..CONTROL_QUEUE_LIMIT + 4 {
            let started = Instant::now();
            fanout.broadcast(Arc::new(format!("state {}", index)));
            worst = worst.max(started.elapsed());
            assert_eq!(
                reading.recv().unwrap().as_str(),
                format!("state {}", index),
                "the reading subscriber gets every message, in order"
            );
        }
        assert_eq!(fanout.dropped_subscribers(), 1, "the stalled one did go");
        slowest.push(worst);
    }
    let typical = middle(slowest);
    assert!(
        typical < MIDDLE_LIMIT,
        "in half of the rounds a broadcast took {:?} or more; a stalled subscriber must never \
         make one wait",
        typical
    );
}

#[test]
fn a_stalled_control_subscriber_does_not_block_or_reorder_the_audio_path() {
    use chorus_server::stream::{Fanout, Outbound, SUBSCRIBER_QUEUE_LIMIT};

    let mut slowest = Vec::new();
    for _ in 0..ROUNDS {
        let audio = Fanout::new();
        let control = Arc::new(ControlFanout::new());
        let (_listening_tx, listening) = audio.subscribe();
        let _stalled_control = control.subscribe();
        let control_reader = control.subscribe();

        // The control fanout is driven hard from its own thread until its last
        // broadcast finds the subscriber that never reads at its ceiling.
        let control_thread = {
            let control = Arc::clone(&control);
            thread::spawn(move || {
                for index in 0..=CONTROL_QUEUE_LIMIT {
                    control.broadcast(Arc::new(format!("state {}", index)));
                    assert_eq!(
                        control_reader.recv().unwrap().as_str(),
                        format!("state {}", index),
                        "the control subscriber that reads gets every message, in order"
                    );
                }
            })
        };

        // The audio fanout carries a numbered stream on this one until that
        // has happened, and one frame more, so the drop is always beside it.
        let mut worst = Duration::ZERO;
        let (mut sent, mut heard) = (0u32, 0u32);
        loop {
            // Asked in this order: a control thread that has ended had its
            // drop before, unless it failed.
            let ended = control_thread.is_finished();
            let last = control.dropped_subscribers() > 0;
            assert!(last || !ended, "the control thread ended early");

            let frame = Outbound::Frame(Arc::new(sent.to_be_bytes().to_vec()));
            let started = Instant::now();
            audio.broadcast(frame);
            worst = worst.max(started.elapsed());
            sent += 1;

            // Order: exactly the frames that were sent, in the order they were
            // sent. They are read below the audio fanout's own ceiling, so that
            // this test is about the control fanout's effect on the audio path
            // and never about the audio fanout's own bound, which
            // crates/server's suite already asserts.
            if last || (sent - heard) as usize == SUBSCRIBER_QUEUE_LIMIT - 1 {
                while heard < sent {
                    match listening.recv().expect("the audio subscriber has them all") {
                        Outbound::Frame(bytes) => assert_eq!(
                            bytes.as_slice(),
                            &heard.to_be_bytes(),
                            "the audio path was reordered"
                        ),
                        other => panic!("expected an audio frame, got {:?}", other),
                    }
                    heard += 1;
                }
            }
            if last {
                break;
            }
            thread::yield_now();
        }
        control_thread.join().expect("the control thread finished");
        assert_eq!(audio.dropped(), 0, "no audio was dropped");
        assert_eq!(control.dropped_subscribers(), 1, "the stalled one did go");
        slowest.push(worst);
    }
    let typical = middle(slowest);
    assert!(
        typical < MIDDLE_LIMIT,
        "in half of the rounds an audio broadcast took {:?} or more with a stalled control \
         subscriber beside it",
        typical
    );
}
