//! What keeps a TCP listener of this server taking connections for as long as
//! the process runs.
//!
//! There are three: the speakers' (`--listen`), the control plane's
//! (`--control-listen`) and the UPnP renderers' (`--upnp-listen`). Each is
//! one thread that accepts and a fixed set of threads that serve, all made at
//! start and none made later (`crate::clients` says why). So a thread of
//! these that ended would be missed until the server is started again: who is
//! connected plays on, and who is not cannot come back. Two things could end
//! one:
//!
//! - **`accept` fails.** Most of its errors pass: no file descriptor free for
//!   a moment, no memory for a socket, a connection that was gone before it
//!   was taken, a firewall's refusal (accept(2)). [`accept_each`] says so
//!   once and goes on.
//! - **Serving one connection panics.** [`outlive`] ends that connection and
//!   not the thread.

use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use std::time::Duration;

use crate::startup::EXIT_TRANSPORT;
use crate::status::report;

/// How long an acceptor rests between two tries that fail in a row. Without
/// it a server with no descriptor free would spin: the connection it cannot
/// take stays in the queue, so the next try fails as fast as it is made. Long
/// enough to cost nothing, short enough that nobody notices it once accepting
/// works again, and that a run which is stopping does not wait for it.
const RETRY: Duration = Duration::from_millis(100);

/// After how many failed tries in a row a listener is said again, about once
/// a minute at [`RETRY`]: an error that does not pass leaves a port nobody
/// can connect to, and the newest lines of the log must show it.
const SAY_AGAIN: u64 = 600;

/// Accept on `listener`, which the log calls `name`, and hand every
/// connection to `hand_over`, until `keep` is cleared.
///
/// An error that may pass is said and tried again ([`accept_from`]). One
/// that says there is no listener any more never passes, and then the process
/// ends, with the exit code of a speakers' port that could not be bound: what
/// starts it again (`restart:` in `deploy/compose.yaml`) is what gives it a
/// listener again, and a server that nobody can reach must not look like one
/// that works. It ends from here because the supervisor may be waiting, with
/// no timeout, for a client that can no longer connect (`crate::supervise`).
pub fn accept_each(
    name: &str,
    listener: &TcpListener,
    keep: &AtomicBool,
    mut hand_over: impl FnMut(TcpStream, SocketAddr),
) {
    let ended = accept_from(
        name,
        keep,
        || listener.accept(),
        |(connection, peer)| {
            outlive(name, Some(peer), || hand_over(connection, peer));
        },
        thread::sleep,
        report,
    );
    if let Err(gone) = ended {
        report(
            &format!("{} is gone, so this server stops", name),
            &gone.to_string(),
        );
        std::process::exit(i32::from(EXIT_TRANSPORT));
    }
}

/// The loop of [`accept_each`], over any `accept`: `Ok` when `keep` was
/// cleared, and the error when it says there is no listener any more.
///
/// The first error in a row is said, and tried again at once: one that was a
/// single connection's is gone with it. The next ones rest for [`RETRY`]
/// each, whatever they are, so that no error can make this loop spin, and
/// every [`SAY_AGAIN`]th is said. The first connection after them is said too.
fn accept_from<C>(
    name: &str,
    keep: &AtomicBool,
    mut accept: impl FnMut() -> io::Result<C>,
    mut hand_over: impl FnMut(C),
    mut rest: impl FnMut(Duration),
    mut say: impl FnMut(&str, &str),
) -> io::Result<()> {
    let mut failed = 0u64;
    while keep.load(Ordering::SeqCst) {
        match accept() {
            Ok(connection) => {
                if failed > 0 {
                    say(
                        &format!("{} takes connections again", name),
                        &format!("failed_tries={}", failed),
                    );
                    failed = 0;
                }
                hand_over(connection);
            }
            Err(e) if no_listener(&e) => return Err(e),
            Err(e) => {
                failed += 1;
                if failed % SAY_AGAIN == 1 {
                    say(
                        &format!("{} could not take a connection, and goes on trying", name),
                        &e.to_string(),
                    );
                }
                if failed > 1 {
                    rest(RETRY);
                }
            }
        }
    }
    Ok(())
}

/// Whether accept(2) answered that there is no listening socket: the
/// descriptor is not open (`EBADF`), does not listen (`EINVAL`) or is no
/// socket (`ENOTSOCK`), in Linux's numbers.
fn no_listener(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(9 | 22 | 88))
}

/// Serve every connection that arrives on `jobs`, one at a time, and say on
/// `free` after each that worker `index` can take the next, however serving
/// it ended: the life of one worker of a fixed pool, which the log calls
/// `who`. Returns when the pool is gone.
pub fn serve_each(
    who: &str,
    index: usize,
    jobs: Receiver<TcpStream>,
    free: &Sender<usize>,
    serve: impl Fn(TcpStream),
) {
    for connection in jobs {
        let peer = connection.peer_addr().ok();
        outlive(who, peer, || serve(connection));
        if free.send(index).is_err() {
            return;
        }
    }
}

/// Do `work`, which serves the connection from `peer`, and return even if it
/// panics: what it owns is dropped, its connection with it, and the log says
/// that the thread it calls `who` goes on. The panic's own message, with the
/// place, has been printed by then.
///
/// `AssertUnwindSafe` holds because no module panics at a lock that a panic
/// left poisoned (each one's `lock` takes it as it is), so one that held a
/// lock stops nobody after it; and because what a connection borrows from
/// the server (the place of an event stream or of an artwork fetch, the one
/// recording being fitted) is given back by a `Drop`.
pub fn outlive(who: &str, peer: Option<SocketAddr>, work: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(work)).is_err() {
        report(
            &format!("{} panicked and goes on", who),
            &format!(
                "the connection from {} is closed",
                peer.map_or("an unknown peer".to_string(), |p| p.to_string())
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::OwnedFd;
    use std::process::Command;
    use std::sync::mpsc;

    fn errno(number: i32) -> io::Error {
        io::Error::from_raw_os_error(number)
    }

    /// What the loop did with a script of accept's answers: the connections
    /// handed over, the rests between tries, what was said, and how it ended.
    /// The script's last connection is numbered 0 and clears `keep`; asked
    /// for more than the script holds, `accept` fails the test.
    struct Ran {
        handed: Vec<u32>,
        rests: Vec<Duration>,
        said: Vec<String>,
        ended: io::Result<()>,
    }

    fn run(script: Vec<io::Result<u32>>) -> Ran {
        let keep = AtomicBool::new(true);
        let mut script = VecDeque::from(script);
        let (mut handed, mut rests, mut said) = (Vec::new(), Vec::new(), Vec::new());
        let ended = accept_from(
            "the test listener",
            &keep,
            || script.pop_front().expect("a try too many"),
            |connection| {
                handed.push(connection);
                keep.store(connection != 0, Ordering::SeqCst);
            },
            |rest| rests.push(rest),
            |what, why| said.push(format!("{what}: {why}")),
        );
        assert!(script.is_empty(), "every answer was asked for");
        Ran {
            handed,
            rests,
            said,
            ended,
        }
    }

    /// The errors of accept(2) that pass, by their Linux numbers: what
    /// happened to one connection, what the server is short of, and what a
    /// listener that does not block says.
    #[test]
    fn an_error_that_passes_is_said_once_and_the_next_connection_is_taken() {
        for (name, number) in [
            ("EPERM", 1),
            ("EAGAIN", 11),
            ("ENOMEM", 12),
            ("ENFILE", 23),
            ("EMFILE", 24),
            ("EPROTO", 71),
            ("ENOPROTOOPT", 92),
            ("EOPNOTSUPP", 95),
            ("ENETDOWN", 100),
            ("ENETUNREACH", 101),
            ("ECONNABORTED", 103),
            ("ENOBUFS", 105),
            ("ETIMEDOUT", 110),
            ("EHOSTDOWN", 112),
            ("EHOSTUNREACH", 113),
        ] {
            let fails = || Err(errno(number));
            let ran = run(vec![
                Ok(1),
                fails(),
                Ok(2),
                fails(),
                fails(),
                fails(),
                Ok(3),
                Ok(0),
            ]);
            assert!(ran.ended.is_ok(), "{name}: {:?}", ran.ended);
            assert_eq!(ran.handed, [1, 2, 3, 0], "{name}");
            assert_eq!(
                ran.rests,
                [RETRY, RETRY],
                "{name}: one alone costs nobody a wait, the ones that follow it do"
            );
            let failed = format!(
                "the test listener could not take a connection, and goes on trying: {}",
                errno(number)
            );
            assert_eq!(
                ran.said,
                [
                    failed.as_str(),
                    "the test listener takes connections again: failed_tries=1",
                    failed.as_str(),
                    "the test listener takes connections again: failed_tries=3",
                ],
                "{name}"
            );
        }
    }

    #[test]
    fn an_error_that_lasts_is_said_again_about_once_a_minute() {
        let mut script: Vec<_> = (0..1_201).map(|_| Err(errno(24))).collect();
        script.push(Ok(0));
        let ran = run(script);
        let failed = format!(
            "the test listener could not take a connection, and goes on trying: {}",
            errno(24)
        );
        assert_eq!(
            ran.said,
            [
                failed.as_str(),
                failed.as_str(),
                failed.as_str(),
                "the test listener takes connections again: failed_tries=1201",
            ]
        );
        assert_eq!(ran.rests.len(), 1_200);
        assert_eq!(RETRY * SAY_AGAIN as u32, Duration::from_secs(60));
    }

    #[test]
    fn an_error_that_says_there_is_no_listener_ends_the_loop_at_once() {
        for (name, number) in [("EBADF", 9), ("EINVAL", 22), ("ENOTSOCK", 88)] {
            let ran = run(vec![Ok(1), Err(errno(24)), Err(errno(number))]);
            assert_eq!(
                ran.ended.expect_err(name).raw_os_error(),
                Some(number),
                "{name}"
            );
            assert_eq!(ran.handed, [1], "{name}");
            assert!(ran.rests.is_empty(), "{name}");
        }
    }

    /// The kernel's own answers for descriptors that do not listen: a file
    /// (`ENOTSOCK`) and a socket that is connected (`EINVAL`).
    #[test]
    fn what_the_kernel_says_of_a_descriptor_that_does_not_listen_ends_the_loop() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let connected = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let file = File::open("/dev/null").unwrap();
        for (descriptor, number) in [(OwnedFd::from(file), 88), (OwnedFd::from(connected), 22)] {
            let no_listener = TcpListener::from(descriptor);
            let ended = accept_from(
                "the test listener",
                &AtomicBool::new(true),
                || no_listener.accept(),
                |_| {},
                |_| panic!("it was tried again"),
                |_, _| {},
            );
            let gone = ended.expect_err("there is no listener");
            assert_eq!(gone.raw_os_error(), Some(number));
        }
    }

    /// This test runs itself again in a process of its own, for the one to
    /// watch the other end.
    #[test]
    fn a_process_whose_listener_is_gone_ends_and_says_why() {
        const IN_THE_OTHER: &str = "CHORUS_TEST_LISTENER_IS_GONE";
        if std::env::var_os(IN_THE_OTHER).is_some() {
            let no_listener = TcpListener::from(OwnedFd::from(File::open("/dev/null").unwrap()));
            let keep = AtomicBool::new(true);
            accept_each("the test listener", &no_listener, &keep, |_, _| {});
            unreachable!("the process has ended");
        }
        let process = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--nocapture"])
            .arg("listening::tests::a_process_whose_listener_is_gone_ends_and_says_why")
            .env(IN_THE_OTHER, "1")
            .output()
            .unwrap();
        assert_eq!(
            process.status.code(),
            Some(i32::from(EXIT_TRANSPORT)),
            "{process:?}"
        );
        let why = format!(
            "chorus-server: the test listener is gone, so this server stops: {}\n",
            errno(88)
        );
        let said = String::from_utf8_lossy(&process.stderr);
        assert!(said.contains(&why), "{said}");
    }

    #[test]
    fn a_stop_is_seen_after_one_rest_however_long_accept_fails() {
        let keep = AtomicBool::new(true);
        let mut tries = 0;
        let ended = accept_from(
            "the test listener",
            &keep,
            || {
                tries += 1;
                Err::<(), _>(errno(24))
            },
            |()| {},
            |_| {
                assert!(keep.swap(false, Ordering::SeqCst), "it was told to stop");
            },
            |_, _| {},
        );
        assert!(ended.is_ok());
        assert_eq!(
            tries, 2,
            "the one that is tried again at once, and one more"
        );
    }

    #[test]
    fn a_hand_over_that_panics_does_not_end_the_loop() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        // Both are in the listener's queue before the loop starts.
        let _clients = [(); 2].map(|()| TcpStream::connect(listener.local_addr().unwrap()));
        let keep = AtomicBool::new(true);
        let mut handed = 0;
        accept_each("the test listener", &listener, &keep, |_, _| {
            handed += 1;
            assert_ne!(handed, 1, "planted");
            keep.store(false, Ordering::SeqCst);
        });
        assert_eq!(handed, 2);
    }

    #[test]
    fn a_worker_whose_serving_panics_says_it_is_free_and_serves_the_next_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (to_worker, jobs) = mpsc::sync_channel::<TcpStream>(1);
        let (returning, free) = mpsc::channel();
        let worker = thread::spawn(move || {
            serve_each("test-worker-7", 7, jobs, &returning, |mut connection| {
                let mut asked = [0u8; 1];
                connection.read_exact(&mut asked).unwrap();
                assert_ne!(&asked, b"!", "planted");
                connection.write_all(&asked).unwrap();
            })
        });
        for (asked, answer) in [(b"!", ""), (b"a", "a"), (b"!", ""), (b"b", "b")] {
            let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            to_worker.send(listener.accept().unwrap().0).unwrap();
            client.write_all(asked).unwrap();
            let mut got = String::new();
            client.read_to_string(&mut got).expect("it is closed");
            assert_eq!(got, answer);
            assert_eq!(free.recv(), Ok(7), "the worker is free again");
        }
        drop(to_worker);
        worker.join().expect("the worker ends with its pool");
    }

    #[test]
    fn a_panic_in_the_work_is_outlived_and_what_it_owned_is_dropped() {
        let dropped = RefCell::new(Vec::new());
        struct Owned<'a>(&'a RefCell<Vec<&'static str>>);
        impl Drop for Owned<'_> {
            fn drop(&mut self) {
                self.0.borrow_mut().push("owned");
            }
        }
        let owned = Owned(&dropped);
        outlive("test-worker", None, move || {
            let _owned = owned;
            panic!("planted");
        });
        dropped.borrow_mut().push("after");
        assert_eq!(dropped.into_inner(), ["owned", "after"]);
    }
}
