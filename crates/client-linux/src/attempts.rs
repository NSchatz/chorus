//! What an endpoint says about its attempts to play, so that a day without its
//! server is not two hundred thousand lines in the journal.
//!
//! With `--rejoin` a failed attempt is made again within two seconds, for as
//! long as it takes, and each one says where it looked, what it dialled and
//! how that ended: five lines or more. Said every time, they push the lines
//! that tell what happened first out of the journal of a small computer.
//!
//! So a failure is said in full once, and then as one line a minute for as
//! long as it goes on ([`AGAIN_US`]). The lines of an attempt that follows a
//! failed one are kept back until it is known how it goes: they are printed,
//! in their order, when it gets further than the last one did or fails in
//! another way, and only counted when it fails the same way again.

/// How long a failure that goes on is not said again, in microseconds.
pub const AGAIN_US: u64 = 60_000_000;

/// The failures remembered at once. An endpoint goes round between a few (the
/// address it was given, the one it discovered); the oldest is forgotten first.
const REMEMBERED: usize = 8;

/// One line for whoever reads the endpoint's output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// How it goes: standard output.
    Status(String),
    /// What went wrong: standard error.
    Report(String),
}

/// How far an attempt got.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reached {
    /// No server yet.
    #[default]
    Nothing,
    /// A server opened the session.
    Server,
    /// The sound card is open: from here on it plays.
    Device,
}

/// The attempts of one endpoint, one after the other.
#[derive(Debug, Default)]
pub struct Attempts {
    /// The lines of the attempt under way, while they are kept back.
    kept: Option<Vec<Line>>,
    /// What went wrong last in the attempt under way.
    wrong: String,
    reached: Reached,
    last_reached: Reached,
    said: Vec<Said>,
}

/// A failure that was said.
#[derive(Debug)]
struct Said {
    what: String,
    at_us: u64,
    again: u64,
}

impl Attempts {
    /// A line of the attempt under way: handed back when it is to be printed
    /// now, kept otherwise.
    pub fn say(&mut self, line: Line) -> Option<Line> {
        if let Line::Report(what) = &line {
            self.wrong.clone_from(what);
        }
        match self.kept.as_mut() {
            Some(kept) => {
                kept.push(line);
                None
            }
            None => Some(line),
        }
    }

    /// The attempt got as far as `reached`: what to print now. Further than
    /// the attempt before it is news, and so is every failure after that.
    pub fn reached(&mut self, reached: Reached) -> Vec<Line> {
        self.reached = reached;
        if reached <= self.last_reached {
            return Vec::new();
        }
        self.said.clear();
        self.let_out()
    }

    /// The attempt is over and another follows: what to print now.
    pub fn ended(&mut self, now_us: u64) -> Vec<Line> {
        self.last_reached = std::mem::take(&mut self.reached);
        let what = std::mem::take(&mut self.wrong);
        if self.last_reached == Reached::Device {
            // It played, or was about to: the next one starts afresh.
            self.last_reached = Reached::Nothing;
            return self.let_out();
        }
        let kept = self.kept.replace(Vec::new()).unwrap_or_default();
        if let Some(said) = self.said.iter_mut().find(|s| s.what == what) {
            said.again += 1;
            let since_us = now_us.saturating_sub(said.at_us);
            if since_us < AGAIN_US {
                return Vec::new();
            }
            let line = Line::Report(format!(
                "{} (as before: {} more attempts in {} s)",
                what,
                said.again,
                since_us / 1_000_000
            ));
            said.at_us = now_us;
            said.again = 0;
            return vec![line];
        }
        if self.said.len() == REMEMBERED {
            self.said.remove(0);
        }
        self.said.push(Said {
            what,
            at_us: now_us,
            again: 0,
        });
        kept
    }

    /// Whatever is kept back, and nothing is kept back after it: for the last
    /// attempt there is.
    pub fn let_out(&mut self) -> Vec<Line> {
        self.kept.take().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: u64 = 1_000_000;

    fn status(text: &str) -> Line {
        Line::Status(text.to_string())
    }

    fn report(text: &str) -> Line {
        Line::Report(text.to_string())
    }

    /// One attempt that gets as far as `reached` and then fails with `wrong`,
    /// ended at `now_us`, and every line it printed.
    fn attempt(a: &mut Attempts, reached: Reached, wrong: &str, now_us: u64) -> Vec<Line> {
        let mut out = Vec::new();
        out.extend(a.say(status("starting")));
        for step in [Reached::Server, Reached::Device] {
            if step <= reached {
                out.extend(a.reached(step));
                out.extend(a.say(status("got further")));
            }
        }
        out.extend(a.say(report(wrong)));
        out.extend(a.say(status("stopped")));
        out.extend(a.ended(now_us));
        out
    }

    #[test]
    fn a_server_that_stays_away_is_said_once_and_then_once_a_minute() {
        let mut a = Attempts::default();
        assert_eq!(
            attempt(&mut a, Reached::Nothing, "no answer", 0),
            [status("starting"), report("no answer"), status("stopped")],
            "the first time in full"
        );
        let mut later = Vec::new();
        for n in 1..=60 {
            later.extend(attempt(
                &mut a,
                Reached::Nothing,
                "no answer",
                n * 2 * SECOND,
            ));
        }
        assert_eq!(
            later,
            [
                report("no answer (as before: 30 more attempts in 60 s)"),
                report("no answer (as before: 30 more attempts in 60 s)"),
            ],
            "sixty attempts in two minutes"
        );
    }

    #[test]
    fn a_server_that_comes_back_is_said_in_full_and_so_is_its_next_absence() {
        let mut a = Attempts::default();
        attempt(&mut a, Reached::Nothing, "no answer", 0);
        attempt(&mut a, Reached::Nothing, "no answer", 2 * SECOND);
        let mut out = Vec::new();
        out.extend(a.say(status("starting")));
        assert_eq!(out, [], "not before it is known how it goes");
        out.extend(a.reached(Reached::Server));
        out.extend(a.say(status("session")));
        out.extend(a.reached(Reached::Device));
        out.extend(a.ended(9 * SECOND));
        assert_eq!(out, [status("starting"), status("session")]);
        assert_eq!(
            attempt(&mut a, Reached::Nothing, "no answer", 11 * SECOND).len(),
            3,
            "less than a minute after it was last said, but it played in between"
        );
    }

    #[test]
    fn another_failure_is_news_and_going_round_between_two_is_not() {
        let mut a = Attempts::default();
        assert_eq!(attempt(&mut a, Reached::Nothing, "refused", 0).len(), 3);
        assert_eq!(attempt(&mut a, Reached::Nothing, "timed out", 2).len(), 3);
        for n in 1..10 {
            assert_eq!(attempt(&mut a, Reached::Nothing, "refused", 4 * n), []);
            assert_eq!(attempt(&mut a, Reached::Nothing, "timed out", 5 * n), []);
        }
    }

    #[test]
    fn a_sound_card_that_stays_away_is_not_said_every_time_the_server_answers() {
        let mut a = Attempts::default();
        attempt(&mut a, Reached::Nothing, "no answer", 0);
        assert_eq!(
            attempt(&mut a, Reached::Server, "no such device", 2).len(),
            4,
            "the server is there now, and the card is not"
        );
        assert_eq!(attempt(&mut a, Reached::Server, "no such device", 4), []);
        assert_eq!(
            attempt(&mut a, Reached::Nothing, "no answer", 6).len(),
            3,
            "the server is gone again"
        );
    }

    #[test]
    fn the_last_attempt_of_a_run_keeps_nothing_back() {
        let mut a = Attempts::default();
        attempt(&mut a, Reached::Nothing, "no answer", 0);
        assert_eq!(a.say(report("no answer")), None);
        assert_eq!(a.let_out(), [report("no answer")]);
        assert_eq!(a.say(status("stopped")), Some(status("stopped")));
    }
}
