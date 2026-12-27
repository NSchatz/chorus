//! The second phase of a start: the control channel and the zone state it
//! serves, this server's identity, and the multicast DNS and UPnP sockets, all
//! before any thread exists. The TV relay's socket is bound later
//! ([`super::relay`]), and the audio socket last, by `main`.

use std::path::PathBuf;
use std::sync::Arc;

use chorus_control::transport::{Transport, ZoneTransports};
use chorus_control::zones::{Zone, Zones};
use chorus_discovery::dnssd::{Advertisement, AUDIO_SERVICE, CONTROL_SERVICE};
use chorus_discovery::net::{advertisable_addresses, Advertiser};
use chorus_protocol::v2::session::Identity;

use super::{port_of, Refused, EXIT_ADVERTISE, EXIT_CONFIG, EXIT_CONTROL, EXIT_SOLOIST, EXIT_UPNP};
use crate::config::ServerConfig;
use crate::control::{initial_state, ControlPlane, ControlState};
use crate::session::{identity_source, load_identity, Adoptions, IdentitySource};
use crate::{announce, upnp};

/// What this phase made. Its sockets are open and nothing serves them yet.
///
/// No `Debug`: the identity holds this server's private key.
pub struct Bound {
    /// The tier each zone was declared in.
    pub transports: ZoneTransports,
    /// The control channel, bound, and the state it serves, with
    /// `--control-listen`.
    pub control: Option<(ControlPlane, Arc<ControlState>)>,
    /// The time zone the schedule keeps civil time in, with
    /// `--control-listen`.
    pub schedule_zone: Option<chorus_schedule::Zone>,
    /// The control channel's port as it was bound, 0 without one.
    pub control_port: u16,
    /// Where the identity is kept.
    pub identity_source: IdentitySource,
    /// This server's id and long-term key.
    pub identity: Identity,
    /// The endpoints this server has adopted.
    pub adoptions: Adoptions,
    /// The multicast DNS advertiser, with `--advertise`.
    pub advertiser: Option<Advertiser>,
    /// The UPnP AV media renderers' sockets, with `--upnp`.
    pub upnp_sockets: Option<upnp::Sockets>,
}

impl Bound {
    /// Load the zone state and the identity `config` names and bind the
    /// control, multicast DNS and UPnP sockets it asks for, printing a line
    /// for each as it goes. The first problem found is the one refused.
    /// Starts no thread.
    pub fn open(config: &ServerConfig) -> Result<Bound, Refused> {
        // WIFI-7's AC-6: "SHALL report, for every zone it serves, the transport in
        // force and the bound that transport is held to, so that no zone's tier is
        // implicit".
        //
        // The zones this server SERVES are the ones its zone state holds, and that
        // set is not `config.zones`: `initial_state` ignores the command line
        // entirely whenever a state file loads, which is the documented restart
        // (`docs/decisions/0018-the-persisted-zone-state.md` -- `--zone` is read
        // only when there is no persisted state). So the report is taken below,
        // from the state itself, once it exists. Reporting from `config.zones` here
        // would say nothing about a restarted house and would print a tier for a
        // zone nobody serves, which is the same implicit tier from both ends.
        let transports = ZoneTransports::new(&config.zone_transports);

        // The control channel is bound first: before a thread exists, before the
        // audio socket is bound, and before anything could be served. AC-9 asks
        // that a server which cannot bind its control address exits non-zero
        // naming the address and the reason and does not serve audio while
        // reporting itself as controllable, and doing it first is what makes that
        // true by construction rather than by care.
        let mut control = None;
        let mut schedule_zone = None;
        if let Some(address) = &config.control_listen {
            schedule_zone = Some(load_schedule_zone(config)?);
            control = Some(open_control(config, address, &transports)?);
        } else {
            // No control channel, so this server holds no zone state and serves no
            // zone: there is no tier in force anywhere for a reader to have to
            // guess at. A `--zone` declaration made anyway is reported as what it
            // is rather than being silently dropped.
            report_zone_tiers(&transports, &[], &config.zone_transports);
        }

        // (goal 16) The control port as it was bound (a configured port 0 has a
        // number by now): one of the server's own listeners for the players'
        // fetch policy.
        let control_port = control
            .as_ref()
            .map_or(0, |(plane, _)| port_of(plane.address()));

        let (identity_source, identity, adoptions) = open_identity(config)?;
        // (goal 18) Who this server is to a controller that has to recognise it
        // again at another address (Home Assistant's zeroconf discovery): `id`,
        // derived from the fingerprint of the server's public key, the identity
        // the renderers' UDNs derive from too. It survives a restart exactly
        // when the key does: with `--ephemeral-identity` the key is made anew
        // at every start, and so is the id (a throwaway run is a new server).
        let server_id = announce::server_id(&identity.keypair.public);
        if let Some((_, state)) = &control {
            state.set_server(
                &server_id,
                &format!("chorus-server {}", env!("CARGO_PKG_VERSION")),
            );
        }

        let advertiser =
            open_advertiser(config, control.as_ref().map(|(plane, _)| plane), &server_id)?;
        let upnp_sockets = bind_upnp(config)?;
        check_soloist_dir(config)?;

        Ok(Bound {
            transports,
            control,
            schedule_zone,
            control_port,
            identity_source,
            identity,
            adoptions,
            advertiser,
            upnp_sockets,
        })
    }
}

/// Civil time for the schedule, loaded before any thread exists.
fn load_schedule_zone(config: &ServerConfig) -> Result<Zone, Refused> {
    let tz = std::env::var("TZ").ok();
    match load_zone(
        config.tz.as_deref(),
        tz.as_deref(),
        Path::new("/etc/localtime"),
    ) {
        Ok(found) => {
            println!(
                "chorus-server: civil tz={} source={} keeps={} clock={} schedule_time_scale={}",
                found.tz,
                found.source,
                found.zone,
                if config.civil_time.is_some() {
                    "fixed"
                } else if config.civil_time_from.is_some() {
                    "from"
                } else {
                    "system"
                },
                config.schedule_time_scale
            );
            if found.is_unasked_utc() {
                println!(
                    "chorus-server: alarms and quiet hours go by UTC here; in a house that does \
                     not, set TZ to its time zone, for example TZ=Europe/Berlin"
                );
            }
            Ok(found.zone)
        }
        Err(e) => Err(Refused::new(EXIT_CONFIG, "the time zone was refused", e)
            .stopped("chorus-server: stopped reason=tz-refused chunks_sent=0 played=0")),
    }
}

/// The time zone civil time is kept in, and where it was found.
#[derive(Debug)]
struct FoundZone {
    zone: Zone,
    /// The file or the TZ string it was read from, or `UTC`.
    tz: String,
    /// `--tz`, `TZ`, `TZ-posix`, `localtime` or `default`.
    source: &'static str,
}

impl FoundZone {
    /// Whether this is UTC and nobody named it. A container whose image holds
    /// no `/etc/localtime` is that, and so is a host that keeps its clock in
    /// UTC: neither says anything about where the house is.
    fn is_unasked_utc(&self) -> bool {
        matches!(self.source, "localtime" | "default") && self.zone.is_utc()
    }
}

/// Where the schedule's civil time comes from: `flag` (`--tz <path>`), else
/// `tz` (`$TZ`: a zoneinfo name checked with the schedule library's safe-name
/// rule and read under `/usr/share/zoneinfo`, an absolute path, or a POSIX TZ
/// string), else the file `localtime` (`/etc/localtime`), else UTC. A file
/// named and unreadable, or not a zone, is a refusal (exit 2): an alarm kept
/// in a zone nobody chose rings at the wrong hour.
fn load_zone(flag: Option<&str>, tz: Option<&str>, localtime: &Path) -> Result<FoundZone, String> {
    use chorus_schedule::zone::is_safe_zoneinfo_name;
    let read = |path: &str, source: &'static str| -> Result<FoundZone, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{} ({}): {}", path, source, e))?;
        let zone = Zone::from_tzif(&bytes)
            .map_err(|e| format!("{} ({}) is not a TZif zone: {}", path, source, e))?;
        Ok(FoundZone {
            zone,
            tz: path.to_string(),
            source,
        })
    };
    if let Some(path) = flag {
        return read(path, "--tz");
    }
    // Empty is unset, which is how a compose file passes on a TZ nobody set.
    let tz = tz.map(|tz| tz.strip_prefix(':').unwrap_or(tz));
    if let Some(tz) = tz.filter(|tz| !tz.is_empty()) {
        if tz.starts_with('/') {
            return read(tz, "TZ");
        }
        if is_safe_zoneinfo_name(tz) {
            let path = format!("/usr/share/zoneinfo/{}", tz);
            if Path::new(&path).exists() {
                return read(&path, "TZ");
            }
        }
        return match Zone::from_posix(tz) {
            Ok(zone) => Ok(FoundZone {
                zone,
                tz: tz.to_string(),
                source: "TZ-posix",
            }),
            Err(_) => Err(format!(
                "$TZ is '{}', which is neither a safe zoneinfo name under /usr/share/zoneinfo nor \
                 a POSIX TZ string",
                tz
            )),
        };
    }
    // Not `exists`, which follows a link: one that leads to a file this image
    // does not hold would read as no file, and the house would keep UTC.
    if localtime.symlink_metadata().is_ok() {
        // A link's target has the zone's name in it.
        let target = std::fs::read_link(localtime).ok();
        let path = target.as_deref().unwrap_or(localtime);
        let path = localtime.parent().unwrap_or(localtime).join(path);
        return read(&path.display().to_string(), "localtime").map_err(|e| {
            format!(
                "{}; set TZ to the house's time zone, for example TZ=Europe/Berlin",
                e
            )
        });
    }
    Ok(FoundZone {
        zone: Zone::utc(),
        tz: "UTC".to_string(),
        source: "default",
    })
}

/// The zone state this run starts from, its tiers reported and the model told
/// what this server is configured with. With it, the file it persists to and
/// whether it came from there.
fn load_zones(
    config: &ServerConfig,
    transports: &ZoneTransports,
) -> Result<(Zones, PathBuf, bool), Refused> {
    let (mut zones, state_path, from_file) = match initial_state(
        config.state_file.as_deref(),
        &config.zones,
        &config.group_audio,
        &config.listen,
    ) {
        Ok(v) => v,
        Err(e) => {
            return Err(Refused::new(
                EXIT_CONTROL,
                "the control plane refused to start",
                e.to_string(),
            )
            .stopped("chorus-server: stopped reason=control-refused chunks_sent=0 played=0"));
        }
    };
    // AC-6, over the zones this server actually serves: the state that was
    // just loaded, whether it came off the command line or off the file.
    report_zone_tiers(transports, zones.zones(), &config.zone_transports);
    // WIFI-7's AC-7: a group holding any wireless zone is held to the
    // wireless buffer policy and the wireless bound, and the report names
    // the zone whose declaration set it. The groups come from the state
    // that was just loaded, so a group a restart reloaded is reported the
    // same way a configured one is.
    for group in ZoneTransports::groups(zones.zones()) {
        println!(
            "chorus-server: {}",
            transports.group_tier(zones.zones(), &group).report()
        );
    }
    // Catalog v2: a room declared wireless cannot hold a bonded set (K91),
    // so the room model is told each room's declared tier.
    zones.set_transports(transports.clone());
    // (goal 18) Where an announcement's URL may come from.
    zones.set_announce_origins(config.announce_origins.clone());
    if !config.announce_origins.is_empty() {
        println!(
            "chorus-server: announce origins={}",
            config
                .announce_origins
                .iter()
                .map(|origin| origin.literal())
                .collect::<Vec<_>>()
                .join(",")
        );
    }
    // (voice, P8) The wake-word models this build carries, listed in the
    // state for the home automation's configuration.
    zones.set_wake_words(wake_words());
    // (ADR 0194) A schedule runtime runs over this model (the conductor
    // is given one whenever there is a control channel): the state lists
    // the chimes an alarm may name and counts each sleep timer down.
    chorus_schedule_runtime::describe_in(&mut zones);
    Ok((zones, state_path, from_file))
}

/// One tier line per zone this server SERVES, and one line per declaration that
/// reaches no zone it serves.
///
/// WIFI-7's AC-6 asks for the transport in force and the bound it is held to
/// "for every zone it serves, so that no zone's tier is implicit", so the list
/// walked is the served zone state and never the `--zone` command line. The two
/// differ in both directions, and both are the same defect:
///
/// - a server restarted against its persisted state is given its zones by the
///   file and serves zones the command line never named;
/// - a `--zone` naming a zone the state does not hold declares a tier for a
///   zone nobody serves.
///
/// The second is reported rather than dropped, because a declaration that
/// silently reaches nothing reads exactly like one that took effect. It is
/// deliberately NOT spelled `zone id=`: that shape is the tier of a zone being
/// served, and this is the absence of one.
fn report_zone_tiers(
    transports: &ZoneTransports,
    served: &[Zone],
    declared: &[(String, Transport)],
) {
    for zone in served {
        println!("chorus-server: {}", transports.report(&zone.id));
    }
    for (id, transport) in declared {
        if !served.iter().any(|zone| zone.id == *id) {
            println!(
                "chorus-server: zone-declaration id={} transport={} \
                 applies_to=no-zone-this-server-serves",
                id, transport
            );
        }
    }
}

/// (voice, P8) The wake-word models this build carries, as the state lists
/// them: each vendored model's name and the phrase its manifest declares. A
/// model whose manifest does not read is not listed (and is never run).
fn wake_words() -> Vec<chorus_control::catalog::WakeWord> {
    chorus_wakeword::builtin()
        .iter()
        .filter_map(|builtin| {
            let manifest = chorus_wakeword::Manifest::from_json(builtin.manifest).ok()?;
            Some(chorus_control::catalog::WakeWord {
                id: builtin.name.to_string(),
                phrase: manifest.phrase,
            })
        })
        .collect()
}

/// The control state, and the control channel bound on `address` to serve it.
fn open_control(
    config: &ServerConfig,
    address: &str,
    transports: &ZoneTransports,
) -> Result<(ControlPlane, Arc<ControlState>), Refused> {
    let (zones, state_path, from_file) = load_zones(config, transports)?;
    let zone_count = zones.zones().len();
    let mut state = ControlState::new(zones, config.state_file.as_ref().map(|_| state_path));
    state.set_event_streams(config.event_streams);
    // A fixed civil time, when one is configured, before any group is
    // planned onto a slot: the quiet hours it activates clamp first.
    state.set_civil_time(config.civil_time);
    if config.slots > 0 {
        for group in state.serve_on_slots(config.slots) {
            println!(
                "chorus-server: slots group={} source=none reason=every-slot-in-use slots={}",
                group, config.slots
            );
        }
    }
    let state = Arc::new(state);
    match ControlPlane::bind(address, Arc::clone(&state)) {
        Ok(plane) => {
            println!(
                "chorus-server: control listening on={} workers={} zones={} \
                 state={} catalog_version={}",
                plane.address(),
                config.control_workers,
                zone_count,
                if from_file { "reloaded" } else { "configured" },
                chorus_control::CATALOG_VERSION
            );
            Ok((plane, state))
        }
        Err(e) => Err(Refused::new(
            EXIT_CONTROL,
            "the control plane refused to start",
            e.to_string(),
        )
        .stopped("chorus-server: stopped reason=control-refused chunks_sent=0 played=0")),
    }
}

/// The server's protocol v2 identity: its long-term key and the endpoints
/// it has adopted. Loaded before any client thread exists, and refused by
/// name when there is nowhere to keep it.
fn open_identity(config: &ServerConfig) -> Result<(IdentitySource, Identity, Adoptions), Refused> {
    let Some(source) = identity_source(
        config.identity_dir.as_deref(),
        config.state_file.as_deref(),
        config.ephemeral_identity,
    ) else {
        return Err(Refused::new(
            EXIT_CONFIG,
            "configuration refused",
            "this server has no identity to present: pass --identity-dir <dir> (or --state-file, \
             whose directory is then used) so its key and adopted endpoints survive a restart, \
             or --ephemeral-identity for a throwaway run",
        )
        .stopped("chorus-server: stopped reason=no-identity chunks_sent=0 played=0"));
    };
    if config.server_id.is_empty() || config.server_id.len() > 255 {
        return Err(Refused::new(
            EXIT_CONFIG,
            "configuration refused",
            format!(
                "--server-id is 1 to 255 bytes, not {}",
                config.server_id.len()
            ),
        )
        .stopped("chorus-server: stopped reason=identity-refused chunks_sent=0 played=0"));
    }
    match load_identity(&source, &config.server_id) {
        Ok((identity, adoptions)) => Ok((source, identity, adoptions)),
        Err(e) => Err(
            Refused::new(EXIT_CONFIG, "the server identity could not be loaded", e)
                .stopped("chorus-server: stopped reason=identity-refused chunks_sent=0 played=0"),
        ),
    }
}

/// The multicast socket, opened before any thread too: a server told to
/// advertise and unable to must say so rather than start and be quietly
/// undiscoverable.
fn open_advertiser(
    config: &ServerConfig,
    plane: Option<&ControlPlane>,
    server_id: &str,
) -> Result<Option<Advertiser>, Refused> {
    if !config.advertise {
        return Ok(None);
    }
    let control_address = plane
        .map(|plane| plane.address().to_string())
        .unwrap_or_else(|| config.listen.clone());
    let advertisements = vec![
        Advertisement {
            instance: config.instance.clone(),
            service: AUDIO_SERVICE.to_string(),
            host: format!("{}.local.", config.instance),
            port: port_of(&config.listen),
            addresses: advertisable_addresses(&config.listen),
            txt: vec![
                ("v".to_string(), chorus_control::CATALOG_VERSION.to_string()),
                ("ctl".to_string(), port_of(&control_address).to_string()),
            ],
        },
        Advertisement {
            instance: config.instance.clone(),
            service: CONTROL_SERVICE.to_string(),
            host: format!("{}.local.", config.instance),
            port: port_of(&control_address),
            addresses: advertisable_addresses(&control_address),
            txt: announce::control_txt(server_id),
        },
    ];
    match Advertiser::open(advertisements) {
        Ok(open) => {
            println!(
                "chorus-server: advertising instances={}",
                open.instances().join(" ")
            );
            Ok(Some(open))
        }
        Err(e) => Err(Refused::new(
            EXIT_ADVERTISE,
            "this server could not advertise itself",
            e.to_string(),
        )
        .stopped("chorus-server: stopped reason=advertise-refused chunks_sent=0 played=0")),
    }
}

/// (goal 16) The UPnP AV media renderers' sockets, bound before any thread
/// too: a server told to be renderers and unable to listen says which
/// port it could not have rather than starting without them.
fn bind_upnp(config: &ServerConfig) -> Result<Option<upnp::Sockets>, Refused> {
    if !config.upnp.on {
        return Ok(None);
    }
    match upnp::Sockets::bind(&config.upnp) {
        Ok(sockets) => Ok(Some(sockets)),
        Err(e) => Err(
            Refused::new(EXIT_UPNP, "the UPnP AV media renderers could not start", e)
                .stopped("chorus-server: stopped reason=upnp-refused chunks_sent=0 played=0"),
        ),
    }
}

/// (goal 17) The receiver directory, read before any thread too: a server
/// told to run receivers through a directory it cannot list says so
/// rather than waiting for ever for sockets that cannot appear.
fn check_soloist_dir(config: &ServerConfig) -> Result<(), Refused> {
    if config.soloist.receivers > 0 {
        let dir = config.soloist.dir.as_deref().unwrap_or("");
        if let Err(e) = std::fs::read_dir(dir) {
            return Err(Refused::new(
                EXIT_SOLOIST,
                "the Soloist receivers could not start",
                format!(
                    "the receiver directory '{}' cannot be read ({}); it is the directory this \
                     server shares with the receiver containers (--soloist-dir)",
                    dir, e
                ),
            )
            .stopped("chorus-server: stopped reason=soloist-refused chunks_sent=0 played=0"));
        }
    }
    Ok(())
}
