//! The state file, written by a thread of its own: the `state-writer`.
//!
//! Every change to the room model is made under one lock, and everybody needs
//! that lock: the worker that answers a command, the conductor that carries
//! the change to the speakers, a session that starts, the UPnP renderers. The
//! file used to be written under it too, and a write waits for the disk
//! twice, so a disk that was busy for five seconds held all of them for five
//! seconds and the person who made the change got no answer. Now a change is
//! handed over ([`StateFile::hand_over`]: a copy, under a short lock) and
//! this thread, which exists only with `--state-file`, is the only one that
//! waits for the disk.
//!
//! What is handed over is the whole state, so only the newest one matters:
//! the changes made while a write is under way become one write after it.
//!
//! An answer still waits for the disk, but for [`ANSWER_WAIT`] at the most
//! ([`StateFile::settle`]). With a disk that keeps up, a change that was
//! answered is a change that a server killed the next instant comes back
//! with; with one that does not, the change is in force, is answered, and is
//! in the file as soon as the disk takes it
//! (docs/decisions/0000-the-state-file-has-a-writer-of-its-own.md).
//!
//! Control code: it touches no PCM, and its only clock is the monotonic one,
//! for those bounds. `audio-path.conf` records it as excluded.

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use chorus_control::persist;
use chorus_control::zones::Zones;

/// How long an answer waits for the disk to have its change, at the most.
///
/// Short enough that a person does not feel it, and counted from the OLDEST
/// change the disk does not have: once the disk is behind by more than this,
/// nobody waits for it at all. That matters because the app sends one command
/// at a time, each after the answer to the last one.
pub const ANSWER_WAIT: Duration = Duration::from_millis(100);

/// A write that took at least this long is said on standard error.
const SLOW_WRITE: Duration = Duration::from_secs(1);

/// How long the end of a run waits for the last changes to reach the disk.
pub const FAREWELL_WAIT: Duration = Duration::from_secs(2);

/// What puts one state on the disk, or says why it could not.
type Write = dyn Fn(&Zones) -> Result<(), String> + Send + Sync;

/// The state file: what waits to be written, and who waits for it.
pub struct StateFile {
    write: Box<Write>,
    answer_wait: Duration,
    desk: Mutex<Desk>,
    /// A state was handed over, a write ended, or the run is over.
    moved: Condvar,
}

#[derive(Default)]
struct Desk {
    /// The newest state no write has begun on, and when the first of the
    /// changes in it was handed over.
    next: Option<(Zones, Instant)>,
    /// When the first of the changes in the write under way was handed over.
    writing: Option<Instant>,
    /// How many changes were handed over.
    handed: u64,
    /// How many of them a write has ended for, whether it worked or not.
    tried: u64,
    /// How many of them the disk has.
    saved: u64,
    /// The run is over: the writer ends once nothing is left to write.
    closing: bool,
}

impl Desk {
    /// How long an answer may still wait at `now` when it may wait `most`,
    /// counted from the oldest change no write has ended for; `None` when it
    /// may not.
    fn patience(&self, most: Duration, now: Instant) -> Option<Duration> {
        let oldest = self
            .writing
            .or(self.next.as_ref().map(|(_, since)| *since))?;
        most.checked_sub(now.saturating_duration_since(oldest))
            .filter(|left| !left.is_zero())
    }
}

impl StateFile {
    /// The state file at `path`. Nothing is written until a thread runs
    /// [`StateFile::run`]; what was handed over before that waits for it.
    pub fn new(path: PathBuf) -> StateFile {
        StateFile::written_by(
            ANSWER_WAIT,
            Box::new(move |zones| persist::write_file(&path, zones).map_err(|e| e.to_string())),
        )
    }

    fn written_by(answer_wait: Duration, write: Box<Write>) -> StateFile {
        StateFile {
            write,
            answer_wait,
            desk: Mutex::new(Desk::default()),
            moved: Condvar::new(),
        }
    }

    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.desk.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, desk: MutexGuard<'a, Desk>, limit: Duration) -> MutexGuard<'a, Desk> {
        self.moved
            .wait_timeout(desk, limit)
            .unwrap_or_else(PoisonError::into_inner)
            .0
    }

    /// Write `zones` as soon as the disk is free, in place of anything still
    /// waiting. Never waits for the disk, so it may be called with the room
    /// model held.
    pub fn hand_over(&self, zones: &Zones) {
        let zones = zones.clone();
        let mut desk = self.desk();
        let since = match desk.next.take() {
            Some((_, since)) => since,
            None => Instant::now(),
        };
        desk.next = Some((zones, since));
        desk.handed += 1;
        drop(desk);
        self.moved.notify_all();
    }

    /// Wait until the disk has every change made so far, for [`ANSWER_WAIT`]
    /// at the most. For whoever is about to answer the person who made one,
    /// and never called with the room model held.
    pub fn settle(&self) {
        let mut desk = self.desk();
        let mine = desk.handed;
        while desk.tried < mine {
            let Some(left) = desk.patience(self.answer_wait, Instant::now()) else {
                return;
            };
            desk = self.wait(desk, left);
        }
    }

    /// How many changes are in force that the disk does not have: 0 when the
    /// file holds the state as it stands.
    pub fn unsaved(&self) -> u64 {
        let desk = self.desk();
        desk.handed - desk.saved
    }

    /// The writer's loop: run on the `state-writer` thread, created with the
    /// rest of the population before the scheduling report. Returns when the
    /// run is over and everything handed over has been written.
    pub fn run(&self) {
        while let Some((zones, changes)) = self.next() {
            let began = Instant::now();
            let written = (self.write)(&zones);
            let took = began.elapsed();
            self.ended(changes, written.is_ok());
            // Said after whoever waited has been let go.
            if let Err(e) = written {
                eprintln!(
                    "chorus-server: the zone state could not be persisted: {}. The change is in \
                     force in this process and will NOT survive a restart",
                    e
                );
            }
            if took >= SLOW_WRITE {
                eprintln!(
                    "chorus-server: state-file slow write_ms={} unsaved={}",
                    took.as_millis(),
                    self.unsaved()
                );
            }
        }
    }

    /// The next state to write, waited for, and how many changes the disk has
    /// tried once it is written; `None` when the run is over and nothing is
    /// left.
    fn next(&self) -> Option<(Zones, u64)> {
        let mut desk = self.desk();
        loop {
            if let Some((zones, since)) = desk.next.take() {
                desk.writing = Some(since);
                return Some((zones, desk.handed));
            }
            if desk.closing {
                return None;
            }
            desk = self
                .moved
                .wait(desk)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn ended(&self, changes: u64, worked: bool) {
        let mut desk = self.desk();
        desk.writing = None;
        desk.tried = changes;
        if worked {
            desk.saved = changes;
        }
        drop(desk);
        self.moved.notify_all();
    }

    /// The run is over: end the writer once it has written what it was
    /// handed, and wait for that for `limit` at the most.
    fn close(&self, limit: Duration) {
        let until = Instant::now() + limit;
        let mut desk = self.desk();
        desk.closing = true;
        self.moved.notify_all();
        while desk.tried < desk.handed {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            desk = self.wait(desk, left);
        }
    }
}

/// The supervisor's end of a clean stop: dropped when the run ends, it gives
/// the disk [`FAREWELL_WAIT`] to take the changes it does not have yet before
/// the process exits.
pub struct Farewell(pub Arc<StateFile>);

impl Drop for Farewell {
    fn drop(&mut self) {
        self.0.close(FAREWELL_WAIT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::mpsc::{self, Receiver, Sender};
    use std::thread::{self, JoinHandle};

    use chorus_control::zones::Zone;

    /// Longer than any test runs: a wait this long that ends was ended.
    const FOREVER: Duration = Duration::from_secs(3600);

    /// A disk that ends each write when the test says so, and how.
    struct Disk {
        /// The room of each state a write began on.
        begun: Receiver<String>,
        ends: Sender<Result<(), String>>,
        writer: JoinHandle<()>,
    }

    fn disk(answer_wait: Duration) -> (Arc<StateFile>, Disk) {
        let (begin, begun) = mpsc::channel();
        let (ends, end) = mpsc::channel();
        let end = Mutex::new(end);
        let file = Arc::new(StateFile::written_by(
            answer_wait,
            Box::new(move |zones| {
                let _ = begin.send(zones.zones()[0].id.clone());
                // The test is over and tells nothing: the write ends.
                end.lock().unwrap().recv().unwrap_or(Ok(()))
            }),
        ));
        let writer = {
            let file = Arc::clone(&file);
            thread::spawn(move || file.run())
        };
        (
            file,
            Disk {
                begun,
                ends,
                writer,
            },
        )
    }

    /// A state that is told from another by its one room.
    fn state(room: &str) -> Zones {
        let mut zones = Zones::new("127.0.0.1:4010");
        zones.add(Zone::new(room)).unwrap();
        zones
    }

    #[test]
    fn what_changes_during_a_write_is_one_write_after_it_and_the_newest_state() {
        let (file, disk) = disk(FOREVER);
        file.hand_over(&state("first"));
        assert_eq!(disk.begun.recv().unwrap(), "first");
        // The disk does not answer, and neither change waits for it.
        file.hand_over(&state("second"));
        file.hand_over(&state("third"));
        assert_eq!(file.unsaved(), 3);

        disk.ends.send(Ok(())).unwrap();
        assert_eq!(disk.begun.recv().unwrap(), "third");
        assert_eq!(file.unsaved(), 2, "the disk has the first alone");
        disk.ends.send(Ok(())).unwrap();
        file.settle();
        assert_eq!(file.unsaved(), 0);
        assert!(
            disk.begun.try_recv().is_err(),
            "and nothing more is written"
        );
    }

    #[test]
    fn an_answer_waits_for_a_disk_that_keeps_up() {
        let (file, disk) = disk(FOREVER);
        file.hand_over(&state("kitchen"));
        assert_eq!(disk.begun.recv().unwrap(), "kitchen");
        let ends = disk.ends.clone();
        let later = thread::spawn(move || {
            // Only so that an answer that did not wait is there first; one
            // that waits is right however long this takes.
            thread::sleep(Duration::from_millis(50));
            ends.send(Ok(())).unwrap();
        });
        file.settle();
        assert_eq!(file.unsaved(), 0, "answered with the change on the disk");
        later.join().unwrap();
    }

    #[test]
    fn an_answer_does_not_wait_for_a_disk_that_does_not_answer() {
        let (file, disk) = disk(Duration::from_millis(1));
        file.hand_over(&state("kitchen"));
        assert_eq!(disk.begun.recv().unwrap(), "kitchen");
        file.settle();
        assert_eq!(file.unsaved(), 1, "answered with the write still under way");
    }

    #[test]
    fn the_wait_is_counted_from_the_oldest_change_the_disk_does_not_have() {
        const MOST: Duration = Duration::from_millis(100);
        let first = Instant::now();
        let at = |ms: u64| first + Duration::from_millis(ms);
        let mut desk = Desk {
            writing: Some(first),
            next: Some((state("kitchen"), at(60))),
            ..Desk::default()
        };
        let left = |desk: &Desk, ms| desk.patience(MOST, at(ms)).map(|d| d.as_millis());
        assert_eq!(left(&desk, 99), Some(1));
        assert_eq!(left(&desk, 100), None, "a change made now does not wait");
        // That write ended, so the oldest change is one of those after it.
        desk.writing = None;
        assert_eq!(left(&desk, 100), Some(60));
        assert_eq!(left(&desk, 160), None);
    }

    #[test]
    fn a_state_that_could_not_be_written_is_unsaved_until_a_later_one_is() {
        let (file, disk) = disk(FOREVER);
        disk.ends.send(Err("the disk is full".to_string())).unwrap();
        file.hand_over(&state("first"));
        file.settle();
        assert_eq!(file.unsaved(), 1, "answered, and not said to be saved");
        disk.ends.send(Ok(())).unwrap();
        file.hand_over(&state("second"));
        file.settle();
        assert_eq!(file.unsaved(), 0);
    }

    #[test]
    fn the_end_of_a_run_writes_what_is_left_and_ends_the_writer() {
        let (file, disk) = disk(Duration::ZERO);
        file.hand_over(&state("first"));
        assert_eq!(disk.begun.recv().unwrap(), "first");
        file.hand_over(&state("second"));
        // It does not wait for ever.
        file.close(Duration::ZERO);
        assert_eq!(file.unsaved(), 2);
        disk.ends.send(Ok(())).unwrap();
        disk.ends.send(Ok(())).unwrap();
        file.close(FOREVER);
        assert_eq!(file.unsaved(), 0);
        assert_eq!(disk.begun.recv().unwrap(), "second");
        disk.writer.join().unwrap();
    }
}
