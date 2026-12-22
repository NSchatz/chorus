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
                register_ordinary_thread(&format!("control-worker-{}", index), &registry);
                if ready.send(()).is_err() {
                    return;
                }
                drop(ready);
                for connection in jobs {
                    serve_connection(connection, &state);
                    if returning.send(index).is_err() {
                        return;
                    }
                }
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
        while keep.load(Ordering::SeqCst) {
            let (connection, peer) = match listener.accept() {
                Ok(v) => v,
                Err(_) => return,
            };
            let _ = connection.set_nodelay(true);
            let index = match free.try_recv() {
                Ok(index) => index,
                Err(_) => {
                    state.turned_away.fetch_add(1, Ordering::Relaxed);
                    refuse_busy(connection, peer, slots.len());
                    continue;
                }
            };
            if slots[index].to_worker.send(connection).is_err() {
                return;
            }
        }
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
