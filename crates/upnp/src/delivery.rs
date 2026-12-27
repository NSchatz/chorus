//! Which event message is sent to whom next (UDA11 section 4.3).
//!
//! The server sends events from two threads, and this table says which of
//! them serves an address. Nearly every subscriber answers at once: the first
//! thread sends its messages in order and spends little time on each. A phone
//! that dozes, has left the network or whose app was closed does not answer,
//! and waiting for it would hold up everybody else's events. So from the
//! first message that did not get through in that time its address is
//! **late**: the second thread's alone, until it answers in time again.
//!
//! A late subscriber misses nothing that still holds. When a message cannot
//! be delivered, "the publisher SHOULD abandon sending this message to the
//! subscriber but MUST keep the subscription active and send future event
//! messages to the subscriber until the subscription expires or is cancelled"
//! (UDA11 section 4.3.2). The message that failed is abandoned, and the
//! subscriber is owed [`Message::State`] instead: every evented variable as it
//! is when there is a connection to write it on. That is tried at once, then
//! less and less often, for as long as the subscription lasts.
//!
//! Nothing here opens a socket or reads a clock: addresses, times and what
//! came of a message are arguments.

use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::sync::Arc;

use crate::gena::CallbackUrl;
use crate::Service;

/// How long a late address is left alone after a message to it failed, by how
/// often that happened in a row (the last value from then on), ms. ASSUMED:
/// a phone that is back hears the state within seconds, and one that is gone
/// costs a connection attempt every 5 s until its subscriptions run out.
const RETRY_MS: [u64; 3] = [1_000, 2_000, 5_000];

/// Messages that wait for one address at most. Past it they are replaced by
/// the state, which says what they said.
const WAITING_MAX: usize = 64;

/// How long an address that has nothing waiting is remembered as late, ms:
/// its subscriptions may have ended.
const LATE_FOR_MS: u64 = 60_000;

/// What a message says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// What changed, with the key it was given when it was made.
    Change {
        /// The event key.
        seq: u32,
        /// The `propertyset`.
        body: Arc<String>,
    },
    /// Every evented variable, read when the message is written, with the key
    /// that is next then ([`crate::gena::Subscriptions::next`]): the first
    /// message of a subscription, and what follows one that was lost.
    State,
}

/// One message to one subscriber.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    /// The device, by the name the server keeps it under.
    pub device: String,
    /// The service subscribed to.
    pub service: Service,
    /// The subscription.
    pub sid: String,
    /// The address it is kept under: that of the subscription's first
    /// delivery URL.
    pub address: SocketAddr,
    /// The delivery URLs, in the order they are tried.
    pub callbacks: Vec<CallbackUrl>,
    /// What it says.
    pub message: Message,
}

/// An address that did not answer in time.
#[derive(Debug, Default)]
struct Late {
    /// How many messages in a row failed; 0 for one that answers, but slowly.
    failures: usize,
    /// Not tried before this.
    due_ms: u64,
    /// A message is on its way. The next waits for its answer, so that a
    /// subscriber has its messages in the order of their keys.
    busy: bool,
    /// When a message to it last ended, either way.
    seen_ms: u64,
}

#[derive(Debug, Default)]
struct Peer {
    /// Each with its place in the order all messages were made.
    waiting: VecDeque<(u64, Delivery)>,
    late: Option<Late>,
}

impl Peer {
    /// Replace what waits by the state, once for each subscription.
    fn owe_the_state(&mut self) {
        let mut owed: VecDeque<(u64, Delivery)> = VecDeque::new();
        for (at, mut delivery) in self.waiting.drain(..) {
            if !owed.iter().any(|(_, d)| d.sid == delivery.sid) {
                delivery.message = Message::State;
                owed.push_back((at, delivery));
            }
        }
        self.waiting = owed;
    }
}

/// The messages that wait, and the addresses that are late.
#[derive(Debug, Default)]
pub struct Deliveries {
    peers: BTreeMap<SocketAddr, Peer>,
    made: u64,
}

impl Deliveries {
    /// Queues a message. Returns whether its address is late, so that the
    /// second thread is the one to wake.
    pub fn push(&mut self, mut delivery: Delivery) -> bool {
        self.made += 1;
        let peer = self.peers.entry(delivery.address).or_default();
        if let Some(late) = &mut peer.late {
            if delivery.message == Message::State {
                // A new subscription: whoever just asked for it is there.
                late.due_ms = 0;
            } else if late.failures > 0 {
                delivery.message = Message::State;
            }
        }
        // A state that still waits is read when it is written, so it will say
        // this too; a later key after it would be out of order.
        let covered = peer
            .waiting
            .iter()
            .any(|(_, d)| d.sid == delivery.sid && d.message == Message::State);
        if !covered {
            peer.waiting.push_back((self.made, delivery));
            if peer.waiting.len() > WAITING_MAX {
                peer.owe_the_state();
            }
        }
        peer.late.is_some()
    }

    /// The first thread's next message: the oldest to an address that is not
    /// late.
    pub fn next_prompt(&mut self) -> Option<Delivery> {
        let (_, address) = self
            .peers
            .iter()
            .filter(|(_, p)| p.late.is_none())
            .filter_map(|(address, p)| Some((p.waiting.front()?.0, *address)))
            .min()?;
        let (_, delivery) = self.peers.get_mut(&address)?.waiting.pop_front()?;
        Some(delivery)
    }

    /// The second thread's next message, to a late address that may be tried
    /// again: one that failed least often first, so that an address that
    /// answers is not kept waiting by those that do not. The caller says what
    /// came of it with [`Deliveries::answered`], [`Deliveries::failed`] or
    /// [`Deliveries::skip`]; until then the address is given nothing more.
    pub fn next_late(&mut self, now_ms: u64) -> Option<Delivery> {
        self.peers.retain(|_, p| {
            !p.waiting.is_empty()
                || p.late
                    .as_ref()
                    .is_some_and(|l| l.busy || now_ms < l.seen_ms + LATE_FOR_MS)
        });
        let (_, _, address) = self
            .peers
            .iter()
            .filter_map(|(address, p)| {
                let late = p.late.as_ref()?;
                let (at, _) = p.waiting.front()?;
                (!late.busy && late.due_ms <= now_ms).then_some((late.failures, *at, *address))
            })
            .min()?;
        let peer = self.peers.get_mut(&address)?;
        peer.late.as_mut()?.busy = true;
        let (_, delivery) = peer.waiting.pop_front()?;
        Some(delivery)
    }

    /// The first thread could not connect in the time it has. The message is
    /// abandoned, and the second thread, which has more, tries at once.
    pub fn missed(&mut self, delivery: Delivery, now_ms: u64) {
        self.lost(
            delivery,
            Late {
                due_ms: now_ms,
                seen_ms: now_ms,
                ..Late::default()
            },
        );
    }

    /// The first thread wrote the message and has no answer in the time it
    /// has: the second waits for it, and the address is given nothing more
    /// until that has ended.
    pub fn unanswered(&mut self, delivery: &Delivery, now_ms: u64) {
        self.peers.entry(delivery.address).or_default().late = Some(Late {
            busy: true,
            seen_ms: now_ms,
            ..Late::default()
        });
    }

    /// The message was not taken: it is abandoned, and the address is left
    /// alone for a while. Returns whether it was the first in a row.
    pub fn failed(&mut self, mut delivery: Delivery, now_ms: u64) -> bool {
        let before = self
            .peers
            .get(&delivery.address)
            .and_then(|p| p.late.as_ref())
            .map_or(0, |l| l.failures);
        // "Tried in order until one succeeds" (UDA11 section 4.1.2).
        if delivery.callbacks.len() > 1 {
            delivery.callbacks.rotate_left(1);
        }
        self.lost(
            delivery,
            Late {
                failures: before + 1,
                due_ms: now_ms + RETRY_MS[before.min(RETRY_MS.len() - 1)],
                busy: false,
                seen_ms: now_ms,
            },
        );
        before == 0
    }

    fn lost(&mut self, delivery: Delivery, late: Late) {
        let peer = self.peers.entry(delivery.address).or_default();
        peer.waiting.push_front((0, delivery));
        peer.owe_the_state();
        peer.late = Some(late);
    }

    /// The message was answered; `soon` when that took no longer than the
    /// first thread waits. An address that answers soon and has nothing left
    /// waiting is the first thread's again. Returns whether messages to it
    /// had been failing.
    pub fn answered(&mut self, delivery: &Delivery, soon: bool, now_ms: u64) -> bool {
        let Some(peer) = self.peers.get_mut(&delivery.address) else {
            return false;
        };
        let Some(late) = &mut peer.late else {
            return false;
        };
        let failing = late.failures > 0;
        *late = Late {
            seen_ms: now_ms,
            ..Late::default()
        };
        if soon && peer.waiting.is_empty() {
            peer.late = None;
        }
        failing
    }

    /// The message was not sent after all: its subscription has ended.
    pub fn skip(&mut self, delivery: &Delivery) {
        if let Some(late) = self
            .peers
            .get_mut(&delivery.address)
            .and_then(|p| p.late.as_mut())
        {
            late.busy = false;
        }
    }

    /// Nothing that waits for the subscription is sent: it has ended, or its
    /// state has just been read and says it all.
    pub fn forget(&mut self, sid: &str) {
        for peer in self.peers.values_mut() {
            peer.waiting.retain(|(_, d)| d.sid != sid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: &str = "192.0.2.7:49152";
    const TABLET: &str = "192.0.2.8:49152";

    fn state(address: &str, sid: &str) -> Delivery {
        let address: SocketAddr = address.parse().unwrap();
        Delivery {
            device: "kitchen".into(),
            service: Service::AvTransport,
            sid: sid.into(),
            address,
            callbacks: vec![CallbackUrl {
                addr: address.ip(),
                port: address.port(),
                path: "/a".into(),
            }],
            message: Message::State,
        }
    }

    fn change(address: &str, sid: &str, seq: u32) -> Delivery {
        Delivery {
            message: Message::Change {
                seq,
                body: Arc::new(format!("{sid} {seq}")),
            },
            ..state(address, sid)
        }
    }

    /// What the first thread is given until nothing is left.
    fn drain(table: &mut Deliveries) -> Vec<Delivery> {
        std::iter::from_fn(|| table.next_prompt()).collect()
    }

    #[test]
    fn messages_go_out_in_the_order_they_were_made() {
        let mut table = Deliveries::default();
        let made = [
            state(TABLET, "t"),
            state(PHONE, "p"),
            change(TABLET, "t2", 1),
            change(PHONE, "p2", 1),
            change(TABLET, "t2", 2),
        ];
        for delivery in &made {
            assert!(!table.push(delivery.clone()));
        }
        assert_eq!(table.next_late(0), None, "nobody is late");
        assert_eq!(drain(&mut table), made);
    }

    #[test]
    fn an_address_that_failed_once_never_takes_the_first_threads_time_again() {
        let mut table = Deliveries::default();
        table.push(change(PHONE, "p", 1));
        let lost = table.next_prompt().unwrap();
        table.missed(lost, 0);
        let mut now = 0;
        for seq in 2..=200 {
            assert!(table.push(change(PHONE, "p", seq)));
            assert!(table.push(change(PHONE, "another service", seq)));
            assert!(!table.push(change(TABLET, "t", seq)));
            assert_eq!(drain(&mut table), [change(TABLET, "t", seq)]);
            // The second thread tries, and the phone is still not there.
            if let Some(delivery) = table.next_late(now) {
                table.failed(delivery, now);
            }
            now += 100;
        }
    }

    #[test]
    fn what_was_missed_is_said_once_the_address_is_back_with_nothing_else_changing() {
        let mut table = Deliveries::default();
        table.push(change(PHONE, "p", 7));
        table.push(change(PHONE, "volume", 3));
        let lost = table.next_prompt().unwrap();
        table.missed(lost, 1_000);
        // At once, with more time to connect; then after 1, 2, 5 and 5 s.
        for (tried, next) in [
            (1_000, 2_000),
            (2_000, 4_000),
            (4_000, 9_000),
            (9_000, 14_000),
        ] {
            let delivery = table.next_late(tried).unwrap();
            assert_eq!(delivery.message, Message::State);
            assert_eq!(
                table.next_late(tried),
                None,
                "one message at a time to one address"
            );
            assert_eq!(table.failed(delivery, tried), tried == 1_000);
            assert_eq!(table.next_late(next - 1), None);
        }
        // It is back: the state of each of its subscriptions, once.
        let first = table.next_late(14_000).unwrap();
        assert!(table.answered(&first, true, 14_010), "it had been failing");
        let second = table.next_late(14_010).unwrap();
        assert!(!table.answered(&second, true, 14_020));
        let mut said = [first, second];
        said.sort_by(|a, b| a.sid.cmp(&b.sid));
        assert_eq!(said, [state(PHONE, "p"), state(PHONE, "volume")]);
        assert_eq!(table.next_late(60_000), None);
        // And it is served like any other again.
        assert!(!table.push(change(PHONE, "p", 9)));
        assert_eq!(drain(&mut table), [change(PHONE, "p", 9)]);
    }

    #[test]
    fn a_slow_answer_is_waited_for_and_nothing_is_said_twice() {
        let mut table = Deliveries::default();
        table.push(change(PHONE, "p", 1));
        let slow = table.next_prompt().unwrap();
        table.unanswered(&slow, 0);
        assert!(table.push(change(PHONE, "p", 2)));
        assert!(table.push(change(PHONE, "p", 3)));
        assert_eq!(table.next_prompt(), None);
        assert_eq!(table.next_late(20_000), None, "its answer is still awaited");
        assert!(!table.answered(&slow, false, 20_000));
        // The changes themselves, in order: none was lost.
        for seq in [2, 3] {
            let delivery = table.next_late(20_000).unwrap();
            assert_eq!(delivery, change(PHONE, "p", seq));
            table.answered(&delivery, false, 20_000);
        }
        // An address that answers, but slowly, stays the second thread's.
        assert!(table.push(change(PHONE, "p", 4)));
        let delivery = table.next_late(20_000).unwrap();
        table.answered(&delivery, true, 20_000);
        assert!(!table.push(change(PHONE, "p", 5)));
        assert_eq!(drain(&mut table), [change(PHONE, "p", 5)]);
    }

    #[test]
    fn an_address_that_answers_goes_before_those_that_do_not() {
        let mut table = Deliveries::default();
        for port in 1..=5 {
            let gone = format!("198.51.100.1:{port}");
            table.push(change(&gone, &gone, 1));
            let lost = table.next_prompt().unwrap();
            table.failed(lost, 0);
        }
        table.push(change(PHONE, "p", 1));
        let slow = table.next_prompt().unwrap();
        table.unanswered(&slow, 0);
        table.answered(&slow, false, 0);
        table.push(change(PHONE, "p", 2));
        assert_eq!(table.next_late(9_000), Some(change(PHONE, "p", 2)));
    }

    #[test]
    fn a_new_subscription_from_a_late_address_is_answered_at_once() {
        let mut table = Deliveries::default();
        table.push(change(PHONE, "old", 1));
        let lost = table.next_prompt().unwrap();
        table.failed(lost, 0);
        assert_eq!(table.next_late(10), None);
        assert!(table.push(state(PHONE, "new")));
        assert!(table.next_late(10).is_some());
    }

    #[test]
    fn changes_past_the_bound_become_the_state() {
        let mut table = Deliveries::default();
        table.push(change(PHONE, "p", 1));
        let slow = table.next_prompt().unwrap();
        table.unanswered(&slow, 0);
        for seq in 2..2 + 3 * WAITING_MAX as u32 {
            table.push(change(PHONE, "p", seq));
        }
        table.answered(&slow, false, 0);
        let said: Vec<Delivery> = std::iter::from_fn(|| {
            let delivery = table.next_late(0)?;
            table.answered(&delivery, false, 0);
            Some(delivery)
        })
        .collect();
        assert_eq!(said, [state(PHONE, "p")]);
    }

    #[test]
    fn a_subscription_that_ended_is_sent_nothing_and_its_address_is_forgotten() {
        let mut table = Deliveries::default();
        table.push(change(PHONE, "p", 1));
        table.push(change(PHONE, "q", 1));
        table.forget("p");
        assert_eq!(drain(&mut table), [change(PHONE, "q", 1)]);
        table.failed(change(PHONE, "q", 1), 0);
        let owed = table.next_late(1_000).unwrap();
        table.skip(&owed);
        assert_eq!(table.next_late(LATE_FOR_MS - 1), None);
        assert_eq!(table.peers.len(), 1);
        assert_eq!(table.next_late(LATE_FOR_MS), None);
        assert!(table.peers.is_empty());
    }

    #[test]
    fn the_next_try_begins_at_the_next_delivery_url() {
        let mut table = Deliveries::default();
        let mut two = state(PHONE, "p");
        let mut second = two.callbacks[0].clone();
        second.path = "/b".into();
        two.callbacks.push(second);
        table.push(two);
        let delivery = table.next_prompt().unwrap();
        table.failed(delivery, 0);
        let again = table.next_late(1_000).unwrap();
        assert_eq!(again.callbacks[0].path, "/b");
        assert_eq!(again.address, PHONE.parse().unwrap());
    }
}
