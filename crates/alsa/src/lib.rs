//! ALSA PCM playback and capture for the Linux client.
//!
//! This is the one place in the repository that touches an audio device. It is
//! deliberately small: open a playback device, hand it interleaved PCM, ask it
//! how far the frames it already holds are from the DAC, and notice when it
//! ran dry; or open a capture device (the line-in of the source role, and the
//! measurement harness), read interleaved PCM from it, ask how long ago the
//! next frame was digitized, and notice when it overran.
//!
//! # Why the library is loaded at run time rather than linked
//!
//! `docs/decisions/0002-repository-layout-and-ci.md` records that this
//! repository has zero external dependencies and no lockfile, and that landing
//! the first one is a decision-log entry rather than a quiet change. The
//! roadmap phase this crate belongs to names ALSA as the output path, so ALSA
//! itself is not a choice; the choice is how to reach it. Binding
//! `libasound.so.2` with `dlopen` at run time keeps the build exactly where it
//! was: no crate, no `-dev` package, no build script, and `cargo build` works
//! on a machine with no audio stack at all. The cost is that a missing or
//! unusable ALSA runtime is a start-up error rather than a link error, which
//! is the behaviour the client wants anyway.
//!
//! The reasoning is written up in
//! `docs/decisions/0008-alsa-binding-and-the-audio-sink.md`.
//!
//! # Who starts the card
//!
//! This crate does. `snd_pcm_set_params` leaves the start threshold at the
//! whole ring, so a card starts by itself only when a write fills the ring or a
//! read asks for all of it ("Start threshold",
//! <https://www.alsa-project.org/alsa-doc/alsa-lib/pcm.html>, read 2026-12-24).
//! The client does neither: it writes its start fill, about a third of the ring,
//! and after that only what the card has played, so a card nobody started was
//! never written to again and stayed silent for ever. So [`Pcm::write`] starts a
//! stream it leaves prepared, and a capture is started by whoever first asks it
//! for frames ([`Pcm::read`], [`Pcm::avail_frames`]). The rule is not tied to
//! opening, because an underrun or an overrun leaves the stream prepared again.
//!
//! # What is on the audio path
//!
//! Everything here. No function in this crate reads a settable wall clock; the
//! only clock it consults is the device's own frame counter, through
//! `snd_pcm_delay`.

#![warn(missing_docs)]
// Unsafe allowed crate-wide: this crate is the dlopen binding to libasound, and every function in it crosses that FFI boundary.
#![allow(unsafe_code)]

use std::ffi::{CStr, CString};
use std::fmt;
use std::os::raw::{c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::sync::OnceLock;

/// Soname this crate loads. Loading the versioned soname rather than the
/// `-dev` symlink is what lets a machine without ALSA headers still run the
/// client.
pub const LIBASOUND_SONAME: &str = "libasound.so.2";

/// `SND_PCM_STREAM_PLAYBACK`.
const STREAM_PLAYBACK: c_int = 0;

/// `SND_PCM_STREAM_CAPTURE`.
///
/// The measurement harness records two endpoint line outputs through one
/// interface, which is the one thing this crate is asked for that playback
/// alone cannot give. It reaches the device through the same `dlopen`ed
/// library and the same handful of entry points, so a machine with no audio
/// stack still builds and still starts; it simply refuses at the point the
/// device is opened.
const STREAM_CAPTURE: c_int = 1;

/// `SND_PCM_ACCESS_RW_INTERLEAVED`.
const ACCESS_RW_INTERLEAVED: c_int = 3;

/// `SND_PCM_STATE_PREPARED`: set up and holding what it was handed, and not
/// running until something starts it.
const STATE_PREPARED: c_int = 2;

/// `SND_PCM_STATE_XRUN`.
const STATE_XRUN: c_int = 4;

/// `SND_PCM_STATE_DISCONNECTED`.
const STATE_DISCONNECTED: c_int = 8;

/// `-EPIPE`, which is what ALSA returns for a playback underrun or a capture
/// overrun (`snd_pcm_readi`: "-EPIPE: an overrun occurred").
const NEG_EPIPE: c_int = -32;

/// `-ENODEV`, returned once a device has gone away under a running stream.
const NEG_ENODEV: c_int = -19;

/// `RTLD_NOW | RTLD_LOCAL`.
const RTLD_NOW: c_int = 2;

extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlerror() -> *mut c_char;
}

type SndPcmOpen = unsafe extern "C" fn(*mut *mut c_void, *const c_char, c_int, c_int) -> c_int;
type SndPcmClose = unsafe extern "C" fn(*mut c_void) -> c_int;
type SndPcmSetParams =
    unsafe extern "C" fn(*mut c_void, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int;
type SndPcmWritei = unsafe extern "C" fn(*mut c_void, *const c_void, c_ulong) -> c_long;
type SndPcmReadi = unsafe extern "C" fn(*mut c_void, *mut c_void, c_ulong) -> c_long;
type SndPcmDelay = unsafe extern "C" fn(*mut c_void, *mut c_long) -> c_int;
type SndPcmAvail = unsafe extern "C" fn(*mut c_void) -> c_long;
type SndPcmPrepare = unsafe extern "C" fn(*mut c_void) -> c_int;
type SndPcmStart = unsafe extern "C" fn(*mut c_void) -> c_int;
type SndPcmRecover = unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int;
type SndPcmDrain = unsafe extern "C" fn(*mut c_void) -> c_int;
type SndPcmState = unsafe extern "C" fn(*mut c_void) -> c_int;
type SndStrerror = unsafe extern "C" fn(c_int) -> *const c_char;

/// The handful of `libasound` entry points this client needs.
///
/// Only function pointers are kept. The `dlopen` handle is deliberately
/// dropped: the library stays mapped for the life of the process, which is
/// what the client wants, and not holding the handle keeps this type `Send`
/// and `Sync` without an unsafe promise.
struct Lib {
    open: SndPcmOpen,
    close: SndPcmClose,
    set_params: SndPcmSetParams,
    writei: SndPcmWritei,
    readi: SndPcmReadi,
    delay: SndPcmDelay,
    avail: SndPcmAvail,
    prepare: SndPcmPrepare,
    start: SndPcmStart,
    recover: SndPcmRecover,
    drain: SndPcmDrain,
    state: SndPcmState,
    strerror: SndStrerror,
}

/// Why an audio device could not be used.
///
/// Every variant names the device and enough of the reason that a run which
/// exits on one of these says what an operator has to change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlsaError {
    /// `libasound.so.2` is not present, or could not be loaded.
    RuntimeMissing {
        /// The soname that was looked for.
        soname: String,
        /// What the dynamic loader said.
        detail: String,
    },
    /// The library loaded and a symbol this client needs is not in it.
    SymbolMissing {
        /// The symbol that was looked for.
        symbol: String,
    },
    /// A `libasound` call failed.
    Call {
        /// Which call.
        call: &'static str,
        /// The device the call was about.
        device: String,
        /// The negative errno ALSA returned.
        code: c_int,
        /// `snd_strerror` of that code.
        detail: String,
    },
    /// A format this crate cannot ask ALSA for.
    UnsupportedFormat {
        /// The format's protocol name.
        format: String,
    },
    /// A device name that cannot be handed to a C API.
    DeviceNameNotRepresentable {
        /// The name that was configured.
        device: String,
    },
    /// The device went away under a running stream.
    Disconnected {
        /// The device that went away.
        device: String,
    },
}

impl fmt::Display for AlsaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AlsaError::RuntimeMissing { soname, detail } => write!(
                f,
                "the ALSA runtime {} could not be loaded: {}",
                soname, detail
            ),
            AlsaError::SymbolMissing { symbol } => write!(
                f,
                "the ALSA runtime does not export {}, which this client needs",
                symbol
            ),
            AlsaError::Call {
                call,
                device,
                code,
                detail,
            } => write!(
                f,
                "{} on audio device '{}' failed: {} (errno {})",
                call, device, detail, -code
            ),
            AlsaError::UnsupportedFormat { format } => {
                write!(f, "no ALSA format carries chorus format '{}'", format)
            }
            AlsaError::DeviceNameNotRepresentable { device } => write!(
                f,
                "audio device name '{}' cannot be passed to ALSA (embedded NUL)",
                device
            ),
            AlsaError::Disconnected { device } => {
                write!(f, "audio device '{}' disconnected", device)
            }
        }
    }
}

impl std::error::Error for AlsaError {}

/// The PCM layouts this sink can ask ALSA for.
///
/// The three values mirror `chorus_protocol::SampleFormat` without depending
/// on it: this crate stays a leaf so that the protocol library keeps its
/// `forbid(unsafe_code)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Signed 16-bit little-endian, `SND_PCM_FORMAT_S16_LE`.
    S16Le,
    /// Signed 24-bit little-endian packed in three bytes,
    /// `SND_PCM_FORMAT_S24_3LE`. The packed layout is the one
    /// `docs/protocol.md` defines, not ALSA's four-byte `S24_LE`.
    S24Packed3Le,
    /// 32-bit float little-endian, `SND_PCM_FORMAT_FLOAT_LE`.
    F32Le,
}

impl Format {
    /// The `snd_pcm_format_t` value for this layout.
    fn to_alsa(self) -> c_int {
        match self {
            Format::S16Le => 2,
            Format::S24Packed3Le => 32,
            Format::F32Le => 14,
        }
    }

    /// Bytes one sample of one channel occupies.
    pub fn bytes_per_sample(self) -> usize {
        match self {
            Format::S16Le => 2,
            Format::S24Packed3Le => 3,
            Format::F32Le => 4,
        }
    }

    /// The protocol name for this layout.
    pub fn name(self) -> &'static str {
        match self {
            Format::S16Le => "pcm_s16le",
            Format::S24Packed3Le => "pcm_s24le",
            Format::F32Le => "pcm_f32le",
        }
    }
}

fn last_dl_error() -> String {
    // SAFETY: dlerror takes no arguments and returns either null (checked)
    // or a NUL-terminated string owned by the loader, valid until the next
    // dl* call; it is copied into an owned String before this block ends.
    unsafe {
        let raw = dlerror();
        if raw.is_null() {
            "no detail from the dynamic loader".to_string()
        } else {
            CStr::from_ptr(raw).to_string_lossy().into_owned()
        }
    }
}

fn load_symbol(handle: *mut c_void, name: &str) -> Result<*mut c_void, AlsaError> {
    let c_name = CString::new(name).expect("symbol names in this crate are literals without NUL");
    // SAFETY: handle is the non-null result of dlopen (checked in load_lib)
    // and never dlclosed; c_name is NUL terminated and outlives the call.
    let sym = unsafe {
        let _ = dlerror();
        dlsym(handle, c_name.as_ptr())
    };
    if sym.is_null() {
        return Err(AlsaError::SymbolMissing {
            symbol: name.to_string(),
        });
    }
    Ok(sym)
}

fn load_lib() -> Result<Lib, AlsaError> {
    let soname = CString::new(LIBASOUND_SONAME).expect("the soname is a literal without NUL");
    // SAFETY: soname is a NUL-terminated CString that outlives the call;
    // dlerror is called first only to clear stale loader state.
    let handle = unsafe {
        let _ = dlerror();
        dlopen(soname.as_ptr(), RTLD_NOW)
    };
    if handle.is_null() {
        return Err(AlsaError::RuntimeMissing {
            soname: LIBASOUND_SONAME.to_string(),
            detail: last_dl_error(),
        });
    }

    // SAFETY: each pointer is non-null (load_symbol checks) and names the
    // libasound function it is looked up by; it is transmuted to the
    // signature `alsa/pcm.h` declares for that function. A wrong signature
    // here would be undefined behaviour, so each one is written out rather
    // than generated. The library is never dlclosed, so the pointers stay
    // valid for the life of the process.
    unsafe {
        Ok(Lib {
            open: std::mem::transmute::<*mut c_void, SndPcmOpen>(load_symbol(
                handle,
                "snd_pcm_open",
            )?),
            close: std::mem::transmute::<*mut c_void, SndPcmClose>(load_symbol(
                handle,
                "snd_pcm_close",
            )?),
            set_params: std::mem::transmute::<*mut c_void, SndPcmSetParams>(load_symbol(
                handle,
                "snd_pcm_set_params",
            )?),
            writei: std::mem::transmute::<*mut c_void, SndPcmWritei>(load_symbol(
                handle,
                "snd_pcm_writei",
            )?),
            readi: std::mem::transmute::<*mut c_void, SndPcmReadi>(load_symbol(
                handle,
                "snd_pcm_readi",
            )?),
            delay: std::mem::transmute::<*mut c_void, SndPcmDelay>(load_symbol(
                handle,
                "snd_pcm_delay",
            )?),
            avail: std::mem::transmute::<*mut c_void, SndPcmAvail>(load_symbol(
                handle,
                "snd_pcm_avail",
            )?),
            prepare: std::mem::transmute::<*mut c_void, SndPcmPrepare>(load_symbol(
                handle,
                "snd_pcm_prepare",
            )?),
            start: std::mem::transmute::<*mut c_void, SndPcmStart>(load_symbol(
                handle,
                "snd_pcm_start",
            )?),
            recover: std::mem::transmute::<*mut c_void, SndPcmRecover>(load_symbol(
                handle,
                "snd_pcm_recover",
            )?),
            drain: std::mem::transmute::<*mut c_void, SndPcmDrain>(load_symbol(
                handle,
                "snd_pcm_drain",
            )?),
            state: std::mem::transmute::<*mut c_void, SndPcmState>(load_symbol(
                handle,
                "snd_pcm_state",
            )?),
            strerror: std::mem::transmute::<*mut c_void, SndStrerror>(load_symbol(
                handle,
                "snd_strerror",
            )?),
        })
    }
}

fn lib() -> Result<&'static Lib, AlsaError> {
    static LIB: OnceLock<Result<Lib, AlsaError>> = OnceLock::new();
    match LIB.get_or_init(load_lib) {
        Ok(l) => Ok(l),
        Err(e) => Err(e.clone()),
    }
}

/// Whether the ALSA runtime this client needs is present and complete.
///
/// Separated from opening a device so a prerequisite check can tell "there is
/// no ALSA on this machine" from "this device does not exist", which are
/// different things to tell an operator.
pub fn runtime_available() -> Result<(), AlsaError> {
    lib().map(|_| ())
}

/// What the device reported when frames were handed to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteReport {
    /// Frames the device accepted.
    pub frames_written: u64,
    /// Whether the device signalled an underrun that this write recovered
    /// from.
    ///
    /// This is the device's own signal (`-EPIPE`, or a PCM state of
    /// `SND_PCM_STATE_XRUN`), never an inference from the reported delay,
    /// which `alsa` documents does not necessarily fall to zero on underrun.
    pub underran: bool,
}

/// What the device reported when frames were read from it (capture).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadReport {
    /// Frames the device delivered.
    pub frames_read: u64,
    /// Whether the device signalled an overrun that this read recovered from.
    ///
    /// The device's own signal: `snd_pcm_readi` returning `-EPIPE`, which
    /// alsa-lib documents as "an overrun occurred"
    /// (<https://www.alsa-project.org/alsa-doc/alsa-lib/group___p_c_m.html>,
    /// read 2026-09-30). Frames captured while the ring was full are lost, so
    /// a read that reports this has a hole before its first frame.
    pub overran: bool,
}

/// An open playback or capture device.
pub struct Pcm {
    /// The library `handle` belongs to: the one this process loaded, or in this
    /// crate's own tests a modelled card behind the same entry points.
    lib: &'static Lib,
    handle: *mut c_void,
    device: String,
    format: Format,
    channels: u16,
    rate_hz: u32,
    closed: bool,
}

// SAFETY: a Pcm owns its snd_pcm_t exclusively and ALSA does not tie a
// handle to the thread that opened it, so moving it to another thread is
// sound. Pcm is not Sync, so no two threads ever call into one handle at once.
unsafe impl Send for Pcm {}

impl Pcm {
    /// Open `device` for playback and configure it for this stream.
    ///
    /// `buffer_us` is the ring the device is asked for; the client sizes it
    /// above its own configured maximum so that the reported delay can reach
    /// that maximum without the ring being the thing that caps it.
    pub fn open(
        device: &str,
        format: Format,
        channels: u16,
        rate_hz: u32,
        buffer_us: u32,
    ) -> Result<Pcm, AlsaError> {
        Pcm::open_stream(
            lib()?,
            device,
            STREAM_PLAYBACK,
            format,
            channels,
            rate_hz,
            buffer_us,
        )
    }

    /// Open `device` for capture and configure it for this stream.
    ///
    /// Two users: the measurement harness (two endpoint line outputs arrive as
    /// the two channels of one interface) and the Linux client's line-in, the
    /// source role (goal 10, K65). Everything else about this crate is
    /// unchanged, including that the library is loaded at run time, so a
    /// machine with no audio stack still builds and still starts.
    pub fn open_capture(
        device: &str,
        format: Format,
        channels: u16,
        rate_hz: u32,
        buffer_us: u32,
    ) -> Result<Pcm, AlsaError> {
        Pcm::open_stream(
            lib()?,
            device,
            STREAM_CAPTURE,
            format,
            channels,
            rate_hz,
            buffer_us,
        )
    }

    fn open_stream(
        lib: &'static Lib,
        device: &str,
        stream: c_int,
        format: Format,
        channels: u16,
        rate_hz: u32,
        buffer_us: u32,
    ) -> Result<Pcm, AlsaError> {
        let c_device = CString::new(device).map_err(|_| AlsaError::DeviceNameNotRepresentable {
            device: device.to_string(),
        })?;

        let mut handle: *mut c_void = std::ptr::null_mut();
        // SAFETY: &mut handle is a live out-parameter and c_device is a
        // NUL-terminated CString that outlives the call; ALSA copies the name.
        let rc = unsafe { (lib.open)(&mut handle, c_device.as_ptr(), stream, 0) };
        if rc < 0 || handle.is_null() {
            return Err(Pcm::error(lib, "snd_pcm_open", device, rc));
        }

        let mut pcm = Pcm {
            lib,
            handle,
            device: device.to_string(),
            format,
            channels,
            rate_hz,
            closed: false,
        };

        // SAFETY: pcm.handle is the non-null snd_pcm_t the open above
        // returned (rc and null both checked); only integers are passed.
        let rc = unsafe {
            (lib.set_params)(
                pcm.handle,
                format.to_alsa(),
                ACCESS_RW_INTERLEAVED,
                c_uint::from(channels),
                rate_hz as c_uint,
                0,
                buffer_us as c_uint,
            )
        };
        if rc < 0 {
            let err = Pcm::error(lib, "snd_pcm_set_params", device, rc);
            pcm.close_inner();
            return Err(err);
        }

        // SAFETY: pcm.handle is the open, just-configured snd_pcm_t from above.
        let rc = unsafe { (lib.prepare)(pcm.handle) };
        if rc < 0 {
            let err = Pcm::error(lib, "snd_pcm_prepare", device, rc);
            pcm.close_inner();
            return Err(err);
        }

        Ok(pcm)
    }

    fn error(lib: &Lib, call: &'static str, device: &str, code: c_int) -> AlsaError {
        // SAFETY: snd_strerror takes any int and returns null (checked) or a
        // pointer to a static NUL-terminated string, copied before use ends.
        let detail = unsafe {
            let raw = (lib.strerror)(code);
            if raw.is_null() {
                String::from("no detail")
            } else {
                CStr::from_ptr(raw).to_string_lossy().into_owned()
            }
        };
        AlsaError::Call {
            call,
            device: device.to_string(),
            code,
            detail,
        }
    }

    /// Start the stream if it is prepared and nothing has started it.
    fn start_if_prepared(&mut self) -> Result<(), AlsaError> {
        let lib = self.lib;
        // SAFETY: handle is the non-null snd_pcm_t from a successful
        // snd_pcm_open (the only way a Pcm is built) and is closed only by
        // close_inner, after which no method runs;
        // &mut self makes these the only calls on it.
        let rc = unsafe {
            if (lib.state)(self.handle) != STATE_PREPARED {
                return Ok(());
            }
            (lib.start)(self.handle)
        };
        if rc == NEG_ENODEV {
            return Err(AlsaError::Disconnected {
                device: self.device.clone(),
            });
        }
        if rc < 0 {
            return Err(Pcm::error(lib, "snd_pcm_start", &self.device, rc));
        }
        Ok(())
    }

    /// The device name this stream was opened on.
    pub fn device(&self) -> &str {
        &self.device
    }

    /// Bytes one frame occupies on this stream.
    pub fn frame_len(&self) -> usize {
        self.channels as usize * self.format.bytes_per_sample()
    }

    /// Sample rate this stream was opened at.
    pub fn rate_hz(&self) -> u32 {
        self.rate_hz
    }

    /// Hand `pcm` to the device, blocking until every frame is accepted, and
    /// start the device if it is not running then: with all of `pcm` in its
    /// ring, rather than with the first piece of it.
    ///
    /// Recovers from an underrun and keeps going rather than failing the run:
    /// the count is what the client reports, and dropping the stream on the
    /// first underrun would make the counter unobservable.
    pub fn write(&mut self, pcm: &[u8]) -> Result<WriteReport, AlsaError> {
        let lib = self.lib;
        let frame_len = self.frame_len();
        debug_assert!(frame_len > 0);
        if !pcm.len().is_multiple_of(frame_len) {
            // The caller is the client's own playout loop, which only ever
            // hands whole frames; a partial frame here is a bug, not input.
            debug_assert!(false, "partial frame handed to the sink");
        }

        let mut offset = 0usize;
        let mut frames_written = 0u64;
        let mut underran = false;

        while offset < pcm.len() {
            let frames_left = ((pcm.len() - offset) / frame_len) as c_ulong;
            if frames_left == 0 {
                break;
            }
            // SAFETY: handle is the non-null snd_pcm_t from a successful
            // snd_pcm_open (the only way a Pcm is built) and is closed only by
            // close_inner, after which no method runs;
            // &mut self makes this the only call on it. frames_left *
            // frame_len <= pcm.len() - offset, so ALSA reads only inside the
            // borrowed slice, which outlives the call.
            let rc = unsafe {
                (lib.writei)(
                    self.handle,
                    pcm[offset..].as_ptr() as *const c_void,
                    frames_left,
                )
            };
            if rc >= 0 {
                let n = rc as usize;
                if n == 0 {
                    // No progress and no error: treat as a stalled device
                    // rather than spinning forever.
                    return Err(Pcm::error(lib, "snd_pcm_writei", &self.device, NEG_EPIPE));
                }
                offset += n * frame_len;
                frames_written += n as u64;
                continue;
            }

            let code = rc as c_int;
            if code == NEG_ENODEV {
                return Err(AlsaError::Disconnected {
                    device: self.device.clone(),
                });
            }
            if code == NEG_EPIPE {
                underran = true;
            }
            // SAFETY: self.handle is the open snd_pcm_t (see the writei call
            // above); only integers are passed. Silent recovery: the client
            // does the reporting.
            let recovered = unsafe { (lib.recover)(self.handle, code, 1) };
            if recovered < 0 {
                if recovered as c_int == NEG_ENODEV {
                    return Err(AlsaError::Disconnected {
                        device: self.device.clone(),
                    });
                }
                return Err(Pcm::error(lib, "snd_pcm_writei", &self.device, code));
            }
        }

        // An empty ring has nothing to start with.
        if frames_written > 0 {
            self.start_if_prepared()?;
        }
        Ok(WriteReport {
            frames_written,
            underran,
        })
    }

    /// Channels this stream was opened with.
    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// Fill `pcm` from a capture device, blocking until every frame arrives.
    /// A device that is not running yet is started first.
    ///
    /// Recovers from an overrun the same way the playback path recovers from
    /// an underrun, and reports whether it happened rather than swallowing it:
    /// a capture with a hole in it would put a step in the middle of a
    /// correlation window and read as a lag, and a line-in with a hole in it
    /// is a click every room playing it hears.
    pub fn read(&mut self, pcm: &mut [u8]) -> Result<ReadReport, AlsaError> {
        let lib = self.lib;
        let frame_len = self.frame_len();
        debug_assert!(frame_len > 0);

        let mut offset = 0usize;
        let mut frames_read = 0u64;
        let mut overran = false;

        while offset < pcm.len() {
            let frames_left = ((pcm.len() - offset) / frame_len) as c_ulong;
            if frames_left == 0 {
                break;
            }
            // Here and not once before the loop: recovering from an overrun,
            // below, leaves the stream prepared again.
            self.start_if_prepared()?;
            // SAFETY: handle is the non-null snd_pcm_t from a successful
            // snd_pcm_open (the only way a Pcm is built) and is closed only by
            // close_inner, after which no method runs;
            // &mut self makes this the only call on it. frames_left *
            // frame_len <= pcm.len() - offset, so ALSA writes only inside the
            // mutably borrowed slice, which outlives the call.
            let rc = unsafe {
                (lib.readi)(
                    self.handle,
                    pcm[offset..].as_mut_ptr() as *mut c_void,
                    frames_left,
                )
            };
            if rc >= 0 {
                let n = rc as usize;
                if n == 0 {
                    return Err(Pcm::error(lib, "snd_pcm_readi", &self.device, NEG_EPIPE));
                }
                offset += n * frame_len;
                frames_read += n as u64;
                continue;
            }

            let code = rc as c_int;
            if code == NEG_ENODEV {
                return Err(AlsaError::Disconnected {
                    device: self.device.clone(),
                });
            }
            if code == NEG_EPIPE {
                overran = true;
            }
            // SAFETY: self.handle is the open snd_pcm_t (see the readi call
            // above); only integers are passed.
            let recovered = unsafe { (lib.recover)(self.handle, code, 1) };
            if recovered < 0 {
                if recovered as c_int == NEG_ENODEV {
                    return Err(AlsaError::Disconnected {
                        device: self.device.clone(),
                    });
                }
                return Err(Pcm::error(lib, "snd_pcm_readi", &self.device, code));
            }
        }

        Ok(ReadReport {
            frames_read,
            overran,
        })
    }

    /// Frames a capture device holds ready to be read now: `snd_pcm_avail`,
    /// "a positive number of frames ready to be read (capture)" with the
    /// position synced to the hardware
    /// (<https://www.alsa-project.org/alsa-doc/alsa-lib/group___p_c_m.html>,
    /// read 2026-09-30). `None` while the device is in its overrun state
    /// (`-EPIPE`): the next read reports and recovers it.
    ///
    /// A device that is not running yet is started first: one that is waited
    /// on like this before it is read would otherwise hold no frames for ever.
    pub fn avail_frames(&mut self) -> Result<Option<i64>, AlsaError> {
        self.start_if_prepared()?;
        let lib = self.lib;
        // SAFETY: handle is the non-null snd_pcm_t from a successful
        // snd_pcm_open (the only way a Pcm is built) and is closed only by
        // close_inner, after which no method runs; only the handle is passed.
        let rc: c_long = unsafe { (lib.avail)(self.handle) };
        if rc < 0 {
            let code = rc as c_int;
            if code == NEG_ENODEV {
                return Err(AlsaError::Disconnected {
                    device: self.device.clone(),
                });
            }
            if code == NEG_EPIPE {
                return Ok(None);
            }
            return Err(Pcm::error(lib, "snd_pcm_avail", &self.device, code));
        }
        Ok(Some(rc as i64))
    }

    /// How long ago, in frames, the next frame a read returns was digitized.
    ///
    /// This is `snd_pcm_delay` on a capture stream, which alsa-lib defines as
    /// "the time that a frame that was digitized by the audio device takes
    /// until it can be read from the PCM stream shortly after this call
    /// returns. It is as such the overall latency from the initial ADC to the
    /// read call"
    /// (<https://www.alsa-project.org/alsa-doc/alsa-lib/group___p_c_m.html>,
    /// read 2026-09-30). Taken right after a read of `n` frames, the first of
    /// those frames was digitized `delay + n` frames before now, which is how
    /// the client stamps a captured chunk. `None` while the device is in its
    /// overrun state (`-EPIPE`): no distance is reported then, and the next
    /// read reports the overrun and recovers it.
    pub fn capture_delay_frames(&self) -> Result<Option<i64>, AlsaError> {
        let lib = self.lib;
        let mut frames: c_long = 0;
        // SAFETY: handle is the non-null snd_pcm_t from a successful
        // snd_pcm_open (the only way a Pcm is built) and is closed only by
        // close_inner, after which no method runs;
        // &mut frames is a live c_long out-parameter.
        let rc = unsafe { (lib.delay)(self.handle, &mut frames) };
        if rc < 0 {
            let code = rc as c_int;
            if code == NEG_ENODEV {
                return Err(AlsaError::Disconnected {
                    device: self.device.clone(),
                });
            }
            if code == NEG_EPIPE {
                return Ok(None);
            }
            return Err(Pcm::error(lib, "snd_pcm_delay", &self.device, code));
        }
        Ok(Some(frames as i64))
    }

    /// Frames the device still has to play before the next frame written
    /// becomes audible.
    ///
    /// This is `snd_pcm_delay`, which `alsa` defines as "the overall latency
    /// from the write call to the final DAC". It is not the time a write call
    /// takes to return, and it is never used to infer whether an underrun
    /// happened.
    pub fn delay_frames(&self) -> Result<i64, AlsaError> {
        let lib = self.lib;
        let mut frames: c_long = 0;
        // SAFETY: handle is the non-null snd_pcm_t from a successful
        // snd_pcm_open (the only way a Pcm is built) and is closed only by
        // close_inner, after which no method runs;
        // &mut frames is a live c_long out-parameter.
        let rc = unsafe { (lib.delay)(self.handle, &mut frames) };
        if rc < 0 {
            let code = rc as c_int;
            if code == NEG_ENODEV {
                return Err(AlsaError::Disconnected {
                    device: self.device.clone(),
                });
            }
            if code == NEG_EPIPE {
                // Underrun. The count comes from the write path, which is the
                // one that recovers; here we simply report an empty device.
                return Ok(0);
            }
            return Err(Pcm::error(lib, "snd_pcm_delay", &self.device, code));
        }
        Ok(frames as i64)
    }

    /// Whether the device is currently in the underrun state.
    ///
    /// The device's own signal, read straight from `snd_pcm_state`.
    pub fn in_xrun(&self) -> Result<bool, AlsaError> {
        let lib = self.lib;
        // SAFETY: handle is the non-null snd_pcm_t from a successful
        // snd_pcm_open (the only way a Pcm is built) and is closed only by
        // close_inner, after which no method runs;
        // only the handle is passed.
        let state = unsafe { (lib.state)(self.handle) };
        if state == STATE_DISCONNECTED {
            return Err(AlsaError::Disconnected {
                device: self.device.clone(),
            });
        }
        Ok(state == STATE_XRUN)
    }

    /// Play out everything the device already holds, then stop.
    pub fn drain(&mut self) -> Result<(), AlsaError> {
        let lib = self.lib;
        // SAFETY: handle is the non-null snd_pcm_t from a successful
        // snd_pcm_open (the only way a Pcm is built) and is closed only by
        // close_inner, after which no method runs;
        // &mut self makes this the only call on it.
        let rc = unsafe { (lib.drain)(self.handle) };
        if rc < 0 {
            return Err(Pcm::error(lib, "snd_pcm_drain", &self.device, rc as c_int));
        }
        Ok(())
    }

    fn close_inner(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        // SAFETY: the closed flag above makes this run at most once, on
        // the handle snd_pcm_open returned; nothing uses it afterwards
        // (close_inner runs from Drop, or on an open path that then
        // drops the Pcm).
        unsafe {
            (self.lib.close)(self.handle);
        }
    }
}

impl Drop for Pcm {
    fn drop(&mut self) {
        self.close_inner();
    }
}

impl fmt::Debug for Pcm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pcm")
            .field("device", &self.device)
            .field("format", &self.format)
            .field("channels", &self.channels)
            .field("rate_hz", &self.rate_hz)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_carry_their_protocol_names_and_widths() {
        assert_eq!(Format::S16Le.bytes_per_sample(), 2);
        assert_eq!(Format::S24Packed3Le.bytes_per_sample(), 3);
        assert_eq!(Format::F32Le.bytes_per_sample(), 4);
        assert_eq!(Format::S16Le.name(), "pcm_s16le");
        assert_eq!(Format::S24Packed3Le.name(), "pcm_s24le");
        assert_eq!(Format::F32Le.name(), "pcm_f32le");
    }

    #[test]
    fn the_packed_24_bit_format_is_the_three_byte_alsa_one() {
        // ALSA's S24_LE is 24 bits in a four byte container. docs/protocol.md
        // defines pcm_s24le as three packed bytes, which is S24_3LE.
        assert_eq!(Format::S24Packed3Le.to_alsa(), 32);
        assert_ne!(Format::S24Packed3Le.to_alsa(), 6);
    }

    #[test]
    fn a_device_name_with_a_nul_is_refused_rather_than_truncated() {
        let err = Pcm::open("nu\0ll", Format::S16Le, 2, 48_000, 100_000).unwrap_err();
        match err {
            AlsaError::DeviceNameNotRepresentable { device } => assert_eq!(device, "nu\0ll"),
            // On a machine with no ALSA runtime at all the load fails first,
            // which is also a refusal rather than a truncation.
            AlsaError::RuntimeMissing { .. } => {}
            other => panic!("unexpected error {:?}", other),
        }
    }

    #[test]
    fn a_capture_device_that_is_not_there_is_a_refusal_and_never_a_silent_success() {
        // The whole point of the capture path for the measurement harness: on
        // a machine with no capture device, opening one fails and says so. It
        // never hands back a handle that would read silence.
        let err = Pcm::open_capture(
            "chorus-no-such-capture-device",
            Format::S16Le,
            2,
            96_000,
            100_000,
        )
        .unwrap_err();
        match err {
            AlsaError::Call { call, device, .. } => {
                assert_eq!(call, "snd_pcm_open");
                assert_eq!(device, "chorus-no-such-capture-device");
            }
            AlsaError::RuntimeMissing { .. } => {}
            other => panic!("unexpected error {:?}", other),
        }
    }

    // The start of a stream. `snd_pcm_set_params` leaves the start threshold at
    // the whole ring, which no write or read of the client's ever reaches, so a
    // card opened and never started plays nothing and records nothing, for ever.

    /// `SND_PCM_STATE_RUNNING`.
    const STATE_RUNNING: c_int = 3;

    /// `-EIO`, a refusal this crate knows nothing special about.
    const NEG_EIO: c_int = -5;

    /// The client's start fill (120 ms) and one chunk (20 ms), at 48 kHz.
    const FILL: u64 = 5_760;
    const CHUNK: u64 = 960;

    /// A modelled sound card behind the entry points of the real library, so that
    /// what this crate does between the calls is tested where there is no card.
    ///
    /// It starts by itself only as `snd_pcm_set_params` leaves a real one: when a
    /// write fills the ring, or a read asks for all of it. Time passes only in
    /// [`Card::pass`]. It is evidence about the calls this crate makes, and none
    /// about a real card or about timing.
    struct Card {
        capture: bool,
        ring: u64,
        state: c_int,
        /// Frames in the ring, waiting for the DAC or for a read.
        held: u64,
        /// What the ring held at each `snd_pcm_start` that was granted.
        started_with: Vec<u64>,
        /// What `snd_pcm_start` answers while it refuses; 0 grants it.
        refusal: c_int,
    }

    impl Card {
        /// As much time as the card takes to play, or to record, `frames`.
        fn pass(&mut self, frames: u64) {
            if self.state != STATE_RUNNING {
                return;
            }
            if self.capture {
                self.held += frames;
            } else {
                self.held = self.held.saturating_sub(frames);
            }
            if self.held == 0 || self.held > self.ring {
                self.state = STATE_XRUN;
            }
        }
    }

    /// The card behind a handle that [`CARD`]'s `open` gave out and that is not
    /// closed yet.
    unsafe fn card<'a>(handle: *mut c_void) -> &'a mut Card {
        &mut *handle.cast::<Card>()
    }

    unsafe extern "C" fn card_open(
        handle: *mut *mut c_void,
        _device: *const c_char,
        stream: c_int,
        _mode: c_int,
    ) -> c_int {
        let card = Card {
            capture: stream == STREAM_CAPTURE,
            ring: 0,
            state: 0,
            held: 0,
            started_with: Vec::new(),
            refusal: 0,
        };
        *handle = Box::into_raw(Box::new(card)).cast();
        0
    }

    unsafe extern "C" fn card_close(handle: *mut c_void) -> c_int {
        drop(Box::from_raw(handle.cast::<Card>()));
        0
    }

    unsafe extern "C" fn card_set_params(
        handle: *mut c_void,
        _format: c_int,
        _access: c_int,
        _channels: c_uint,
        rate_hz: c_uint,
        _resample: c_int,
        latency_us: c_uint,
    ) -> c_int {
        card(handle).ring = u64::from(rate_hz) * u64::from(latency_us) / 1_000_000;
        0
    }

    unsafe extern "C" fn card_prepare(handle: *mut c_void) -> c_int {
        let card = card(handle);
        card.state = STATE_PREPARED;
        card.held = 0;
        0
    }

    unsafe extern "C" fn card_writei(
        handle: *mut c_void,
        _pcm: *const c_void,
        frames: c_ulong,
    ) -> c_long {
        let card = card(handle);
        if card.state == STATE_XRUN {
            return c_long::from(NEG_EPIPE);
        }
        card.held = (card.held + frames).min(card.ring);
        if card.held == card.ring {
            card.state = STATE_RUNNING;
        }
        frames as c_long
    }

    unsafe extern "C" fn card_readi(
        handle: *mut c_void,
        _pcm: *mut c_void,
        frames: c_ulong,
    ) -> c_long {
        let card = card(handle);
        if card.state == STATE_XRUN {
            return c_long::from(NEG_EPIPE);
        }
        if card.state == STATE_PREPARED && frames < card.ring {
            // A real card is waited for here, and never comes: a test has to end.
            return c_long::from(NEG_EIO);
        }
        card.state = STATE_RUNNING;
        card.held = card.held.saturating_sub(frames);
        frames as c_long
    }

    unsafe extern "C" fn card_delay(handle: *mut c_void, frames: *mut c_long) -> c_int {
        *frames = card(handle).held as c_long;
        0
    }

    unsafe extern "C" fn card_avail(handle: *mut c_void) -> c_long {
        match card(handle) {
            card if card.state == STATE_XRUN => c_long::from(NEG_EPIPE),
            card => card.held as c_long,
        }
    }

    unsafe extern "C" fn card_start(handle: *mut c_void) -> c_int {
        let card = card(handle);
        if card.refusal != 0 {
            return card.refusal;
        }
        card.started_with.push(card.held);
        card.state = STATE_RUNNING;
        0
    }

    unsafe extern "C" fn card_recover(handle: *mut c_void, code: c_int, _silent: c_int) -> c_int {
        if code == NEG_EPIPE {
            card_prepare(handle)
        } else {
            code
        }
    }

    unsafe extern "C" fn card_drain(_handle: *mut c_void) -> c_int {
        0
    }

    unsafe extern "C" fn card_state(handle: *mut c_void) -> c_int {
        card(handle).state
    }

    unsafe extern "C" fn card_strerror(_code: c_int) -> *const c_char {
        c"modelled".as_ptr()
    }

    static CARD: Lib = Lib {
        open: card_open,
        close: card_close,
        set_params: card_set_params,
        writei: card_writei,
        readi: card_readi,
        delay: card_delay,
        avail: card_avail,
        prepare: card_prepare,
        start: card_start,
        recover: card_recover,
        drain: card_drain,
        state: card_state,
        strerror: card_strerror,
    };

    fn open_card(stream: c_int, buffer_us: u32) -> Pcm {
        Pcm::open_stream(
            &CARD,
            "modelled",
            stream,
            Format::S16Le,
            2,
            48_000,
            buffer_us,
        )
        .expect("the modelled card opens")
    }

    /// The modelled card of a stream [`open_card`] opened.
    fn behind(pcm: &mut Pcm) -> &mut Card {
        // SAFETY: open_card is the one place that opens through CARD, and only
        // its streams are handed here; the exclusive borrow of the Pcm is the
        // only way to its handle while the card is borrowed.
        unsafe { card(pcm.handle) }
    }

    fn play(pcm: &mut Pcm, frames: u64) -> Result<WriteReport, AlsaError> {
        pcm.write(&vec![0u8; frames as usize * pcm.frame_len()])
    }

    fn record(pcm: &mut Pcm, frames: u64) -> Result<ReadReport, AlsaError> {
        pcm.read(&mut vec![0u8; frames as usize * pcm.frame_len()])
    }

    #[test]
    fn the_first_write_starts_the_card_with_all_of_it_in_the_ring() {
        let mut pcm = open_card(STREAM_PLAYBACK, 357_500);
        assert!(
            behind(&mut pcm).ring > FILL,
            "the fill does not fill the ring"
        );

        // A write of nothing has nothing to start with.
        assert_eq!(pcm.write(&[]).unwrap().frames_written, 0);
        assert_eq!(behind(&mut pcm).state, STATE_PREPARED);

        assert!(!play(&mut pcm, FILL).unwrap().underran);
        assert_eq!(behind(&mut pcm).state, STATE_RUNNING);

        // What the client does from here on: a chunk whenever the delay has room
        // for it. On a card that never started the delay stands still, so nothing
        // more is ever written.
        let mut written = 0;
        for _ in 0..50 {
            behind(&mut pcm).pass(CHUNK);
            while pcm.delay_frames().unwrap() as u64 + CHUNK <= FILL {
                written += play(&mut pcm, CHUNK).unwrap().frames_written;
            }
        }
        assert_eq!(written, 50 * CHUNK);
        assert_eq!(behind(&mut pcm).started_with, [FILL], "started once");
    }

    #[test]
    fn the_write_that_recovers_an_underrun_starts_the_card_again() {
        let mut pcm = open_card(STREAM_PLAYBACK, 357_500);
        play(&mut pcm, FILL).unwrap();
        behind(&mut pcm).pass(FILL);
        assert!(pcm.in_xrun().unwrap());

        assert!(play(&mut pcm, CHUNK).unwrap().underran);
        assert!(!play(&mut pcm, CHUNK).unwrap().underran);
        let card = behind(&mut pcm);
        assert_eq!(card.state, STATE_RUNNING);
        assert_eq!(card.started_with, [FILL, CHUNK]);
    }

    #[test]
    fn a_capture_starts_when_it_is_read_and_again_after_an_overrun() {
        // A line-in: a ring of 200 ms, read 20 ms at a time.
        let mut pcm = open_card(STREAM_CAPTURE, 200_000);
        assert!(!record(&mut pcm, CHUNK).unwrap().overran);
        assert_eq!(behind(&mut pcm).state, STATE_RUNNING);

        behind(&mut pcm).pass(10_000);
        assert!(record(&mut pcm, CHUNK).unwrap().overran);
        assert_eq!(behind(&mut pcm).state, STATE_RUNNING);
        assert_eq!(behind(&mut pcm).started_with.len(), 2);
    }

    #[test]
    fn a_capture_starts_when_it_is_asked_what_it_holds() {
        // A TV input: a ring of 20 ms, read only once a period of 5 ms is there.
        let mut pcm = open_card(STREAM_CAPTURE, 20_000);
        assert_eq!(pcm.avail_frames().unwrap(), Some(0));
        behind(&mut pcm).pass(240);
        assert_eq!(pcm.avail_frames().unwrap(), Some(240));

        // Overrun: the next read says so and recovers, as ever.
        behind(&mut pcm).pass(10_000);
        assert_eq!(pcm.avail_frames().unwrap(), None);
        assert!(record(&mut pcm, 240).unwrap().overran);
        behind(&mut pcm).pass(240);
        assert_eq!(pcm.avail_frames().unwrap(), Some(240));
    }

    #[test]
    fn a_card_that_will_not_start_is_an_error_by_name_and_is_asked_again() {
        let mut pcm = open_card(STREAM_PLAYBACK, 357_500);
        behind(&mut pcm).refusal = NEG_EIO;
        let refused = play(&mut pcm, FILL).unwrap_err();
        assert!(
            matches!(
                refused,
                AlsaError::Call {
                    call: "snd_pcm_start",
                    code: NEG_EIO,
                    ..
                }
            ),
            "{:?}",
            refused
        );
        behind(&mut pcm).refusal = NEG_ENODEV;
        let gone = play(&mut pcm, CHUNK).unwrap_err();
        assert!(matches!(gone, AlsaError::Disconnected { .. }), "{:?}", gone);

        // A TV input goes on asking, so a receiver that starts late is heard.
        let mut pcm = open_card(STREAM_CAPTURE, 20_000);
        behind(&mut pcm).refusal = NEG_EIO;
        pcm.avail_frames().unwrap_err();
        behind(&mut pcm).refusal = 0;
        pcm.avail_frames().unwrap();
        assert_eq!(behind(&mut pcm).state, STATE_RUNNING);
    }

    #[test]
    fn the_installed_library_runs_after_a_write_after_a_recovery_and_for_a_capture() {
        // The library itself, on its `null` device, which needs no card. Where
        // none is installed the modelled card above stands alone.
        let mut pcm = match Pcm::open("null", Format::S16Le, 2, 48_000, 357_500) {
            Ok(pcm) => pcm,
            Err(AlsaError::RuntimeMissing { .. }) => return,
            Err(e) => panic!("{}", e),
        };
        let state = |pcm: &Pcm| {
            // SAFETY: the handle is open for as long as the Pcm it is read from.
            unsafe { (pcm.lib.state)(pcm.handle) }
        };
        play(&mut pcm, FILL).unwrap();
        assert_eq!(state(&pcm), STATE_RUNNING);

        // SAFETY: the handle is open; this is what `write` calls on an underrun.
        let recovered = unsafe { (pcm.lib.recover)(pcm.handle, NEG_EPIPE, 1) };
        assert_eq!((recovered, state(&pcm)), (0, STATE_PREPARED));
        play(&mut pcm, CHUNK).unwrap();
        assert_eq!(state(&pcm), STATE_RUNNING);

        let mut line_in = Pcm::open_capture("null", Format::S16Le, 2, 48_000, 200_000).unwrap();
        record(&mut line_in, CHUNK).unwrap();
        assert_eq!(state(&line_in), STATE_RUNNING);
        let mut tv = Pcm::open_capture("null", Format::S16Le, 2, 48_000, 20_000).unwrap();
        tv.avail_frames().unwrap();
        assert_eq!(state(&tv), STATE_RUNNING);
    }
}
