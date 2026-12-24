//! The chorus server: PCM in, timestamped chunks out, under a stated host
//! contract.
//!
//! # The two halves
//!
//! **The audio half** ([`serve`], and `chorus_audio` under it) takes PCM,
//! validates its format, cuts it into fixed-duration chunks on one monotonic
//! timeline, and puts them on a connection. Nothing in it reads a settable
//! clock and nothing in it corrects anything.
//!
//! **The group half** ([`stream`]) is what makes that one stream rather than
//! one stream per client: the chunks are produced once and fanned out, so two
//! clients see the same presentation timestamp for the same content, and each
//! client's connection also carries the time-sync exchange it uses to find
//! that timeline. [`clients`] is who runs it: a fixed pool of connection
//! threads, created before the socket is bound so that the process's thread
//! population is a declared quantity rather than a function of how many
//! endpoints are switched on.
//!
//! **The slots** ([`slots`], [`router`]) are the same thing for every group at
//! once (goal 11): with `--slots S`, S streams cut by the one audio thread on
//! one grid, and each session routed, inside its own session on the one audio
//! port, to the stream of the group its room is in. [`slot_table`] plans which
//! group holds which slot before a change commits, and [`conductor`] carries
//! every change to the sessions it concerns (`room_volume`,
//! `controller_state`, routing). The conductor also runs the
//! [`chorus_schedule_runtime`] (alarms, sleep timers, quiet hours, line-in autoplay)
//! on the civil and monotonic clocks, the only place this server reads the
//! civil one; a slot can play a generated chime or an endpoint's line-in,
//! which [`linein`] accepts from the endpoint's session and the slot plays
//! through the latency-growth plan (`chorus_sync::latency_grow`). With
//! `--players N` (goal 16) a slot can also play one of N network media
//! players: [`playerport`] is the ring a player's decoded audio crosses to
//! the audio thread in, and [`player`] the fixed threads that fill them.
//! With `--upnp` every room, saved group and live group is a UPnP AV media
//! renderer ([`upnp`]) that plays through those players.
//!
//! **The control half** ([`control`]) is the second, separate catalog: zones
//! with names, groups, volume and mute, changed by a versioned JSON message and
//! fanned out to every subscriber. It is on its own connection, it never
//! touches an audio frame, and every thread it needs is created before the
//! scheduling report is taken, for the reason [`clients`] gives about its own.
//!
//! **Firmware** ([`firmware`], goal 14) is staged images verified and sent to
//! a speaker inside its own session, only when the control plane applies a
//! `firmware_install`: nothing installs without that explicit action.
//!
//! **The host half** ([`hostreport`], and `chorus_hostctl` under it) reads the
//! real-time priority ceiling the container was granted, takes a priority no
//! greater than it, bounds every real-time thread with a CPU-time limit before
//! that thread does any audio work, decides the memory-locking question, and
//! reports all of it against what `/proc` says. Those are safety properties on
//! a machine that runs other things: `sched(7)` warns that "a nonblocking
//! infinite loop in a thread scheduled under the SCHED_FIFO, SCHED_RR, or
//! SCHED_DEADLINE policy can potentially block all other threads from
//! accessing the CPU forever", so the bound is the difference between a bug
//! here and an outage elsewhere.
//!
//! # What it refuses
//!
//! A format it does not support, a chunk duration that is not a whole number
//! of frames, a granted ceiling of zero, and a denied memory lock. Each of
//! those is a non-zero exit naming what it read and what it wanted, unless
//! configuration explicitly enabled running without that part of the contract,
//! in which case every subsequent status report says so.

#![warn(missing_docs)]

mod addressed;
pub mod announce;
pub mod app;
pub mod artwork;
pub mod clients;
pub mod conductor;
pub mod config;
pub mod control;
pub mod controller;
pub mod events;
pub mod firmware;
pub mod health;
pub mod hostreport;
pub mod lights;
pub mod linein;
pub mod listening;
pub mod measure;
pub mod mediaplayer;
pub mod metrics;
pub mod mixer;
pub mod mqtt;
pub mod player;
pub mod playerport;
pub mod playersessions;
pub mod probe_media;
pub mod roomfit;
pub mod router;
pub mod serve;
pub mod session;
pub mod slot_table;
pub mod slots;
pub mod soloist;
pub mod soloistport;
pub mod soloistreader;
pub mod source;
pub mod startup;
pub mod status;
pub mod stream;
pub mod supervise;
pub mod sweep;
pub mod targets;
pub mod tvrelay;
pub mod upnp;
pub mod voice;

pub use clients::ClientPool;
pub use config::{ServerConfig, ServerConfigError};
pub use control::{ControlPlane, ControlRefused, ControlState};
pub use hostreport::{ContractRefused, MemoryLockOutcome, RealTimeOutcome};
pub use serve::{serve_stream, ServeError, ServeParams, ServeReport};
pub use stream::{read_requests, write_outbound, Fanout, FanoutSink, Outbound};
