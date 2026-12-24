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

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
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

/// The most the middle one of the timed broadcasts may take: far more than
/// handing one message to some thirty queues does.
const MIDDLE_LIMIT: Duration = Duration::from_millis(10);

/// The middle one of `times`. Both timed tests keep the control fanout
/// dropping stalled subscribers all the while, so a wait for one is in every
/// time; a pause of the host is in a few of them, and moves the slowest and
/// not the middle.
fn middle(mut times: Vec<Duration>) -> Duration {
    times.sort();
    times[times.len() / 2]
}

#[test]
fn a_stalled_subscriber_does_not_delay_another_ones_fanout() {
    let fanout = ControlFanout::new();
    let reading = fanout.subscribe();

    // One more subscriber that never reads joins before every broadcast. From
    // the first one at its ceiling on, each broadcast finds one full queue
    // and drops its subscriber, and each of those is timed.
    let broadcasts = CONTROL_QUEUE_LIMIT * 10;
    let mut stalled = Vec::new();
    let mut times = Vec::new();
    for index in 0..broadcasts {
        stalled.push(fanout.subscribe());
        let dropped = fanout.dropped_subscribers();
        let started = Instant::now();
        fanout.broadcast(Arc::new(format!("state {}", index)));
        let took = started.elapsed();
        if fanout.dropped_subscribers() > dropped {
            times.push(took);
        }
        assert_eq!(
            reading.recv().unwrap().as_str(),
            format!("state {}", index),
            "the reading subscriber gets every message, in order"
        );
    }
    assert_eq!(times.len(), broadcasts - CONTROL_QUEUE_LIMIT);
    let typical = middle(times);
    assert!(
        typical < MIDDLE_LIMIT,
        "half of the broadcasts that met a stalled subscriber took {:?} or more; it must never \
         make one wait",
        typical
    );
}

#[test]
fn a_stalled_control_subscriber_does_not_block_or_reorder_the_audio_path() {
    use chorus_server::stream::{Fanout, Outbound};

    let audio = Fanout::new();
    let control = Arc::new(ControlFanout::new());
    let (_listening_tx, listening) = audio.subscribe();
    let control_reader = control.subscribe();

    // The control fanout is driven hard from its own thread for as long as
    // the audio fanout carries a numbered stream on this one. A subscriber
    // that never reads joins before every control broadcast, so all but the
    // first few drop one.
    let done = Arc::new(AtomicBool::new(false));
    let control_thread = {
        let control = Arc::clone(&control);
        let done = Arc::clone(&done);
        thread::spawn(move || {
            let mut stalled = VecDeque::new();
            let mut sent = 0usize;
            while !done.load(Ordering::Relaxed) {
                stalled.push_back(control.subscribe());
                control.broadcast(Arc::new(format!("state {}", sent)));
                assert_eq!(
                    control_reader.recv().unwrap().as_str(),
                    format!("state {}", sent),
                    "the control subscriber that reads gets every message, in order"
                );
                sent += 1;
                // The oldest has been dropped by now: it was at its ceiling.
                if stalled.len() > CONTROL_QUEUE_LIMIT {
                    stalled.pop_front();
                }
            }
            sent
        })
    };
    while control.dropped_subscribers() == 0 {
        assert!(!control_thread.is_finished(), "the control thread ended");
        thread::yield_now();
    }

    // Below the audio fanout's own ceiling, so that this test is about the
    // control fanout's effect on the audio path and never about the audio
    // fanout's own bound, which crates/server's suite already asserts.
    let chunks = chorus_server::stream::SUBSCRIBER_QUEUE_LIMIT - 1;
    let mut times = Vec::new();
    for index in 0..chunks {
        let frame = Outbound::Frame(Arc::new((index as u32).to_be_bytes().to_vec()));
        let started = Instant::now();
        audio.broadcast(frame);
        times.push(started.elapsed());
    }
    done.store(true, Ordering::Relaxed);
    let sent = control_thread.join().expect("the control thread finished");

    // Order: exactly the frames that were sent, in the order they were sent.
    for index in 0..chunks {
        match listening.recv().expect("the audio subscriber has them all") {
            Outbound::Frame(bytes) => assert_eq!(
                bytes.as_slice(),
                &(index as u32).to_be_bytes(),
                "the audio path was reordered"
            ),
            other => panic!("expected an audio frame, got {:?}", other),
        }
    }
    let typical = middle(times);
    assert!(
        typical < MIDDLE_LIMIT,
        "half of the audio broadcasts took {:?} or more with stalled control subscribers beside \
         them",
        typical
    );
    assert_eq!(audio.dropped(), 0, "no audio was dropped");
    assert_eq!(
        control.dropped_subscribers(),
        (sent - CONTROL_QUEUE_LIMIT) as u64,
        "every stalled one went at its ceiling"
    );
}
