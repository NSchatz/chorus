//! New speakers: how many this server takes, how fast, and what one it does
//! not take is told.
//!
//! A speaker is adopted on its first handshake without anybody doing
//! anything (K92), so how many arrive is not the owner's choice. Three rules
//! keep that bounded (docs/decisions/0337-adoption-bound.md):
//!
//! - the list holds [`MAX_ADOPTED`] speakers, as many as the app lists;
//! - a whole house may arrive at once ([`AT_ONCE`]), and after that one new
//!   speaker is taken a minute ([`ONE_PER`]);
//! - one that is not taken is told why in the refusal itself ([`NotTaken`]),
//!   the log says it once a burst and not once an attempt ([`SAY_EVERY`]), and
//!   `GET /metrics` counts every one.
//!
//! None of this concerns a speaker the list already holds: that one is
//! answered from memory ([`crate::session::Adoptions::check`]). Nothing here
//! reads a clock; every instant is the caller's.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use chorus_control::speakers::MAX_SPEAKERS;
use chorus_protocol::v2::adoption::Verdict;
use chorus_protocol::v2::RefusalReason;

/// The most speakers a server adopts: as many as it lists, so that every one
/// it adopted can be seen, and forgotten, in the app.
pub const MAX_ADOPTED: usize = MAX_SPEAKERS;

/// How many new speakers are taken at once. ASSUMED: as many as the list
/// holds, so a house plugged in all at once never waits.
pub const AT_ONCE: u32 = MAX_ADOPTED as u32;

/// After [`AT_ONCE`], one new speaker is taken each time this has passed.
/// ASSUMED. It is also how long after its handshake a speaker is not dropped
/// to make room for another: its session may still be starting.
pub const ONE_PER: Duration = Duration::from_secs(60);

/// How often, at most, the log says for one reason that new speakers are not
/// taken. ASSUMED.
pub const SAY_EVERY: Duration = Duration::from_secs(600);

/// Why a new speaker was not taken. Nothing was pinned, and it is taken when
/// it asks again once the reason has passed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotTaken {
    /// The list holds [`MAX_ADOPTED`] speakers, and none could be dropped.
    ListFull,
    /// [`AT_ONCE`] new ones were taken, and the next one's time has not come.
    TooMany,
    /// The list could not be written, for this reason.
    NotSaved(String),
}

/// The name of each reason, in the order they are counted in.
const NAMES: [&str; 3] = [
    "speaker-list-full",
    "too-many-new-speakers",
    "adoption-not-persisted",
];

impl NotTaken {
    fn at(&self) -> usize {
        match self {
            NotTaken::ListFull => 0,
            NotTaken::TooMany => 1,
            NotTaken::NotSaved(_) => 2,
        }
    }

    /// The reason's name, in the log and in the metrics.
    pub fn name(&self) -> &'static str {
        NAMES[self.at()]
    }

    /// What the speaker is told: the reason the wire has for it, and a
    /// sentence for whoever reads the speaker's own log.
    pub fn verdict(&self) -> Verdict {
        let (reason, why) = match self {
            NotTaken::ListFull => (
                RefusalReason::ServerFull,
                format!(
                    "this server's list of speakers is full (it holds {}); forget one that is \
                     gone (in the app: Speakers, Forget) and this one is taken when it asks again",
                    MAX_ADOPTED
                ),
            ),
            NotTaken::TooMany => (
                RefusalReason::ServerFull,
                format!(
                    "this server has just taken many new speakers and now takes one every {} s; \
                     this one is taken when it asks again",
                    ONE_PER.as_secs()
                ),
            ),
            NotTaken::NotSaved(_) => (
                RefusalReason::HandshakeFailed,
                "this server could not save its list of speakers, so it did not take this new \
                 one; the server's log says why"
                    .to_string(),
            ),
        };
        Verdict::NotTaken { reason, why }
    }

    /// What the server's log says of it, for the person who runs the server.
    fn detail(&self) -> String {
        match self {
            NotTaken::ListFull => format!(
                "the list of speakers is full (it holds {}); forget one that is gone, in the app \
                 (Speakers, Forget) or with chorusctl endpoints forget",
                MAX_ADOPTED
            ),
            NotTaken::TooMany => format!(
                "{} new speakers came in a short time; one more is taken every {} s, and the \
                 speakers this server knows are not held up",
                AT_ONCE,
                ONE_PER.as_secs()
            ),
            NotTaken::NotSaved(why) => format!(
                "{}; the speakers this server knows still get in, and a new one is taken once \
                 this can be written",
                why
            ),
        }
    }
}

/// How fast new speakers are taken: [`AT_ONCE`] together, then one for every
/// [`ONE_PER`] that passes.
#[derive(Debug, Default)]
pub(crate) struct Pace {
    /// How many were taken that the time since has not made up for.
    ahead: u32,
    /// What that time is counted from, while there is any to make up.
    since: Option<Instant>,
}

impl Pace {
    /// Whether one more may be taken at `now`.
    pub(crate) fn allows(&mut self, now: Instant) -> bool {
        if let Some(since) = self.since {
            let passed = now.saturating_duration_since(since).as_secs() / ONE_PER.as_secs();
            let passed = u32::try_from(passed).unwrap_or(u32::MAX);
            self.ahead = self.ahead.saturating_sub(passed);
            self.since = (self.ahead > 0).then(|| since + ONE_PER * passed);
        }
        self.ahead < AT_ONCE
    }

    /// One was taken at `now`.
    pub(crate) fn took(&mut self, now: Instant) {
        self.ahead += 1;
        self.since.get_or_insert(now);
    }
}

/// The new speakers that were not taken, counted by reason.
#[derive(Debug, Default)]
pub(crate) struct Refusals([Refused; 3]);

#[derive(Debug, Default, Clone, Copy)]
struct Refused {
    total: u64,
    /// How many since the log last said so.
    unsaid: u64,
    said: Option<Instant>,
}

impl Refusals {
    /// Count one. The line to log, or `None` when the log said the same less
    /// than [`SAY_EVERY`] ago: the next line says how many there were since.
    pub(crate) fn count(
        &mut self,
        why: &NotTaken,
        peer: SocketAddr,
        id: &str,
        now: Instant,
    ) -> Option<String> {
        let refused = &mut self.0[why.at()];
        refused.total += 1;
        if refused
            .said
            .is_some_and(|said| now.saturating_duration_since(said) < SAY_EVERY)
        {
            refused.unsaid += 1;
            return None;
        }
        refused.said = Some(now);
        let since = match std::mem::take(&mut refused.unsaid) {
            0 => String::new(),
            n => format!("; {} more were refused since this was last said", n),
        };
        Some(format!(
            "client refused peer={} id={} reason={} detail=\"{}{}\"",
            peer,
            id,
            why.name(),
            why.detail(),
            since
        ))
    }

    /// The Prometheus text of the counts (`GET /metrics`,
    /// `docs/telemetry.md`). Every reason is there from the start, at 0, so
    /// that the first refusal is a rise and not a new series.
    pub(crate) fn metrics(&self) -> String {
        const NAME: &str = "chorus_adoptions_refused_total";
        let mut out = format!(
            "# HELP {} New speakers this server did not take, by reason, since it started.\n\
             # TYPE {} counter\n",
            NAME, NAME
        );
        for (reason, refused) in NAMES.iter().zip(&self.0) {
            out.push_str(&format!(
                "{}{{reason=\"{}\"}} {}\n",
                NAME, reason, refused.total
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_house_arrives_at_once_and_then_one_speaker_a_minute() {
        let mut pace = Pace::default();
        let mut take = |at: Instant| {
            let taken = pace.allows(at);
            if taken {
                pace.took(at);
            }
            taken
        };
        let start = Instant::now();
        for _ in 0..AT_ONCE {
            assert!(take(start));
        }
        assert!(!take(start));
        assert!(!take(start + ONE_PER - Duration::from_millis(1)));
        for minute in 1..=3 {
            assert!(take(start + ONE_PER * minute), "one for minute {minute}");
            assert!(!take(start + ONE_PER * minute), "and no more");
        }
        // Left alone for long, a whole house again, and no more than that
        // however long it was.
        let later = start + ONE_PER * 100_000;
        for _ in 0..AT_ONCE {
            assert!(take(later));
        }
        assert!(!take(later));
    }

    #[test]
    fn a_burst_of_refusals_is_one_line_for_each_reason_and_every_one_is_counted() {
        let mut refusals = Refusals::default();
        let peer: SocketAddr = "192.0.2.7:50000".parse().unwrap();
        let start = Instant::now();
        let first = refusals
            .count(&NotTaken::ListFull, peer, "den", start)
            .expect("the first is said");
        assert!(
            first.starts_with(
                "client refused peer=192.0.2.7:50000 id=den reason=speaker-list-full detail=\""
            ),
            "{first}"
        );
        assert!(
            first.contains("it holds 64") && first.contains("Forget"),
            "{first}"
        );
        assert!(!first.contains("more were refused"), "{first}");
        let soon = start + SAY_EVERY - Duration::from_millis(1);
        for _ in 0..5_000 {
            assert_eq!(refusals.count(&NotTaken::ListFull, peer, "x", soon), None);
        }
        // Another reason has its own line.
        let other = NotTaken::NotSaved("the disk is full".to_string());
        let line = refusals.count(&other, peer, "x", soon).unwrap();
        assert!(line.contains("reason=adoption-not-persisted"), "{line}");
        assert!(line.contains("the disk is full"), "{line}");
        let next = refusals
            .count(&NotTaken::ListFull, peer, "x", start + SAY_EVERY)
            .expect("a burst that goes on is said again");
        assert!(next.contains("; 5000 more were refused"), "{next}");
        assert_eq!(
            refusals.metrics(),
            "# HELP chorus_adoptions_refused_total New speakers this server did not take, by \
             reason, since it started.\n\
             # TYPE chorus_adoptions_refused_total counter\n\
             chorus_adoptions_refused_total{reason=\"speaker-list-full\"} 5002\n\
             chorus_adoptions_refused_total{reason=\"too-many-new-speakers\"} 0\n\
             chorus_adoptions_refused_total{reason=\"adoption-not-persisted\"} 1\n"
        );
    }

    /// What the speaker is told goes in one `session_refused` and says what
    /// to do; the server's paths stay in the server's log.
    #[test]
    fn a_refused_speaker_is_told_why_in_words_the_wire_carries() {
        let not_saved = NotTaken::NotSaved("/var/lib/chorus: full".to_string());
        for (why, wanted, says) in [
            (NotTaken::ListFull, RefusalReason::ServerFull, "forget one"),
            (NotTaken::TooMany, RefusalReason::ServerFull, "asks again"),
            (not_saved, RefusalReason::HandshakeFailed, "server's log"),
        ] {
            let Verdict::NotTaken { reason, why } = why.verdict() else {
                panic!("not a refusal");
            };
            assert_eq!(reason, wanted);
            assert!(why.contains(says), "{why}");
            assert!(why.is_ascii() && why.len() < 256, "{why}");
            assert!(!why.contains("/var/lib"), "{why}");
        }
    }
}
