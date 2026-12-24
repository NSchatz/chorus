//! The control channel's listener and its fixed pool of workers.

use std::io::Write;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::Arc;
use std::thread;

use chorus_hostctl::ThreadRegistry;

use super::routes::serve_connection;
use super::{ControlRefused, ControlState};
use crate::hostreport::register_ordinary_thread;
use crate::listening::{accept_each, serve_each};

/// One control worker's slot.
struct Slot {
    to_worker: SyncSender<TcpStream>,
}

/// The control channel's fixed thread pool and the listener it serves.
pub struct ControlPlane {
    listener: TcpListener,
    address: String,
    state: Arc<ControlState>,
    slots: Vec<Slot>,
    free: Receiver<usize>,
}

impl ControlPlane {
    /// Bind the configured address.
    ///
    /// Done before any thread is created and before the audio listener is
    /// bound, so a server that cannot be controlled never reaches the point of
    /// serving audio.
    pub fn bind(address: &str, state: Arc<ControlState>) -> Result<ControlPlane, ControlRefused> {
        let listener = TcpListener::bind(address).map_err(|cause| ControlRefused::Bind {
            address: address.to_string(),
            cause,
        })?;
        let bound = listener
            .local_addr()
            .map(|a| a.to_string())
            .unwrap_or_else(|_| address.to_string());
        Ok(ControlPlane {
            listener,
            address: bound,
            state,
            slots: Vec::new(),
            free: mpsc::channel().1,
        })
    }

    /// The address actually bound, which is the configured one with any
    /// ephemeral port resolved.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The shared state.
    pub fn state(&self) -> &Arc<ControlState> {
        &self.state
    }

    /// Create every worker thread this plane will ever run.
    ///
    /// Each registers itself and sends one unit down `ready`, exactly as
    /// [`crate::clients::ClientPool`] does, so the caller can wait for the
    /// whole population before taking a scheduling report of it.
    pub fn spawn_workers(
        &mut self,
        workers: usize,
        registry: Arc<ThreadRegistry>,
        ready: Sender<()>,
    ) {
        // Artwork fetches hold a worker each, so they are held to half of
        // this pool (`crate::artwork`).
        if let Some(artwork) = self.state.artwork.get() {
            artwork.serve_from_workers(workers);
        }
        let (free_tx, free) = mpsc::channel::<usize>();
        for index in 0..workers {
            let (to_worker, jobs) = mpsc::sync_channel::<TcpStream>(1);
            let registry = Arc::clone(&registry);
            let state = Arc::clone(&self.state);
            let ready = ready.clone();
            let returning = free_tx.clone();
            thread::spawn(move || {
                let role = format!("control-worker-{}", index);
                register_ordinary_thread(&role, &registry);
                if ready.send(()).is_err() {
                    return;
                }
                drop(ready);
                serve_each(&role, index, jobs, &returning, |connection| {
                    serve_connection(connection, &state);
                });
            });
            self.slots.push(Slot { to_worker });
            if free_tx.send(index).is_err() {
                break;
            }
        }
        self.free = free;
    }

    /// How many worker threads this plane created.
    pub fn threads(&self) -> usize {
        self.slots.len()
    }

    /// Run the accept loop. Called on a thread the caller created before its
    /// scheduling report; this function creates none.
    pub fn accept_loop(self, keep: Arc<AtomicBool>) {
        let ControlPlane {
            listener,
            state,
            slots,
            free,
            ..
        } = self;
        accept_each(
            "the control listener",
            &listener,
            &keep,
            |connection, peer| {
                let _ = connection.set_nodelay(true);
                match free.try_recv() {
                    // A free worker is waiting for this, whatever happened
                    // to the connections it served before.
                    Ok(index) => {
                        let _ = slots[index].to_worker.send(connection);
                    }
                    Err(_) => {
                        state.turned_away.fetch_add(1, Ordering::Relaxed);
                        refuse_busy(connection, peer, slots.len());
                    }
                }
            },
        );
    }
}

/// Turn a connection away because every worker is busy.
///
/// The same argument `crates/server/src/clients.rs` makes about audio clients:
/// a server that grows a thread per connection has no bound on threads at all,
/// so the connection is answered honestly and closed.
fn refuse_busy(mut connection: TcpStream, peer: SocketAddr, workers: usize) {
    let body = format!(
        "{{\"v\":1,\"t\":\"error\",\"field\":\"\",\"detail\":\"every one of this server's {} \
         control workers is busy; try again\"}}",
        workers
    );
    let _ = write!(
        connection,
        "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = connection.flush();
    eprintln!(
        "chorus-server: control connection refused peer={} reason=no-free-control-worker \
         workers={}",
        peer, workers
    );
}

#[cfg(test)]
mod tests {
    use std::io::{self, Read};
    use std::time::{Duration, Instant};

    use chorus_control::zones::{Zone, Zones};

    use super::super::lock;
    use super::*;

    /// A plane of ONE worker over one room, running until it is dropped.
    struct Running {
        address: String,
        state: Arc<ControlState>,
        keep: Arc<AtomicBool>,
    }

    impl Drop for Running {
        fn drop(&mut self) {
            // The accept loop looks at the flag after its next connection.
            self.keep.store(false, Ordering::SeqCst);
            let _ = TcpStream::connect(&self.address);
        }
    }

    impl Running {
        /// `prepare` is given the plane before its accept loop runs.
        fn start(prepare: impl FnOnce(&ControlPlane)) -> Running {
            let mut zones = Zones::new("127.0.0.1:4010");
            zones.add(Zone::new("kitchen")).unwrap();
            let state = Arc::new(ControlState::new(zones, None));
            let mut plane = ControlPlane::bind("127.0.0.1:0", Arc::clone(&state)).unwrap();
            prepare(&plane);
            let address = plane.address().to_string();
            let (ready, up) = mpsc::channel();
            plane.spawn_workers(1, Arc::new(ThreadRegistry::new()), ready);
            up.recv_timeout(Duration::from_secs(30)).unwrap();
            let keep = Arc::new(AtomicBool::new(true));
            let running = Arc::clone(&keep);
            thread::spawn(move || plane.accept_loop(running));
            Running {
                address,
                state,
                keep,
            }
        }

        /// All that one request is answered with, on a connection of its own.
        fn ask(&self, request: &str, body: &str) -> io::Result<String> {
            let mut socket = TcpStream::connect(&self.address)?;
            socket.set_read_timeout(Some(Duration::from_secs(30)))?;
            write!(
                socket,
                "{} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\n\r\n{}",
                request,
                self.address,
                body.len(),
                body
            )?;
            let mut answer = String::new();
            socket.read_to_string(&mut answer)?;
            Ok(answer)
        }

        /// The state, asked for until the plane serves it: the one worker may
        /// still be on its way back from the request before, and is then
        /// honestly busy.
        fn state_is_served(&self) -> String {
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                match self.ask("GET /api/state", "") {
                    Ok(answer) if answer.starts_with("HTTP/1.1 200 OK") => return answer,
                    other => assert!(Instant::now() < deadline, "never served: {:?}", other),
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
    }

    /// The planted panic holds the room model's lock, so what is served
    /// afterwards says that both came back: the one worker and the lock.
    #[test]
    fn a_request_that_panics_ends_alone_and_its_worker_serves_the_next_one() {
        let plane = Running::start(|_| {});
        *lock(&plane.state.before_broadcast) = Some(Box::new(|_| panic!("planted")));
        let answer = plane
            .ask(
                "POST /api/command",
                r#"{"v":1,"t":"mute","zone":"kitchen","muted":true}"#,
            )
            .expect("the connection is closed");
        assert_eq!(answer, "", "nothing was said on the one that panicked");
        let state = plane.state_is_served();
        assert!(state.contains(r#""id":"kitchen""#), "{}", state);
    }

    /// A listener that never waits fails every `accept` that finds nobody
    /// there (`EAGAIN`): the call's own error, before and between requests.
    #[test]
    fn a_failed_accept_does_not_close_the_control_plane() {
        let plane = Running::start(|plane| plane.listener.set_nonblocking(true).unwrap());
        for _ in 0..3 {
            plane.state_is_served();
        }
    }
}
