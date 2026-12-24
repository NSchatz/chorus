//! The control channel's routes: one connection served, and what each route
//! answers.

use std::io::{self, BufReader, Read, Write};
use std::net::{IpAddr, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use chorus_control::fanout::ControlFanout;

use super::http::{
    error_body, post_refusal, read_request, refuse_unread, refuse_unread_with, respond,
    respond_to_browser, DeadlineReader, Request, Unreadable, CONTENT_SECURITY_POLICY,
    REQUEST_DEADLINE, WRITE_TIMEOUT,
};
use super::ControlState;
use crate::addressed::Refusal;

/// Serve one connection, whatever it turns out to be, and return the worker's
/// thread to the pool.
pub(super) fn serve_connection(connection: TcpStream, state: &Arc<ControlState>) {
    // Both directions are bounded, and for the same reason: this worker's slot
    // in the fixed pool has to come back. The read side is bounded per REQUEST
    // (REQUEST_DEADLINE, through DeadlineReader); see WRITE_TIMEOUT for the
    // write side.
    let _ = connection.set_write_timeout(Some(WRITE_TIMEOUT));
    let reader_socket = match connection.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut reader = BufReader::new(DeadlineReader {
        socket: reader_socket,
        until: Instant::now() + REQUEST_DEADLINE,
    });
    let mut connection = connection;
    let request = match read_request(&mut reader) {
        Ok(request) => request,
        Err(unreadable) => {
            refuse_unread(&mut connection, unreadable.status(), &unreadable.detail());
            return;
        }
    };
    let path = request.path.split('?').next().unwrap_or("/").to_string();
    let version = requested_version(&request.path);
    // Who is asking, for the one route that is served to one address.
    let peer = connection.peer_addr().ok().map(|a| a.ip().to_canonical());
    // No route answers a request that is not addressed to this server.
    let Ok(own) = connection.local_addr() else {
        return;
    };
    if let Some(refusal) =
        state
            .hosts
            .refusal(request.host.as_deref(), request.over_https, own.port())
    {
        refuse_misdirected(&mut connection, state, &request, &path, &refusal, peer);
        return;
    }
    // (ADR 0200) The recording upload: its rules and its bound are checked
    // against the head, and only then is its body read.
    if let Some(declared) = request.upload {
        serve_room_fit(&mut reader, &mut connection, state, &request, declared);
        return;
    }
    // The two routes that change anything are held to the rules a browser
    // needs to keep a page elsewhere from using them. See post_refusal.
    if request.method == "POST" && (path == "/api/command" || path == "/api/leaving") {
        if let Some((status, detail)) = post_refusal(&request) {
            state.refused.fetch_add(1, Ordering::Relaxed);
            respond(
                &mut connection,
                status,
                "application/json",
                &error_body(&detail),
            );
            return;
        }
    }
    match (request.method.as_str(), path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => respond_to_browser(
            &mut connection,
            "200 OK",
            "text/html; charset=utf-8",
            state.ui.html,
        ),
        // The palette, the scale and the type roles, ahead of the stylesheet
        // that spends them. It is its own file because nothing outside it is
        // allowed to carry a literal, and a check that reads "outside the token
        // file" needs an outside to read.
        ("GET", "/tokens.css") => respond_to_browser(
            &mut connection,
            "200 OK",
            "text/css; charset=utf-8",
            state.ui.tokens,
        ),
        ("GET", "/chorus.css") => respond_to_browser(
            &mut connection,
            "200 OK",
            "text/css; charset=utf-8",
            state.ui.css,
        ),
        ("GET", "/chorus.js") => respond_to_browser(
            &mut connection,
            "200 OK",
            "text/javascript; charset=utf-8",
            state.ui.js,
        ),
        // What every region of the page links to. The paragraphs explaining what
        // a figure counts live here rather than on the surface, and a link to an
        // explanation has to answer with the explanation.
        ("GET", "/docs/control-page.md") => respond_to_browser(
            &mut connection,
            "200 OK",
            "text/plain; charset=utf-8",
            state.ui.doc,
        ),
        // (goal 18) Who this server is and what it accepts: not a state,
        // and nothing changes it while the server runs.
        ("GET", "/api/server") => match state.server_info() {
            Some(info) => respond(&mut connection, "200 OK", "application/json", &info),
            None => respond(
                &mut connection,
                "503 Service Unavailable",
                "application/json",
                &error_body("this server has not loaded its identity yet"),
            ),
        },
        ("GET", "/api/state") => respond(
            &mut connection,
            "200 OK",
            "application/json",
            &state.encoded_state_at(version),
        ),
        // The bound's report half, over the wire. AC-11 asks that what a
        // dropped subscriber lost is counted AND reported, and a count that
        // only appears on the server's stdout at end of stream is not
        // reportable to anything that is running.
        ("GET", "/api/report") => respond(
            &mut connection,
            "200 OK",
            "text/plain; charset=utf-8",
            &format!("{}\n", state.report()),
        ),
        // The Prometheus exporter (goal 15, `crate::metrics`): one more
        // route on this listener, served by this worker; no thread, no port.
        ("GET", "/metrics") => respond(
            &mut connection,
            "200 OK",
            crate::metrics::CONTENT_TYPE,
            &state.metrics(),
        ),
        ("GET", "/api/events") => serve_events(connection, state, version),
        ("GET", "/api/controller-events") => {
            serve_message_events(connection, state, &state.presses, ": controller events")
        }
        ("GET", "/api/voice-events") => {
            serve_message_events(connection, state, &state.voice_events, ": voice events")
        }
        ("GET", "/api/voice-audio") => serve_voice_audio(connection, state, &request.path, peer),
        ("GET", "/api/visualizer") => serve_visualizer(connection, state, &request.path),
        ("GET", "/api/artwork") => serve_artwork(&mut connection, state, &request),
        ("POST", "/api/command") => {
            match state.apply(request.body.trim()) {
                Ok(applied) => respond(&mut connection, "200 OK", "application/json", &applied),
                Err(refusal) => {
                    state.refused.fetch_add(1, Ordering::Relaxed);
                    let status = if refusal.ends_the_session() {
                        // The version is not one this build implements, so the
                        // session is refused rather than the message.
                        "426 Upgrade Required"
                    } else {
                        "400 Bad Request"
                    };
                    respond(
                        &mut connection,
                        status,
                        "application/json",
                        &refusal.encode(),
                    );
                }
            }
        }
        ("POST", "/api/leaving") => {
            let endpoint = request.body.trim().to_string();
            state.endpoint_left(&endpoint);
            respond(&mut connection, "200 OK", "application/json", "{}");
        }
        // The app (`crate::app`): every file of its build output, from the
        // table the build script writes, so there is no route per file here.
        // A path under `/app/` that names none falls through to the 404 below.
        ("GET", app_path)
            if (app_path == "/app" || app_path.starts_with(crate::app::MOUNT))
                && crate::app::respond(
                    &mut connection,
                    app_path,
                    request.if_none_match.as_deref(),
                    CONTENT_SECURITY_POLICY,
                ) => {}
        _ => respond(
            &mut connection,
            "404 Not Found",
            "application/json",
            "{\"v\":1,\"t\":\"error\",\"field\":\"\",\"detail\":\"no such route\"}",
        ),
    }
}

/// Refuse a request that is not addressed to this server: an error message
/// under `/api/`, where a program reads it, and plain text everywhere else,
/// where a person has the address open in a browser.
fn refuse_misdirected(
    connection: &mut TcpStream,
    state: &Arc<ControlState>,
    request: &Request,
    path: &str,
    refusal: &Refusal,
    peer: Option<IpAddr>,
) {
    if request.method == "POST" {
        state.refused.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(line) = &refusal.log {
        println!(
            "chorus-server: {} peer={}",
            line,
            peer.map_or("unknown".to_string(), |ip| ip.to_string())
        );
    }
    if request.upload.is_some() {
        refuse_unread(connection, refusal.status, &refusal.detail);
    } else if path.starts_with("/api/") {
        respond(
            connection,
            refusal.status,
            "application/json",
            &error_body(&refusal.detail),
        );
    } else {
        respond_to_browser(
            connection,
            refusal.status,
            "text/plain; charset=utf-8",
            &format!("{}\n", refusal.detail),
        );
    }
}

/// (ADR 0200) `POST /api/room-fit?zone=<room>`: one recording of the
/// measurement sweep, fitted (`crate::roomfit`).
///
/// In this order, and everything before the body is read is decided from the
/// head alone: the POST rules the command route has (`415`, `403`), then a
/// length that was declared (`411`) and is within
/// [`crate::roomfit::MAX_RECORDING_BYTES`] (`413`). Then the body is read,
/// under the request's one deadline, into memory; then the query is read and
/// the room looked at (`400`, `409`), so those answers reach a peer that has
/// finished sending; then the recording is fitted and dropped. It is never
/// written to a file and never printed; the one line said about it is
/// [`crate::roomfit::Outcome::line`].
fn serve_room_fit<R: Read>(
    reader: &mut R,
    connection: &mut TcpStream,
    state: &Arc<ControlState>,
    request: &Request,
    declared: Option<usize>,
) {
    use crate::roomfit::{self, Refused};
    let refuse = |connection: &mut TcpStream, status: &str, body: &str| {
        state.refused.fetch_add(1, Ordering::Relaxed);
        // The peer may still be sending its recording: see refuse_unread.
        refuse_unread_with(connection, status, body);
    };
    if let Some((status, detail)) = post_refusal(request) {
        return refuse(connection, status, &error_body(&detail));
    }
    let length = match declared {
        None => {
            return refuse(
                connection,
                "411 Length Required",
                &error_body("a recording is sent with a Content-Length, and this one had none"),
            )
        }
        Some(length) if length > roomfit::MAX_RECORDING_BYTES => {
            return refuse(
                connection,
                "413 Content Too Large",
                &error_body(&format!(
                    "a recording is at most {} bytes, and this one says it is {}",
                    roomfit::MAX_RECORDING_BYTES,
                    length
                )),
            )
        }
        Some(length) => length,
    };
    let mut body = vec![0u8; length];
    if let Err(e) = reader.read_exact(&mut body) {
        let unreadable = match e.kind() {
            io::ErrorKind::UnexpectedEof => Unreadable::Malformed,
            _ => Unreadable::from_io(&e),
        };
        return refuse(
            connection,
            unreadable.status(),
            &error_body(&unreadable.detail()),
        );
    }
    // From here the request has been read whole, so an answer is not lost
    // to a peer that is still sending.
    let answer = |connection: &mut TcpStream, refused: &Refused| {
        state.refused.fetch_add(1, Ordering::Relaxed);
        respond(
            connection,
            refused.status,
            "application/json",
            &refused.encode(),
        );
    };
    let query = match roomfit::parse_query(&request.path) {
        Ok(query) => query,
        Err(refused) => return answer(connection, &refused),
    };
    if let Err(refused) = state.room_fit_check(&query.zone) {
        return answer(connection, &refused);
    }
    let Some(outcome) = state.room_fit(&query, &body) else {
        return answer(connection, &Refused::busy());
    };
    drop(body);
    println!("chorus-server: {}", outcome.line);
    if outcome.status != "200 OK" {
        state.refused.fetch_add(1, Ordering::Relaxed);
    }
    respond(
        connection,
        outcome.status,
        "application/json",
        &outcome.body,
    );
}

/// Open one server-sent event stream and hand it to the event writer.
///
/// The first thing written is the state as it stands, so a subscriber is never
/// waiting for a change to learn what is true now; it is written here, by the
/// worker, under the worker's write timeout, and from then on the stream is
/// the event writer's (`crate::events`) and this worker goes back to the pool.
/// A subscriber therefore costs no worker, however long it stays (audit
/// finding B-5). Past the event writer's ceiling (`--event-streams`) a stream
/// is answered `503`, naming the ceiling, and nothing is held.
fn serve_events(mut connection: TcpStream, state: &Arc<ControlState>, version: i64) {
    let Some(claim) = state.events.claim() else {
        state.turned_away.fetch_add(1, Ordering::Relaxed);
        let detail = format!(
            "every one of this server's {} event streams is held; try again, or start the \
             server with a higher --event-streams",
            state.events.ceiling()
        );
        respond(
            &mut connection,
            "503 Service Unavailable",
            "application/json",
            &error_body(&detail),
        );
        return;
    };
    let (opening, inbox) = state.follow(version);
    if write!(
        connection,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\n\
         Connection: close\r\n\r\ndata: {}\n\n",
        opening
    )
    .is_err()
        || connection.flush().is_err()
    {
        return;
    }
    claim.hand_over(connection, inbox, version);
}

/// Open one stream of controller events and hand it to the event writer.
///
/// The same subscriber as `GET /api/events` in everything but what it is
/// sent: a server-sent event stream, one of the event writer's
/// `--event-streams`, refused `503` past that ceiling, kept alive and dropped
/// when stalled by the same rules. It carries one `data: <controller_event>`
/// per controller command the server accepts from now on and NOTHING at the
/// start: a press is not a state, there is no "press as it stands", and one
/// made before this stream was opened is never sent to it. The message is
/// catalog version 2's alone, so `?v=1` changes nothing here.
///
/// `GET /api/voice-events` (voice, P8) is the same subscriber again, fed by
/// the third fanout: one `data: <voice_wake>` per wake word heard from now
/// on, after the opening comment line `: voice events`.
fn serve_message_events(
    mut connection: TcpStream,
    state: &Arc<ControlState>,
    fanout: &ControlFanout,
    opening: &str,
) {
    let Some(claim) = state.events.claim() else {
        state.turned_away.fetch_add(1, Ordering::Relaxed);
        let detail = format!(
            "every one of this server's {} event streams is held; try again, or start the \
             server with a higher --event-streams",
            state.events.ceiling()
        );
        respond(
            &mut connection,
            "503 Service Unavailable",
            "application/json",
            &error_body(&detail),
        );
        return;
    };
    // Attached before the headers go out, so a subscriber that has read them
    // is sent every press accepted after that.
    let inbox = fanout.subscribe();
    if write!(
        connection,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\n\
         Connection: close\r\n\r\n{}\n\n",
        opening
    )
    .is_err()
        || connection.flush().is_err()
    {
        return;
    }
    // Written as they are: the writer renders nothing for a stream at the
    // build's own version.
    claim.hand_over(connection, inbox, chorus_control::CATALOG_VERSION);
}

/// What the body of `GET /api/voice-audio` is: raw samples, no container.
pub const VOICE_AUDIO_CONTENT_TYPE: &str = "application/octet-stream";

/// The header that says what those samples are.
pub const VOICE_AUDIO_FORMAT: &str = "pcm_s16le; rate=16000; channels=1";

/// (voice, P8) Serve one open voice run's audio to its one reader
/// (`docs/control-plane.md`, "Voice: the wake word, the run and its audio";
/// `docs/decisions/0172-*`).
///
/// `GET /api/voice-audio?run=<id>`: the microphone audio of the room the run
/// is in, raw 16 kHz mono 16-bit little-endian PCM, from the response's
/// headers until the run ends, when the server closes the connection. This
/// is the only route that carries microphone audio, and the control plane
/// has no authentication, so it is served under four rules, checked in this
/// order, each refused by name and logged without the identifier:
///
/// 1. the caller's address is the one the server was started with
///    (`--voice-integration`), else `403`;
/// 2. the request names a run, else `400`;
/// 3. a run with that identifier is open, else `404`: one answer for "no
///    run at all" and "not this one", so a wrong guess learns nothing;
/// 4. nobody is reading the run yet, else `409`.
///
/// The reader is then one of the event writer's streams and costs no worker.
fn serve_voice_audio(
    mut connection: TcpStream,
    state: &Arc<ControlState>,
    target: &str,
    peer: Option<IpAddr>,
) {
    let refuse = |connection: &mut TcpStream, status: &str, reason: &str, detail: &str| {
        state.refused.fetch_add(1, Ordering::Relaxed);
        println!(
            "chorus-server: voice route refused reason={} peer={}",
            reason,
            peer.map_or("unknown".to_string(), |p| p.to_string())
        );
        respond(
            connection,
            status,
            "application/json",
            &error_body(&format!("{}: {}", reason, detail)),
        );
    };
    let allowed = state.voice_integration.get();
    if allowed.is_none() || peer.as_ref() != allowed {
        refuse(
            &mut connection,
            "403 Forbidden",
            "not-the-voice-integration",
            "a voice run's audio is served to the address this server was started with \
             (--voice-integration) and to no other",
        );
        return;
    }
    let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
    let run = query
        .split('&')
        .find_map(|pair| pair.strip_prefix("run="))
        .unwrap_or("");
    if run.is_empty() {
        refuse(
            &mut connection,
            "400 Bad Request",
            "no-run-named",
            "name the run: GET /api/voice-audio?run=<the identifier voice_start answered with>",
        );
        return;
    }
    let Some(voice) = state.voice.get() else {
        refuse(
            &mut connection,
            "404 Not Found",
            "no-voice-run",
            "no voice run with that identifier is open",
        );
        return;
    };
    // The stream is claimed before the run is, so a reader turned away at
    // the ceiling has taken nothing.
    let Some(claim) = state.events.claim() else {
        state.turned_away.fetch_add(1, Ordering::Relaxed);
        let detail = format!(
            "every one of this server's {} event streams is held; try again, or start the \
             server with a higher --event-streams",
            state.events.ceiling()
        );
        respond(
            &mut connection,
            "503 Service Unavailable",
            "application/json",
            &error_body(&detail),
        );
        return;
    };
    match voice.claim(run, Instant::now()) {
        Ok(()) => {}
        Err(crate::voice::ClaimRefused::NoRun) => {
            refuse(
                &mut connection,
                "404 Not Found",
                "no-voice-run",
                "no voice run with that identifier is open",
            );
            return;
        }
        Err(crate::voice::ClaimRefused::Taken) => {
            refuse(
                &mut connection,
                "409 Conflict",
                "voice-run-taken",
                "this voice run has its reader already, and a run has one",
            );
            return;
        }
    }
    if write!(
        connection,
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nX-Chorus-Audio-Format: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        VOICE_AUDIO_CONTENT_TYPE, VOICE_AUDIO_FORMAT
    )
    .is_err()
        || connection.flush().is_err()
    {
        voice.reader_gone(run, "reader-gone");
        return;
    }
    claim.hand_over_mic(connection, Arc::clone(voice), run.to_string());
}

/// Open one room's visualizer stream and hand it to the event writer
/// (`crate::lights`, `docs/visualizer.md`, "The HTTP stream").
///
/// `GET /api/visualizer?zone=<room>`: a server-sent event stream, one of the
/// event writer's `--event-streams`, refused `503` past that ceiling, kept
/// alive and dropped when stalled by the same rules as the other two kinds.
/// It opens with one comment line and no frame; from then on it carries one
/// `data: <visualizer message>` per frame it is sent, at most one every
/// [`crate::lights::MIN_FRAME_INTERVAL`], each the room's latest. A request
/// that names no room is refused `400` and one that names a room this server
/// does not have `404`, both before anything is held.
fn serve_visualizer(mut connection: TcpStream, state: &Arc<ControlState>, target: &str) {
    let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
    let zone = query
        .split('&')
        .find_map(|pair| pair.strip_prefix("zone="))
        .unwrap_or("");
    if zone.is_empty() {
        state.refused.fetch_add(1, Ordering::Relaxed);
        respond(
            &mut connection,
            "400 Bad Request",
            "application/json",
            &error_body("name the room: GET /api/visualizer?zone=<room id>"),
        );
        return;
    }
    if !state.locked().zones.zones().iter().any(|z| z.id == zone) {
        state.refused.fetch_add(1, Ordering::Relaxed);
        respond(
            &mut connection,
            "404 Not Found",
            "application/json",
            &error_body("this server has no room of that id"),
        );
        return;
    }
    let Some(lights) = state.lights.get() else {
        respond(
            &mut connection,
            "503 Service Unavailable",
            "application/json",
            &error_body("this server has no visualizer stream yet"),
        );
        return;
    };
    let Some(claim) = state.events.claim() else {
        state.turned_away.fetch_add(1, Ordering::Relaxed);
        let detail = format!(
            "every one of this server's {} event streams is held; try again, or start the \
             server with a higher --event-streams",
            state.events.ceiling()
        );
        respond(
            &mut connection,
            "503 Service Unavailable",
            "application/json",
            &error_body(&detail),
        );
        return;
    };
    // Subscribed before the headers go out, and the conductor told at once:
    // its pass says which slot the room is on, which is what makes the audio
    // thread analyse that slot.
    let subscription = lights.subscribe(zone);
    let _ = state.conductor_wake.try_send(());
    if write!(
        connection,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\n\
         Connection: close\r\n\r\n: visualizer\n\n"
    )
    .is_err()
        || connection.flush().is_err()
    {
        return;
    }
    claim.hand_over_light(connection, subscription);
}

/// Serve the artwork of one group's now-playing record from this origin
/// (`crate::artwork`, `docs/control-plane.md`, "Now-playing artwork";
/// `docs/decisions/0184-*`).
///
/// `GET /api/artwork?group=<id>`: the image at the artwork URL of that
/// group's now-playing record, fetched now by this worker, with its media
/// type, an `ETag` of its bytes and the page's Content-Security-Policy. The
/// request names a group and nothing it carries is ever fetched. `400` when
/// no group is named; `404`, in one wording, when the group has no
/// now-playing record, the record has no artwork or this server has no such
/// group; `502` when the fetch failed, the fetch policy refused the URL, or
/// what came back is not an image or is larger than the bound; `503` when as
/// many fetches as may run at once are running; `504` at the deadline.
fn serve_artwork(connection: &mut TcpStream, state: &Arc<ControlState>, request: &Request) {
    let Some(group) = crate::artwork::group_of(&request.path) else {
        respond(
            connection,
            "400 Bad Request",
            "application/json",
            &error_body("name the group: GET /api/artwork?group=<group id>"),
        );
        return;
    };
    let Some(url) = state.now_playing(group).and_then(|playing| playing.art_url) else {
        respond(
            connection,
            "404 Not Found",
            "application/json",
            &error_body("no group of that id has now-playing artwork"),
        );
        return;
    };
    let Some(artwork) = state.artwork.get() else {
        respond(
            connection,
            "503 Service Unavailable",
            "application/json",
            &error_body("this server fetches no artwork yet"),
        );
        return;
    };
    match artwork.fetch(&url) {
        Ok(image) => image.respond(
            connection,
            request.if_none_match.as_deref(),
            CONTENT_SECURITY_POLICY,
        ),
        Err(refused) => {
            // The URL is not logged: it can carry its origin's token.
            println!(
                "chorus-server: artwork refused group={} reason={}",
                group,
                refused.reason()
            );
            // The fetcher's words can quote what an origin sent.
            let detail: String = refused
                .to_string()
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .take(300)
                .collect();
            respond(
                connection,
                refused.status(),
                "application/json",
                &error_body(&detail),
            );
        }
    }
}

/// The catalog version a `GET` asks its state in: `?v=1` is the v1 shape, and
/// anything else (no query, or a version this build does not render) is the
/// build's own.
fn requested_version(target: &str) -> i64 {
    let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
    if query.split('&').any(|pair| pair == "v=1") {
        1
    } else {
        chorus_control::CATALOG_VERSION
    }
}
