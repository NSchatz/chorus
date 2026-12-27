//! What the supervisor does once the server is listening: it opens a source for
//! each stream, hands it to the audio thread and waits for the end of it, until
//! the run stops. One loop for the slot shape and one for the single stream;
//! each prints as it goes and returns the code the process exits with.
//!
//! The channel ends and the `keep` flag a loop uses stay `main`'s. When one is
//! dropped decides when a thread ends, so a loop only borrows them, and none is
//! dropped while it runs or as it returns.

use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use chorus_audio::StreamFormat;
use chorus_measure::ChirpSpec;

use crate::clients::BusySlots;
use crate::config::ServerConfig;
use crate::control::ControlState;
use crate::serve::{ServeError, ServeReport};
use crate::slots::SlotEvent;
use crate::source::{self, PcmSource};
use crate::startup::{EXIT_SOURCE, EXIT_TRANSPORT};
use crate::status::{report, Status};
use crate::stream::{next_listener, Fanout};

/// What both loops borrow from `main`.
pub struct Supervised<'a> {
    /// The configuration, which names the source.
    pub config: &'a ServerConfig,
    /// The stream's format.
    pub format: StreamFormat,
    /// The rig's chirp, with `--source chirp`.
    pub chirp: Option<&'a ChirpSpec>,
    /// Where an opened source goes: to the audio thread.
    pub sources: &'a mpsc::Sender<Box<dyn PcmSource>>,
    /// Cleared to stop every thread of the run.
    pub keep: &'a AtomicBool,
    /// What the status lines are printed through.
    pub status: &'a Status,
    /// Where the app is, with a control plane: the last thing a start says,
    /// since it is the one a person needs.
    pub app: Option<String>,
}

/// The slot shape's supervision: the configured stream opened and handed to
/// the audio thread, and again each time it ends, until the run is stopped or
/// the source fails. A slot never ends, so there is no `stream_end` and no
/// "serve once": the process serves until it is stopped.
pub fn serve_slot_shape(
    run: Supervised<'_>,
    ended: &mpsc::Receiver<SlotEvent>,
    failed: &mpsc::Receiver<ServeError>,
) -> ExitCode {
    let Supervised {
        config,
        format,
        chirp,
        sources,
        keep,
        status,
        mut app,
    } = run;
    loop {
        let pcm = match source::open(
            &config.source,
            format,
            config.chunk_us,
            config.tone_ms,
            chirp,
        ) {
            Ok(s) => s,
            Err(e) => {
                keep.store(false, Ordering::SeqCst);
                report(
                    "the PCM source could not be opened",
                    &format!("{}: {}", config.source, e),
                );
                return ExitCode::from(EXIT_SOURCE);
            }
        };
        status.say(&format!("source {}", pcm.describe()));
        if sources.send(pcm).is_err() {
            keep.store(false, Ordering::SeqCst);
            report("the stream stopped", "the chunk emitter is gone");
            status.say("stopped reason=stream-failed");
            return ExitCode::from(EXIT_TRANSPORT);
        }
        if let Some(app) = app.take() {
            status.say(&app);
        }
        // Wait for it to end, or for the audio thread to stop.
        loop {
            if let Ok(e) = failed.try_recv() {
                keep.store(false, Ordering::SeqCst);
                report("the stream stopped", &e.to_string());
                status.say("stopped reason=stream-failed");
                return match e {
                    ServeError::Source(_) => ExitCode::from(EXIT_SOURCE),
                    _ => ExitCode::from(EXIT_TRANSPORT),
                };
            }
            match ended.recv_timeout(Duration::from_millis(200)) {
                Ok(SlotEvent::StreamEnded { chunks }) => {
                    status.say(&format!(
                        "stream ended chunks={}; its slots play silence until it is reopened",
                        chunks
                    ));
                    // A source that ends at once (an empty file) is not
                    // reopened in a tight loop.
                    thread::sleep(Duration::from_millis(200));
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if let Ok(e) = failed.try_recv() {
                        keep.store(false, Ordering::SeqCst);
                        report("the stream stopped", &e.to_string());
                        status.say("stopped reason=stream-failed");
                        return ExitCode::from(EXIT_SOURCE);
                    }
                    keep.store(false, Ordering::SeqCst);
                    report("the stream stopped", "the chunk emitter is gone");
                    status.say("stopped reason=stream-failed");
                    return ExitCode::from(EXIT_TRANSPORT);
                }
            }
        }
    }
}

/// The single-stream shape's supervision: a client waited for, the source
/// opened and handed to the audio thread, and its outcome said, once or again
/// for each stream. `stream_outcomes` is how each stream ended, `arrivals` the
/// id of each client whose session is up, and `busy` the slots still serving
/// one.
pub fn serve_single_stream(
    run: Supervised<'_>,
    stream_outcomes: &mpsc::Receiver<Result<ServeReport, ServeError>>,
    arrivals: &mpsc::Receiver<u64>,
    fanout: &Fanout,
    control: Option<&ControlState>,
    busy: &BusySlots,
) -> ExitCode {
    let Supervised {
        config,
        format,
        chirp,
        sources,
        keep,
        status,
        app,
    } = run;
    if let Some(app) = app {
        status.say(&app);
    }

    // One stream, or one stream after another. `--serve-forever` clears
    // `config.once`, and `deploy/run-server.sh` and `deploy/Dockerfile` both
    // pass it, so this loop is the deployed shape and the single stream is the
    // default one every `tools/` entry point takes.
    loop {
        // A client is waited for before a chunk is cut, so that nothing is
        // produced into an empty room and the stream a listener joins starts
        // where the audio does. The clients that heard a stream that has ended
        // had their end-of-stream signal, so their arrivals are passed over.
        // One that heard none of it starts the next stream, whether it
        // attached just before that end or after it. Each arrival is spent
        // here, so a source that holds nothing is not reopened in a loop.
        if next_listener(arrivals, fanout).is_none() {
            report(
                "a client connection failed",
                "the acceptor stopped before a client attached",
            );
            break ExitCode::from(EXIT_TRANSPORT);
        }

        let pcm = match source::open(
            &config.source,
            format,
            config.chunk_us,
            config.tone_ms,
            chirp,
        ) {
            Ok(s) => s,
            Err(e) => {
                report(
                    "the PCM source could not be opened",
                    &format!("{}: {}", config.source, e),
                );
                break ExitCode::from(EXIT_SOURCE);
            }
        };
        status.say(&format!("source {}", pcm.describe()));

        if sources.send(pcm).is_err() {
            keep.store(false, Ordering::SeqCst);
            report("the stream stopped", "the chunk emitter is gone");
            status.say("stopped reason=stream-failed");
            break ExitCode::from(EXIT_TRANSPORT);
        }

        let outcome = match stream_outcomes.recv() {
            Ok(o) => o,
            Err(_) => {
                keep.store(false, Ordering::SeqCst);
                report("the stream stopped", "the chunk emitter panicked");
                status.say("stopped reason=stream-failed");
                break ExitCode::from(EXIT_TRANSPORT);
            }
        };

        match outcome {
            Ok(served) => {
                status.say(&format!(
                    "stream done chunks_sent={} frames_sent={} bytes_discarded={} \
                     ended_cleanly={} final_sequence={} clients={} dropped_for_slow_clients={}",
                    served.chunks_sent,
                    served.frames_sent,
                    served.bytes_discarded,
                    u8::from(served.ended_cleanly),
                    served.final_sequence,
                    fanout.subscribers(),
                    fanout.dropped()
                ));
                if let Some(state) = control {
                    status.say(&state.report());
                }
                if config.once {
                    keep.store(false, Ordering::SeqCst);
                    // The end of the stream is queued for every client; the
                    // process does not exit under the writers delivering it.
                    let delivered = busy.wait_idle(Duration::from_secs(2));
                    status.say(&format!(
                        "stopped reason=stream-ended clients_finished={}",
                        u8::from(delivered)
                    ));
                    break ExitCode::SUCCESS;
                }
                status.say("stream ended, waiting for the next client");
            }
            Err(e) => {
                keep.store(false, Ordering::SeqCst);
                report("the stream stopped", &e.to_string());
                status.say("stopped reason=stream-failed");
                break match e {
                    ServeError::Source(_) => ExitCode::from(EXIT_SOURCE),
                    _ => ExitCode::from(EXIT_TRANSPORT),
                };
            }
        }
    }
}
