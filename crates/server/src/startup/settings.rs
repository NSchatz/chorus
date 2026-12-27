//! The first phase of a start: what this server was told, read and checked
//! before anything is bound and before any thread exists.

use chorus_audio::StreamFormat;
use chorus_measure::ChirpSpec;

use super::{Refused, EXIT_CONFIG, EXIT_SOURCE};
use crate::config::{ServerConfig, ServerConfigError};
use crate::session::{Offer, OfferRefused};
use crate::{mqtt, source};

/// What the arguments and the files they name came to.
///
/// No `Debug`: the MQTT settings hold the password.
pub struct Settings {
    /// The arguments, parsed and checked together.
    pub config: ServerConfig,
    /// The MQTT publisher's settings, with `--mqtt-broker`.
    pub mqtt: Option<mqtt::Settings>,
    /// The stream's format.
    pub format: StreamFormat,
    /// The stream as it is announced to every endpoint.
    pub offer: Offer,
    /// The rig's chirp, with `--source chirp`.
    pub chirp: Option<ChirpSpec>,
}

impl Settings {
    /// Read `args` (without the program's name) and the files they name: the
    /// MQTT password file and, for `--source chirp`, the measurement
    /// configuration. A source that is a file or a pipe has to be there. The
    /// first problem found is the one refused. Prints nothing, binds nothing
    /// and starts nothing.
    pub fn from_args(args: Vec<String>) -> Result<Settings, Refused> {
        let config = match ServerConfig::from_args(args) {
            Ok(c) => c,
            Err(e) => {
                let refused = Refused::new(EXIT_CONFIG, "configuration refused", e.to_string());
                // AC-5 asks for "serves no audio and no control state" as an
                // observable and not as an absence, so the zone-tier refusal says
                // so positively. Nothing has been bound at this point: the audio
                // socket, the control socket and the zone state are all the
                // work of later phases.
                if matches!(e, ServerConfigError::NotATransport { .. }) {
                    return Err(refused.stopped(
                        "chorus-server: stopped reason=unknown-transport chunks_sent=0 \
                         zones_served=0",
                    ));
                }
                return Err(refused);
            }
        };

        // (goal 15) The MQTT publisher's settings, with the password read from
        // its file now: a file that cannot be read is a configuration refused
        // before anything is bound, and the password is in no argument and no
        // line this process prints.
        let mqtt_settings = match &config.mqtt.broker {
            None => None,
            Some(broker) => {
                let password = match config.mqtt.password_file.as_deref() {
                    None => None,
                    Some(path) => match mqtt::read_password(path) {
                        Ok(p) => Some(p),
                        Err(e) => {
                            return Err(Refused::new(
                                EXIT_CONFIG,
                                "configuration refused",
                                format!("--mqtt-password-file {}", e),
                            ));
                        }
                    },
                };
                let topics = match chorus_mqtt::topic::Topics::new(&config.mqtt.prefix) {
                    Ok(t) => t,
                    Err(e) => {
                        return Err(Refused::new(
                            EXIT_CONFIG,
                            "configuration refused",
                            format!("--mqtt-prefix {}", e),
                        ));
                    }
                };
                Some(mqtt::Settings {
                    broker: broker.clone(),
                    client_id: config.mqtt.client_id.clone(),
                    user: config.mqtt.user.clone(),
                    password,
                    topics,
                    keep_alive_s: config.mqtt.keepalive_s,
                })
            }
        };

        // The format is validated before anything is bound, and before a
        // single chunk exists, so an unsupported one can never be interpreted
        // under an assumption.
        let format = match StreamFormat::new(
            config.sample_rate_hz,
            config.channels,
            &config.sample_format,
        ) {
            Ok(f) => f,
            Err(e) => {
                return Err(
                    Refused::new(EXIT_CONFIG, "stream format refused", e.to_string())
                        .stopped("chorus-server: stopped reason=unsupported-format chunks_sent=0"),
                );
            }
        };
        if let Err(e) = format.frames_in(config.chunk_us) {
            return Err(
                Refused::new(EXIT_CONFIG, "chunk duration refused", e.to_string())
                    .stopped("chorus-server: stopped reason=unsupported-format chunks_sent=0"),
            );
        }
        // Protocol v2 announces every stream with an explicit channel map, and
        // carries every chunk inside one record, so a channel count with no layout
        // and a chunk too large for a record are refused here, by name, like a
        // format.
        let offer = match Offer::new(&format, config.chunk_us) {
            Ok(o) => o,
            Err(e) => {
                return Err(
                    Refused::new(EXIT_CONFIG, "stream format refused", e.to_string()).stopped(
                        format!(
                            "chorus-server: stopped reason={} chunks_sent=0",
                            match e {
                                OfferRefused::NoChannelMap { .. } => "no-channel-map",
                                OfferRefused::ChunkTooLarge { .. } =>
                                    "chunk-too-large-for-a-record",
                            }
                        ),
                    ),
                );
            }
        };

        // `--source chirp` is built in this phase, before a socket or a thread exists, from
        // the rig's committed values and through its amplitude ceiling. The chirp
        // leaves every endpoint through a real amplifier, so a level above the
        // ceiling, or a configuration that cannot be read, is refused before
        // anything could be played rather than discovered once it is.
        let chirp = if config.source == "chirp" {
            match source::rig_chirp(
                std::path::Path::new(&config.measure_config),
                config.chirp_amplitude,
            ) {
                Ok(chirp) => Some(chirp),
                Err(e) => {
                    return Err(Refused::new(EXIT_CONFIG, "the chirp source was refused", e)
                        .stopped("chorus-server: stopped reason=chirp-refused chunks_sent=0"));
                }
            }
        } else {
            None
        };

        // The stream opens its source late, with one stream only once a
        // speaker has connected, and a wrong name found then reads like a
        // fault of the speaker's. So the name is tried now.
        if let Err(e) = source::check(&config.source) {
            return Err(Refused::new(
                EXIT_SOURCE,
                "the PCM source could not be opened",
                format!("{}: {}", config.source, e),
            )
            .stopped("chorus-server: stopped reason=source-refused chunks_sent=0"));
        }

        Ok(Settings {
            config,
            mqtt: mqtt_settings,
            format,
            offer,
            chirp,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mqtt_password_is_read_and_is_in_no_refusal() {
        let path = std::env::temp_dir().join(format!(
            "chorus-startup-mqtt-password-{}",
            std::process::id()
        ));
        let file = path.display().to_string();
        let start = |more: &[&str]| {
            let args = [
                "--control-listen",
                "127.0.0.1:0",
                "--mqtt-broker",
                "127.0.0.1:1",
                "--mqtt-user",
                "house",
                "--mqtt-password-file",
                &file,
            ];
            Settings::from_args(args.iter().chain(more).map(|a| a.to_string()).collect())
        };

        std::fs::write(&path, "hunter2\n").unwrap();
        let accepted = start(&[]).expect("these settings are accepted");
        let password = accepted.mqtt.and_then(|m| m.password);
        assert_eq!(password.as_deref(), Some(b"hunter2".as_slice()));

        // Refused after the password was read, and because of the password.
        let after = start(&["--format", "pcm_s20le"]).err().expect("no format");
        std::fs::write(&path, "hunter2".repeat(10_000)).unwrap();
        let too_long = start(&[]).err().expect("too long a password");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(after.what, "stream format refused");
        assert!(too_long.detail.contains("70000 bytes"), "{too_long:?}");
        for refused in [after, too_long] {
            let said = format!("{refused:?}");
            assert!(!said.contains("hunter2"), "{said}");
        }
    }
}
