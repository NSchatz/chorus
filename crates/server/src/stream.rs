//! One stream, one timeline, more than one client.
//!
//! # What "one grouped stream" means here, and what it does not
//!
//! It means exactly this: one PCM source, one chunker, one monotonic timeline,
//! and every connected client handed the same chunks with the same presentation
//! timestamps. Nothing about zones, groups, naming, volume or discovery lives
//! here; that is a later phase's subject. What this is for is the property two
//! endpoints have to share before they can be measured against each other -
//! that the same audio content is due at the same instant at both of them.
//!
//! Serving each client its own [`chorus_audio::Chunker`] on its own timeline,
//! which is what the server did before, gives two clients two different
//! streams that happen to sound alike. They cannot be inaudibly apart, because
//! there is nothing they are both aligned TO.
//!
//! # No back pressure, but a ceiling
//!
//! One endpoint that stops reading must not stop the stream the others are
//! aligned to, so nothing here blocks the chunk emitter on a slow client. That
//! decoupling needs its other half or it is just an unbounded allocation:
//! every subscriber's queue is bounded at [`SUBSCRIBER_QUEUE_LIMIT`], and
//! items dropped for a subscriber at its ceiling are counted in
//! [`Fanout::dropped`] and reported at the end of the stream.
//!
//! # The connection carries both directions
//!
//! A client's time-sync request arrives on the same connection its audio
//! leaves by, and the reply goes back down it, interleaved with the chunks.
//! The framing is self-delimiting, so a mix of types on one connection is what
//! `docs/protocol.md` already provides for.
//!
//! Two stamps make that reply worth having, and both are taken as late as they
//! can be:
//!
//! - `t1` is taken by [`read_requests`] the moment the request is decoded off
//!   the socket, before it is queued for anything.
//! - `t2` is taken by [`write_outbound`] at the moment the reply is encoded,
//!   after it has come off the queue.
//!
//! Stamping both at the same time, or stamping `t2` when the request arrived,
//! would fold the server's own queueing into the network time the client
//! measures, and the client would then correct for a delay that is not there.
//! `t3` is not the server's to fill in: it is the client's receive stamp, on
//! the client's clock, and it stays zero on the wire.
//!
//! Every stamp here is nanoseconds from [`MonotonicTimeline`], which is
//! `Instant` and its own epoch. There is no wall clock anywhere on this path.
//!
//! # Who runs these two functions
//!
//! [`crate::clients`]: a fixed pool of threads created before the socket is
//! bound, not a thread per connection. Both functions therefore have to be able
//! to finish with a client and hand their thread back, which is what
//! `keep_going` is for in each of them.

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chorus_audio::MonotonicTimeline;
use chorus_protocol::{decode_frame, encode, FrameOutcome, Message, MessageType, TimeSync};

/// How far behind one client may fall before the group plays on without it,
/// counted in outbound items.
///
/// A group has no back pressure on purpose: one endpoint that stops reading
/// must not stop the stream the others are aligned to. But a queue with no
/// ceiling is not decoupling, it is an unbounded allocation with a stalled
/// socket on the end of it. At the default stream shape (48 kHz stereo
/// `pcm_s16le` in 20 ms chunks) a subscriber that has stopped draining accrues
/// about 192 kB of audio every second it stays stalled, for as long as the
/// process runs, on a host this server has already asked for 64 MB of locked
/// memory.
///
/// 128 items is 2.56 s of audio at that shape and roughly 500 kB per stalled
/// subscriber. A client that is 2.5 s behind is not going to catch up: the
/// client plays to a fixed playout latency of 180 ms and treats anything past
/// its ceiling as an overflow, so those chunks are already due to be dropped at
/// the far end. What matters is that the drop is BOUNDED and COUNTED here
/// rather than deferred into an allocation, which is what
/// [`Fanout::dropped`] reports.
pub const SUBSCRIBER_QUEUE_LIMIT: usize = 128;

/// Something to put on one client's connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outbound {
    /// An already-encoded frame, broadcast to every subscriber.
    Frame(Arc<Vec<u8>>),
    /// A request that has been received and not yet answered.
    ///
    /// The reply is built at SEND time so that `t2` is a transmit stamp and
    /// not a stamp of when the request reached the queue.
    Answer {
        /// The client's transmit stamp, echoed back untouched.
        t0_ns: u64,
        /// The server's receive stamp, taken when the request was decoded.
        t1_ns: u64,
    },
}

/// One client's queue, and whether it has been handed any audio.
#[derive(Debug)]
struct Subscriber {
    id: u64,
    out: SyncSender<Outbound>,
    /// Set under the fanout's lock with the first chunk queued for it, and
    /// never cleared: this client has had a stream.
    heard: bool,
}

/// Every client currently attached to the stream.
///
/// Each subscriber is held under an id, so that a session can be moved from
/// one stream to another (`crate::router`, stream slots: goal 11) by
/// detaching it here and attaching the same queue to another fanout, between
/// two chunks. The queue is the session's own and outlives the move.
#[derive(Debug, Default)]
pub struct Fanout {
    subscribers: Mutex<Vec<Subscriber>>,
    dropped: AtomicU64,
    /// Ids handed out by [`Fanout::subscribe`], counted down from the top so
    /// they never meet the router's, which count up from zero.
    anonymous: AtomicU64,
}

impl Fanout {
    /// A fanout with nobody attached.
    pub fn new() -> Fanout {
        Fanout::default()
    }

    /// Attach, and receive everything broadcast from now on.
    ///
    /// A client that attaches mid-stream gets the chunks from where it
    /// attached. Its sequence numbers are a contiguous run from its own first
    /// chunk; they do not start at zero, because the stream did not.
    ///
    /// The queue is bounded at [`SUBSCRIBER_QUEUE_LIMIT`]; see there for why a
    /// group needs a ceiling even though it must not have back pressure.
    pub fn subscribe(&self) -> (SyncSender<Outbound>, Receiver<Outbound>) {
        let (tx, rx) = mpsc::sync_channel(SUBSCRIBER_QUEUE_LIMIT);
        let id = u64::MAX - self.anonymous.fetch_add(1, Ordering::Relaxed);
        self.attach(id, tx.clone());
        (tx, rx)
    }

    /// Attach an existing queue under `id`, which receives everything
    /// broadcast from now on. The caller owns the queue (it was made bounded
    /// at [`SUBSCRIBER_QUEUE_LIMIT`] by whoever made it), and the id names it
    /// for [`Fanout::detach`].
    pub fn attach(&self, id: u64, out: SyncSender<Outbound>) {
        self.lock().push(Subscriber {
            id,
            out,
            heard: false,
        });
    }

    /// Stop broadcasting to the queue attached under `id`. Returns whether it
    /// was attached. The queue itself is untouched: what was already handed
    /// to it is still delivered.
    pub fn detach(&self, id: u64) -> bool {
        let mut subscribers = self.lock();
        let before = subscribers.len();
        subscribers.retain(|s| s.id != id);
        subscribers.len() != before
    }

    /// How many clients are attached.
    pub fn subscribers(&self) -> usize {
        self.lock().len()
    }

    /// How many items have been dropped for subscribers that were at their
    /// ceiling, over the life of this fanout.
    ///
    /// This is the report half of the bound. A drop that is not counted is
    /// indistinguishable from a stream that was never sent, and an operator
    /// reading a run needs to be able to tell those apart.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Hand `item`, a chunk, to every attached client, dropping the ones that
    /// have gone and the items of the ones that are too far behind.
    ///
    /// A client that has disconnected is not an error and never stops the
    /// stream: the stream is the thing the others are aligned to, and taking
    /// it down because one endpoint was unplugged would take the group with
    /// it. A client that is still connected but has stopped draining is the
    /// same argument one step on: the group plays past it, this item is
    /// dropped for it alone and counted in [`Fanout::dropped`], and it stays
    /// attached so that it can catch up if it starts reading again.
    pub fn broadcast(&self, item: Outbound) -> usize {
        self.hand_out(item, false)
    }

    /// [`Fanout::broadcast`] for the frame that ends a stream, which goes to
    /// the clients that have been handed audio. One that attached after the
    /// last chunk is passed over, as if it had attached after the end: it
    /// heard nothing that could end, a client told of an end leaves, and it
    /// is still owed a stream ([`Fanout::owed_a_stream`]).
    pub fn broadcast_end(&self, item: Outbound) -> usize {
        self.hand_out(item, true)
    }

    /// Whether the client attached under `id` is still attached and has been
    /// handed no audio since it attached.
    pub fn owed_a_stream(&self, id: u64) -> bool {
        self.lock().iter().any(|s| s.id == id && !s.heard)
    }

    fn hand_out(&self, item: Outbound, ends: bool) -> usize {
        let mut subscribers = self.lock();
        let mut dropped = 0u64;
        subscribers.retain_mut(|s| {
            if ends && !s.heard {
                return true;
            }
            match s.out.try_send(item.clone()) {
                Ok(()) => {
                    s.heard = true;
                    true
                }
                Err(TrySendError::Full(_)) => {
                    dropped += 1;
                    true
                }
                Err(TrySendError::Disconnected(_)) => false,
            }
        });
        if dropped > 0 {
            self.dropped.fetch_add(dropped, Ordering::Relaxed);
        }
        subscribers.len()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Subscriber>> {
        match self.subscribers.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

/// Wait for a client to start the next stream for, in the one-stream shape:
/// the first arrival whose client is still attached to `fanout` and has been
/// handed no audio yet. `None` when nothing can send an arrival any more.
///
/// `arrivals` carries the id each session attached under, sent after it
/// attached. Every other arrival is spent and is passed over: its client had
/// its stream, whenever the arrival itself was sent, or it has left again and
/// a stream would play into an empty room. The question is asked of the
/// fanout as each arrival is taken and never answered by emptying the queue,
/// because a client that attached just before a stream ended, or just after,
/// is in that queue too, was sent nothing, and has no other way to be noticed.
///
/// An arrival is taken once and so starts one stream at most. That is what
/// stops a source with nothing in it from being opened for ever on behalf of
/// a client that is still owed a stream after it.
pub fn next_listener(arrivals: &Receiver<u64>, fanout: &Fanout) -> Option<u64> {
    arrivals.iter().find(|id| fanout.owed_a_stream(*id))
}

/// The fanout, wearing the [`Write`] the chunk emitter expects.
///
/// The emitter writes one whole encoded frame per call, so one call is one
/// message. The only thing read of it is its type byte: a `stream_end` goes
/// only to the clients that heard some of the stream
/// ([`Fanout::broadcast_end`]).
#[derive(Debug, Clone)]
pub struct FanoutSink(Arc<Fanout>);

impl FanoutSink {
    /// A sink that broadcasts to `fanout`.
    pub fn new(fanout: Arc<Fanout>) -> FanoutSink {
        FanoutSink(fanout)
    }
}

impl Write for FanoutSink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let ends =
            buf.first().copied().and_then(MessageType::from_wire) == Some(MessageType::StreamEnd);
        let frame = Outbound::Frame(Arc::new(buf.to_vec()));
        if ends {
            self.0.broadcast_end(frame);
        } else {
            self.0.broadcast(frame);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Why the request reader stopped.
#[derive(Debug)]
pub enum RequestStop {
    /// The client closed the connection, or the caller asked for a stop.
    Closed,
    /// The read failed.
    Failed(io::Error),
    /// The client sent bytes that are not a frame this server can locate the
    /// end of.
    Unframed {
        /// Bytes held with no complete frame in them.
        pending: usize,
    },
}

/// Largest run of bytes the reader will hold without a frame boundary in it.
const MAX_PENDING: usize = 3 + 65_535 + 65_536;

/// Read one client's requests until it goes away.
///
/// `t1` is taken here, the moment a request is decoded, which is the earliest
/// point the server can honestly say it received one.
pub fn read_requests<R: Read>(
    source: &mut R,
    timeline: MonotonicTimeline,
    out: &SyncSender<Outbound>,
    keep_going: &dyn Fn() -> bool,
) -> RequestStop {
    read_requests_and_upstream(source, timeline, out, keep_going, &mut |_| {})
}

/// [`read_requests`], handing every other frame the client sent (a line-in's
/// upstream `audio_chunk` and `stream_end`, ADR 0066) to `upstream`, in
/// order, on this thread.
pub fn read_requests_and_upstream<R: Read>(
    source: &mut R,
    timeline: MonotonicTimeline,
    out: &SyncSender<Outbound>,
    keep_going: &dyn Fn() -> bool,
    upstream: &mut dyn FnMut(&Message),
) -> RequestStop {
    let mut pending: Vec<u8> = Vec::new();
    let mut scratch = vec![0u8; 4_096];
    loop {
        if !keep_going() {
            return RequestStop::Closed;
        }
        let n = match source.read(&mut scratch) {
            Ok(0) => return RequestStop::Closed,
            Ok(n) => n,
            Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(ref e)
                if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::TimedOut =>
            {
                continue
            }
            Err(e) => return RequestStop::Failed(e),
        };
        pending.extend_from_slice(&scratch[..n]);
        let mut at = 0usize;
        loop {
            let result = decode_frame(&pending[at..]);
            if result.consumed == 0 {
                break;
            }
            at += result.consumed;
            if let FrameOutcome::Decoded(m @ (Message::AudioChunk(_) | Message::StreamEnd(_))) =
                &result.outcome
            {
                upstream(m);
                continue;
            }
            if let FrameOutcome::Decoded(Message::TimeSync(request)) = result.outcome {
                let answer = Outbound::Answer {
                    t0_ns: request.t0_ns,
                    t1_ns: timeline.now_ns(),
                };
                match out.try_send(answer) {
                    Ok(()) => {}
                    // The queue is bounded, so this client is already
                    // SUBSCRIBER_QUEUE_LIMIT items behind on its own socket.
                    // Blocking here would stall this reader on a client that
                    // is not reading; the exchange is simply not answered, and
                    // an unanswered exchange is one the client discards and
                    // asks again. What must not happen is an answer queued
                    // behind seconds of stale audio and stamped with a `t2`
                    // from before that wait.
                    Err(TrySendError::Full(_)) => {}
                    Err(TrySendError::Disconnected(_)) => return RequestStop::Closed,
                }
            }
        }
        pending.drain(..at);
        if pending.len() > MAX_PENDING {
            return RequestStop::Unframed {
                pending: pending.len(),
            };
        }
    }
}

/// How long the writer waits on an empty queue before it looks up to see
/// whether it is still wanted.
///
/// The same interval the request reader's socket timeout uses, and for the same
/// reason: a thread that is served by a fixed pool has to be able to finish
/// with a connection that has nothing more to say, or the slot it holds never
/// comes back. It costs one wakeup per idle client per interval.
const IDLE_WAKE: Duration = Duration::from_millis(200);

/// Write one client's connection until it goes away.
///
/// `t2` is taken here, at the moment the reply is built, which is the latest
/// point the server can honestly say it transmitted one.
///
/// `keep_going` is only consulted when the queue is empty, so everything
/// already queued for this client is written before the writer stops. That is
/// what makes a stream's final chunks and its end-of-stream signal reach a
/// client whose server is shutting down.
pub fn write_outbound<W: Write>(
    sink: &mut W,
    timeline: MonotonicTimeline,
    inbox: &Receiver<Outbound>,
    keep_going: &dyn Fn() -> bool,
) -> io::Result<u64> {
    let mut written = 0u64;
    loop {
        let item = match inbox.recv_timeout(IDLE_WAKE) {
            Ok(item) => item,
            Err(RecvTimeoutError::Timeout) => {
                if keep_going() {
                    continue;
                }
                return Ok(written);
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(written),
        };
        match item {
            Outbound::Frame(bytes) => {
                sink.write_all(&bytes)?;
                written += 1;
            }
            Outbound::Answer { t0_ns, t1_ns } => {
                let reply = TimeSync {
                    t0_ns,
                    t1_ns,
                    t2_ns: timeline.now_ns(),
                    // The client's receive stamp, on the client's clock. The
                    // server cannot know it and will not invent it.
                    t3_ns: 0,
                };
                let frame = encode(&Message::TimeSync(reply))
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
                sink.write_all(&frame)?;
                written += 1;
            }
        }
        sink.flush()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::serve::{serve_stream, ServeParams};
    use chorus_audio::StreamFormat;

    #[test]
    fn a_broadcast_reaches_every_attached_client_and_nobody_else() {
        let fanout = Fanout::new();
        let (_a_tx, a) = fanout.subscribe();
        let (_b_tx, b) = fanout.subscribe();
        assert_eq!(fanout.subscribers(), 2);
        let frame = Outbound::Frame(Arc::new(vec![1, 2, 3]));
        assert_eq!(fanout.broadcast(frame.clone()), 2);
        assert_eq!(a.recv().unwrap(), frame);
        assert_eq!(b.recv().unwrap(), frame);
    }

    /// A client of the one-stream shape, up to its arrival: attached first,
    /// as `crate::clients` does it. The receiver is its writer's end.
    fn attached(fanout: &Fanout, id: u64) -> Receiver<Outbound> {
        let (out, inbox) = mpsc::sync_channel(SUBSCRIBER_QUEUE_LIMIT);
        fanout.attach(id, out);
        inbox
    }

    fn chunk_frame() -> Vec<u8> {
        encode(&Message::AudioChunk(chorus_protocol::AudioChunk {
            timestamp_ns: 1,
            sequence: 0,
            sample_rate_hz: 48_000,
            channels: 2,
            sample_format: chorus_protocol::SampleFormat::PcmS16Le,
            reserved: [0; chorus_protocol::RESERVED_LEN],
            audio_data: vec![0; 4],
        }))
        .unwrap()
    }

    fn end_frame() -> Vec<u8> {
        encode(&Message::StreamEnd(chorus_protocol::StreamEnd {
            final_sequence: 0,
            end_timestamp_ns: 20_000_001,
        }))
        .unwrap()
    }

    // In the tests below every arrival is queued and the sender dropped
    // before the wait, so a wait that finds nobody returns `None` at once
    // instead of blocking.

    #[test]
    fn a_client_that_attaches_just_after_the_end_starts_the_next_stream() {
        let fanout = Arc::new(Fanout::new());
        let mut sink = FanoutSink::new(Arc::clone(&fanout));
        let (arrived, arrivals) = mpsc::channel();

        let _first = attached(&fanout, 1);
        arrived.send(1).unwrap();
        assert_eq!(next_listener(&arrivals, &fanout), Some(1));
        sink.write_all(&chunk_frame()).unwrap();
        let _during = attached(&fanout, 2);
        arrived.send(2).unwrap();
        let at_the_end = attached(&fanout, 3);
        sink.write_all(&chunk_frame()).unwrap();
        sink.write_all(&end_frame()).unwrap();

        // The supervisor has not looked at the queue yet, and a client's
        // session comes up. Its arrival is behind that of client 2.
        let late = attached(&fanout, 4);
        arrived.send(4).unwrap();
        // Client 3 heard the last chunk and says it is there only now.
        arrived.send(3).unwrap();
        drop(arrived);

        assert_eq!(at_the_end.try_iter().count(), 2, "a chunk and the end");
        assert!(late.try_recv().is_err(), "client 4 was sent nothing");
        assert_eq!(
            next_listener(&arrivals, &fanout),
            Some(4),
            "the late client is the one the next stream is for"
        );
        assert_eq!(
            next_listener(&arrivals, &fanout),
            None,
            "an arrival sent after the end is still spent if its client heard the stream"
        );
    }

    #[test]
    fn a_client_that_attaches_between_the_last_chunk_and_the_end_gets_the_next_stream() {
        let fanout = Arc::new(Fanout::new());
        let mut sink = FanoutSink::new(Arc::clone(&fanout));
        let (arrived, arrivals) = mpsc::channel();

        let first = attached(&fanout, 1);
        arrived.send(1).unwrap();
        assert_eq!(next_listener(&arrivals, &fanout), Some(1));
        sink.write_all(&chunk_frame()).unwrap();
        let between = attached(&fanout, 2);
        arrived.send(2).unwrap();
        sink.write_all(&end_frame()).unwrap();

        assert_eq!(first.try_iter().count(), 2, "a chunk and the end");
        assert!(
            between.try_recv().is_err(),
            "a client told of an end leaves, and this one has heard nothing"
        );
        assert_eq!(next_listener(&arrivals, &fanout), Some(2));

        sink.write_all(&chunk_frame()).unwrap();
        sink.write_all(&end_frame()).unwrap();
        drop(arrived);
        assert_eq!(between.try_iter().count(), 2, "a chunk and the end");
        assert_eq!(next_listener(&arrivals, &fanout), None);
    }

    #[test]
    fn a_late_client_that_has_left_again_starts_nothing() {
        let fanout = Fanout::new();
        let (arrived, arrivals) = mpsc::channel();
        fanout.broadcast_end(Outbound::Frame(Arc::new(end_frame())));
        let _gone = attached(&fanout, 1);
        arrived.send(1).unwrap();
        assert!(fanout.detach(1));
        drop(arrived);
        assert_eq!(
            next_listener(&arrivals, &fanout),
            None,
            "a stream is not played into an empty room"
        );
    }

    #[test]
    fn several_late_clients_share_one_stream() {
        let fanout = Fanout::new();
        let (arrived, arrivals) = mpsc::channel();
        let end = Outbound::Frame(Arc::new(end_frame()));
        fanout.broadcast_end(end.clone());
        let _inboxes: Vec<_> = (1..=3)
            .map(|id| {
                let inbox = attached(&fanout, id);
                arrived.send(id).unwrap();
                inbox
            })
            .collect();
        drop(arrived);
        fanout.detach(1);
        assert_eq!(
            next_listener(&arrivals, &fanout),
            Some(2),
            "one that left does not hide the ones that stayed"
        );
        fanout.broadcast(Outbound::Frame(Arc::new(chunk_frame())));
        fanout.broadcast_end(end);
        assert_eq!(
            next_listener(&arrivals, &fanout),
            None,
            "client 3 heard the stream client 2 started"
        );
    }

    #[test]
    fn a_source_with_no_whole_frame_is_opened_once_for_each_arrival_and_no_more() {
        let params = ServeParams {
            format: StreamFormat::new(48_000, 2, "pcm_s16le").unwrap(),
            chunk_us: 20_000,
            rate_skew_ppm: 0,
        };
        let fanout = Arc::new(Fanout::new());
        let mut sink = FanoutSink::new(Arc::clone(&fanout));
        let (arrived, arrivals) = mpsc::channel();
        let _inboxes: Vec<_> = (1..=2)
            .map(|id| {
                let inbox = attached(&fanout, id);
                arrived.send(id).unwrap();
                inbox
            })
            .collect();
        drop(arrived);

        // Both stay attached and unheard throughout, so only their spent
        // arrivals can end this.
        let mut started_for = Vec::new();
        while let Some(id) = next_listener(&arrivals, &fanout) {
            started_for.push(id);
            let mut nothing = |_: &mut [u8]| -> io::Result<usize> { Ok(0) };
            let timeline = MonotonicTimeline::new();
            let report = serve_stream(params, timeline, &mut nothing, &mut sink, &|| true).unwrap();
            assert_eq!(report.chunks_sent, 0);
        }
        assert_eq!(started_for, [1, 2]);
        assert_eq!(fanout.subscribers(), 2);
    }

    #[test]
    fn a_subscriber_that_stops_draining_is_bounded_and_its_drops_are_counted() {
        let fanout = Fanout::new();
        let (_reader_tx, reading) = fanout.subscribe();
        let (_stalled_tx, stalled) = fanout.subscribe();
        let frame = Outbound::Frame(Arc::new(vec![0u8; 3_840]));

        // Twice the ceiling, so the stalled subscriber is well past it and the
        // one that is reading is never behind.
        let broadcasts = SUBSCRIBER_QUEUE_LIMIT * 2;
        for _ in 0..broadcasts {
            assert_eq!(fanout.broadcast(frame.clone()), 2, "nobody is disconnected");
            assert!(reading.recv().is_ok(), "the draining client keeps up");
        }

        // The stalled one holds exactly its ceiling and not one item more.
        let mut held = 0usize;
        while stalled.try_recv().is_ok() {
            held += 1;
        }
        assert_eq!(
            held, SUBSCRIBER_QUEUE_LIMIT,
            "a stalled subscriber must not accumulate past its ceiling"
        );
        assert_eq!(
            fanout.dropped() as usize,
            broadcasts - SUBSCRIBER_QUEUE_LIMIT,
            "every dropped item is counted, so a drop is never silent"
        );
    }

    #[test]
    fn the_writer_gives_its_thread_back_when_it_is_no_longer_wanted() {
        let timeline = MonotonicTimeline::new();
        // The sender is deliberately held: the writer has to stop because it
        // was told to, not because the queue disconnected.
        let (_tx, rx) = mpsc::sync_channel::<Outbound>(SUBSCRIBER_QUEUE_LIMIT);
        let started = std::time::Instant::now();
        let written = write_outbound(&mut Vec::new(), timeline, &rx, &|| false).unwrap();
        assert_eq!(written, 0);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "a writer that cannot notice it is unwanted holds its slot for ever"
        );
    }

    #[test]
    fn everything_already_queued_is_written_before_the_writer_stops() {
        let timeline = MonotonicTimeline::new();
        let (tx, rx) = mpsc::sync_channel::<Outbound>(SUBSCRIBER_QUEUE_LIMIT);
        for byte in [7u8, 8, 9] {
            tx.send(Outbound::Frame(Arc::new(vec![byte]))).unwrap();
        }
        let mut wire = Vec::new();
        let written = write_outbound(&mut wire, timeline, &rx, &|| false).unwrap();
        assert_eq!(written, 3, "a stop is not a reason to drop queued audio");
        assert_eq!(
            wire,
            vec![7u8, 8, 9],
            "the end of a stream is queued like anything else, so it has to go out"
        );
    }

    #[test]
    fn a_client_that_has_gone_is_dropped_and_the_stream_carries_on() {
        let fanout = Fanout::new();
        let (_a_tx, a) = fanout.subscribe();
        let (b_tx, b) = fanout.subscribe();
        drop(b);
        drop(b_tx);
        assert_eq!(fanout.broadcast(Outbound::Frame(Arc::new(vec![7]))), 1);
        assert_eq!(fanout.subscribers(), 1);
        assert!(a.recv().is_ok());
    }

    #[test]
    fn a_request_is_answered_with_the_clients_own_stamp_echoed_and_two_server_ones() {
        let timeline = MonotonicTimeline::new();
        let request = encode(&Message::TimeSync(TimeSync {
            t0_ns: 4_242,
            t1_ns: 0,
            t2_ns: 0,
            t3_ns: 0,
        }))
        .unwrap();
        let (tx, rx) = mpsc::sync_channel(SUBSCRIBER_QUEUE_LIMIT);
        let mut source = std::io::Cursor::new(request);
        read_requests(&mut source, timeline, &tx, &|| true);
        drop(tx);

        let mut wire = Vec::new();
        write_outbound(&mut wire, timeline, &rx, &|| true).unwrap();

        let decoded = decode_frame(&wire);
        match decoded.outcome {
            FrameOutcome::Decoded(Message::TimeSync(reply)) => {
                assert_eq!(reply.t0_ns, 4_242, "the client's own stamp comes back");
                assert!(reply.t1_ns > 0);
                assert!(reply.t2_ns >= reply.t1_ns, "received before transmitted");
                assert!(reply.t2_ns <= timeline.now_ns());
                assert_eq!(reply.t3_ns, 0, "only the client can stamp t3");
            }
            other => panic!("expected a time sync reply, got {:?}", other),
        }
    }
}
