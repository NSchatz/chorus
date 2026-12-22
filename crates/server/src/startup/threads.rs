//! The scheduling report's phase of a start: every thread has been created,
//! and what they run under is compared with what the kernel says before the
//! audio socket is bound.

use std::sync::mpsc;

use chorus_hostctl::ThreadRegistry;

use super::{Refused, EXIT_INCOMPLETE_INVENTORY, EXIT_UNDECLARED_THREAD};
use crate::hostreport::{scheduling_report, SchedulingVerdict};

/// Wait for the threads to report themselves on `came_up`, then print the
/// scheduling report. It is taken over the whole population, `expected`
/// threads, or not at all.
///
/// Returns only once every sender of `came_up` is dropped, so the caller drops
/// its own first.
pub fn grade_threads(
    came_up: &mpsc::Receiver<()>,
    expected: usize,
    registry: &ThreadRegistry,
) -> Result<(), Refused> {
    let mut up = 0usize;
    while came_up.recv().is_ok() {
        up += 1;
    }
    if up != expected {
        return Err(Refused::new(
            EXIT_INCOMPLETE_INVENTORY,
            "the thread inventory could not be completed",
            format!(
                "{} of {} threads reported themselves before the scheduling report was taken, so \
                 this run cannot say whether a thread is real-time without having been reported, \
                 and it will not claim that it can",
                up, expected
            ),
        )
        .stopped(
            "chorus-server: stopped reason=incomplete-thread-inventory chunks_sent=0 played=0",
        ));
    }

    let (lines, verdict) = scheduling_report(registry);
    for line in &lines {
        println!("chorus-server: {}", line);
    }
    match verdict {
        SchedulingVerdict::Agreed => Ok(()),
        // The one refusal here with no `stopped` line.
        SchedulingVerdict::Undeclared { count } => Err(Refused::new(
            EXIT_UNDECLARED_THREAD,
            "the scheduling report and the kernel disagree",
            format!(
                "{} threads run under a real-time policy that was not reported",
                count
            ),
        )),
        SchedulingVerdict::InventoryIncomplete { reason } => Err(Refused::new(
            EXIT_INCOMPLETE_INVENTORY,
            "the thread inventory could not be completed",
            format!(
                "{}; so this run cannot say whether a thread is real-time without having \
                 been reported, and it will not claim that it can",
                reason
            ),
        )
        .stopped(
            "chorus-server: stopped reason=incomplete-thread-inventory chunks_sent=0 played=0",
        )),
    }
}
