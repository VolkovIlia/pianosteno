//! ALSA sequencer access through `libasound.so.2` loaded at runtime.
//!
//! Fedora does not install `alsa-lib-devel` by default, but the runtime library
//! and `/dev/snd/seq` are present. Using `dlopen` keeps the workspace buildable
//! without root or a global header install, and still gives VMPK/FP-10 a real
//! ALSA sequencer path. This is not a virtual audio synth and does not echo
//! events back to the instrument.

#![cfg(target_os = "linux")]

use crate::queue::{EventSender, TransportEvent};
use pianosteno_model::{
    Error, Micros, MidiMessage, Pitch, Result, Sequence, SourceCaps, SourceId, SourceIdRef,
    Velocity,
};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

const SND_SEQ_OPEN_INPUT: c_int = 2;
const SND_SEQ_NONBLOCK: c_int = 0x0001;

const SND_SEQ_PORT_CAP_READ: u32 = 1 << 0;
const SND_SEQ_PORT_CAP_SUBS_READ: u32 = 1 << 5;
const SND_SEQ_PORT_CAP_WRITE: u32 = 1 << 1;
const SND_SEQ_PORT_CAP_SUBS_WRITE: u32 = 1 << 6;
const SND_SEQ_PORT_TYPE_MIDI_GENERIC: u32 = 1 << 1;
const SND_SEQ_PORT_TYPE_HARDWARE: u32 = 1 << 16;
const SND_SEQ_PORT_TYPE_APPLICATION: u32 = 1 << 20;

const SND_SEQ_EVENT_NOTEON: u8 = 6;
const SND_SEQ_EVENT_NOTEOFF: u8 = 7;
const SND_SEQ_EVENT_KEYPRESS: u8 = 8;
const SND_SEQ_EVENT_CONTROLLER: u8 = 10;
const SND_SEQ_EVENT_PGMCHANGE: u8 = 11;
const SND_SEQ_EVENT_CHANPRESS: u8 = 12;
const SND_SEQ_EVENT_PITCHBEND: u8 = 13;
const SND_SEQ_EVENT_CLIENT_START: u8 = 62;
const SND_SEQ_EVENT_CLIENT_EXIT: u8 = 63;
const SND_SEQ_EVENT_PORT_START: u8 = 64;
const SND_SEQ_EVENT_PORT_EXIT: u8 = 65;

/// Exact C layout on Linux x86_64: 28 bytes.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SeqEvent {
    pub type_: u8,
    pub flags: u8,
    pub tag: u8,
    pub queue: u8,
    pub time_sec: u32,
    pub time_nsec: u32,
    pub source_client: u8,
    pub source_port: u8,
    pub dest_client: u8,
    pub dest_port: u8,
    pub data: [u8; 12],
}

const _: () = assert!(std::mem::size_of::<SeqEvent>() == 28);

type FnSeqOpen = unsafe extern "C" fn(*mut *mut c_void, *const c_char, c_int, c_int) -> c_int;
type FnSeqSetName = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
type FnSeqClientId = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnSeqCreatePort = unsafe extern "C" fn(*mut c_void, *const c_char, u32, u32) -> c_int;
type FnSeqDeletePort = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type FnSeqConnectFrom = unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int) -> c_int;
type FnSeqClose = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnSeqInput = unsafe extern "C" fn(*mut c_void, *mut *mut SeqEvent) -> c_int;
type FnSeqFreeEvent = unsafe extern "C" fn(*mut SeqEvent) -> c_int;
type FnMalloc = unsafe extern "C" fn(*mut *mut c_void) -> c_int;
type FnFree = unsafe extern "C" fn(*mut c_void);
type FnSetInt = unsafe extern "C" fn(*mut c_void, c_int);
type FnGetInt = unsafe extern "C" fn(*const c_void) -> c_int;
type FnGetU32 = unsafe extern "C" fn(*const c_void) -> u32;
type FnGetName = unsafe extern "C" fn(*mut c_void) -> *const c_char;
type FnQueryNext = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
type FnStrError = unsafe extern "C" fn(c_int) -> *const c_char;

struct AlsaLib {
    handle: *mut c_void,
    seq_open: FnSeqOpen,
    set_client_name: FnSeqSetName,
    client_id: FnSeqClientId,
    create_port: FnSeqCreatePort,
    delete_port: FnSeqDeletePort,
    connect_from: FnSeqConnectFrom,
    close: FnSeqClose,
    event_input: FnSeqInput,
    free_event: FnSeqFreeEvent,
    client_info_malloc: FnMalloc,
    client_info_free: FnFree,
    client_info_set_client: FnSetInt,
    client_info_get_client: FnGetInt,
    client_info_get_name: FnGetName,
    query_next_client: FnQueryNext,
    port_info_malloc: FnMalloc,
    port_info_free: FnFree,
    port_info_set_client: FnSetInt,
    port_info_set_port: FnSetInt,
    port_info_get_port: FnGetInt,
    port_info_get_name: FnGetName,
    port_info_get_capability: FnGetU32,
    port_info_get_type: FnGetU32,
    query_next_port: FnQueryNext,
    strerror: FnStrError,
}

impl AlsaLib {
    fn load() -> Result<Self> {
        unsafe {
            let name = CString::new("libasound.so.2").unwrap();
            let handle = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if handle.is_null() {
                return Err(Error::Unsupported(format!(
                    "libasound.so.2 not loadable: {}",
                    dlerror_string()
                )));
            }
            macro_rules! sym {
                ($name:literal, $ty:ty) => {{
                    let n = CString::new($name).unwrap();
                    let p = libc::dlsym(handle, n.as_ptr());
                    if p.is_null() {
                        libc::dlclose(handle);
                        return Err(Error::Unsupported(format!(
                            "libasound symbol {} missing",
                            $name
                        )));
                    }
                    std::mem::transmute_copy::<*mut c_void, $ty>(&p)
                }};
            }
            Ok(AlsaLib {
                handle,
                seq_open: sym!("snd_seq_open", FnSeqOpen),
                set_client_name: sym!("snd_seq_set_client_name", FnSeqSetName),
                client_id: sym!("snd_seq_client_id", FnSeqClientId),
                create_port: sym!("snd_seq_create_simple_port", FnSeqCreatePort),
                delete_port: sym!("snd_seq_delete_simple_port", FnSeqDeletePort),
                connect_from: sym!("snd_seq_connect_from", FnSeqConnectFrom),
                close: sym!("snd_seq_close", FnSeqClose),
                event_input: sym!("snd_seq_event_input", FnSeqInput),
                free_event: sym!("snd_seq_free_event", FnSeqFreeEvent),
                client_info_malloc: sym!("snd_seq_client_info_malloc", FnMalloc),
                client_info_free: sym!("snd_seq_client_info_free", FnFree),
                client_info_set_client: sym!("snd_seq_client_info_set_client", FnSetInt),
                client_info_get_client: sym!("snd_seq_client_info_get_client", FnGetInt),
                client_info_get_name: sym!("snd_seq_client_info_get_name", FnGetName),
                query_next_client: sym!("snd_seq_query_next_client", FnQueryNext),
                port_info_malloc: sym!("snd_seq_port_info_malloc", FnMalloc),
                port_info_free: sym!("snd_seq_port_info_free", FnFree),
                port_info_set_client: sym!("snd_seq_port_info_set_client", FnSetInt),
                port_info_set_port: sym!("snd_seq_port_info_set_port", FnSetInt),
                port_info_get_port: sym!("snd_seq_port_info_get_port", FnGetInt),
                port_info_get_name: sym!("snd_seq_port_info_get_name", FnGetName),
                port_info_get_capability: sym!("snd_seq_port_info_get_capability", FnGetU32),
                port_info_get_type: sym!("snd_seq_port_info_get_type", FnGetU32),
                query_next_port: sym!("snd_seq_query_next_port", FnQueryNext),
                strerror: sym!("snd_strerror", FnStrError),
            })
        }
    }

    fn error(&self, rc: c_int) -> String {
        unsafe {
            let p = (self.strerror)(rc);
            if p.is_null() {
                format!("ALSA error {rc}")
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }
}

impl Drop for AlsaLib {
    fn drop(&mut self) {
        unsafe {
            libc::dlclose(self.handle);
        }
    }
}

unsafe fn dlerror_string() -> String {
    let p = libc::dlerror();
    if p.is_null() {
        "unknown dlopen error".into()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AlsaPort {
    pub client: u8,
    pub port: u8,
    pub client_name: String,
    pub port_name: String,
    pub capability: u32,
    pub port_type: u32,
}

impl AlsaPort {
    pub fn is_readable(&self) -> bool {
        self.capability & (SND_SEQ_PORT_CAP_READ | SND_SEQ_PORT_CAP_SUBS_READ) != 0
    }
    pub fn is_hardware(&self) -> bool {
        self.port_type & SND_SEQ_PORT_TYPE_HARDWARE != 0
    }
    pub fn is_midi(&self) -> bool {
        self.port_type & SND_SEQ_PORT_TYPE_MIDI_GENERIC != 0
    }
    pub fn address(&self) -> String {
        format!("{}:{}", self.client, self.port)
    }
}

/// Enumerate ALSA sequencer clients and ports. No root and no fixed IDs.
pub fn list_ports() -> Result<Vec<AlsaPort>> {
    let lib = AlsaLib::load()?;
    unsafe {
        let mut seq: *mut c_void = std::ptr::null_mut();
        let name = CString::new("default").unwrap();
        let rc = (lib.seq_open)(
            &mut seq,
            name.as_ptr(),
            SND_SEQ_OPEN_INPUT,
            SND_SEQ_NONBLOCK,
        );
        if rc < 0 {
            return Err(Error::Midi(format!("snd_seq_open: {}", lib.error(rc))));
        }
        let out = list_ports_on(&lib, seq);
        (lib.close)(seq);
        out
    }
}

unsafe fn list_ports_on(lib: &AlsaLib, seq: *mut c_void) -> Result<Vec<AlsaPort>> {
    let mut cinfo: *mut c_void = std::ptr::null_mut();
    if (lib.client_info_malloc)(&mut cinfo) < 0 {
        return Err(Error::Midi("client_info_malloc failed".into()));
    }
    let mut pinfo: *mut c_void = std::ptr::null_mut();
    if (lib.port_info_malloc)(&mut pinfo) < 0 {
        (lib.client_info_free)(cinfo);
        return Err(Error::Midi("port_info_malloc failed".into()));
    }
    let mut out = Vec::new();
    (lib.client_info_set_client)(cinfo, -1);
    while (lib.query_next_client)(seq, cinfo) >= 0 {
        let client = (lib.client_info_get_client)(cinfo);
        let cname = cstr((lib.client_info_get_name)(cinfo));
        (lib.port_info_set_client)(pinfo, client);
        (lib.port_info_set_port)(pinfo, -1);
        while (lib.query_next_port)(seq, pinfo) >= 0 {
            let port = (lib.port_info_get_port)(pinfo);
            let pname = cstr((lib.port_info_get_name)(pinfo));
            let cap = (lib.port_info_get_capability)(pinfo);
            let ty = (lib.port_info_get_type)(pinfo);
            if client < 0 || port < 0 || client > 255 || port > 255 {
                continue;
            }
            if ty & SND_SEQ_PORT_TYPE_MIDI_GENERIC == 0 {
                continue;
            }
            out.push(AlsaPort {
                client: client as u8,
                port: port as u8,
                client_name: cname.clone(),
                port_name: pname,
                capability: cap,
                port_type: ty,
            });
        }
    }
    (lib.client_info_free)(cinfo);
    (lib.port_info_free)(pinfo);
    out.sort_by_key(|p| (p.client, p.port));
    Ok(out)
}

unsafe fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

/// A live ALSA input session. `target = None` creates our own virtual port that
/// VMPK or another app can connect to.
pub struct AlsaSession {
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
    id: SourceId,
    caps: SourceCaps,
}

impl AlsaSession {
    pub fn id(&self) -> &SourceId {
        &self.id
    }
    pub fn caps(&self) -> SourceCaps {
        self.caps
    }
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for AlsaSession {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Open an input. `target=Some((client,port))` subscribes to that source;
/// `target=None` creates a virtual ALSA input port for VMPK to connect to.
pub fn open_input(
    target: Option<(u8, u8)>,
    sink: EventSender,
    origin_us: u64,
) -> Result<AlsaSession> {
    // Validate library and target before spawning so the caller gets a
    // synchronous error.
    let probe = AlsaLib::load()?;
    drop(probe);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    let id = SourceId::new(match target {
        Some((c, p)) => format!("alsa:{c}:{p}"),
        None => "alsa:virtual".into(),
    });
    let caps = if target.is_some() {
        SourceCaps::hardware()
    } else {
        SourceCaps::virtual_port()
    };
    let thread_id = id.clone();
    let join = std::thread::Builder::new()
        .name("pianosteno-alsa".into())
        .spawn(move || {
            if let Err(e) = run_input(target, sink, stop_thread, origin_us, &thread_id) {
                eprintln!("ALSA input stopped: {e}");
            }
        })
        .map_err(|e| Error::Midi(format!("spawn ALSA thread: {e}")))?;
    Ok(AlsaSession {
        stop,
        join: Some(join),
        id,
        caps,
    })
}

fn run_input(
    target: Option<(u8, u8)>,
    sink: EventSender,
    stop: Arc<AtomicBool>,
    _origin_us: u64,
    id: &SourceId,
) -> Result<()> {
    let lib = AlsaLib::load()?;
    unsafe {
        let mut seq: *mut c_void = std::ptr::null_mut();
        let name = CString::new("default").unwrap();
        let rc = (lib.seq_open)(
            &mut seq,
            name.as_ptr(),
            SND_SEQ_OPEN_INPUT,
            SND_SEQ_NONBLOCK,
        );
        if rc < 0 {
            return Err(Error::Midi(format!("snd_seq_open: {}", lib.error(rc))));
        }
        let cname = CString::new("PianoSteno").unwrap();
        let _ = (lib.set_client_name)(seq, cname.as_ptr());
        let pname = CString::new("PianoSteno input").unwrap();
        let port = (lib.create_port)(
            seq,
            pname.as_ptr(),
            SND_SEQ_PORT_CAP_WRITE | SND_SEQ_PORT_CAP_SUBS_WRITE,
            SND_SEQ_PORT_TYPE_MIDI_GENERIC | SND_SEQ_PORT_TYPE_APPLICATION,
        );
        if port < 0 {
            let e = lib.error(port);
            (lib.close)(seq);
            return Err(Error::Midi(format!("create input port: {e}")));
        }
        if let Some((c, p)) = target {
            let rc = (lib.connect_from)(seq, port, c as c_int, p as c_int);
            if rc < 0 {
                let e = lib.error(rc);
                (lib.delete_port)(seq, port);
                (lib.close)(seq);
                return Err(Error::Midi(format!(
                    "connect from {c}:{p}: {e} (is the source port active?)"
                )));
            }
        }
        let client_id = (lib.client_id)(seq);
        let source_ref = SourceIdRef(0);
        let start = Instant::now();
        let mut seqno = 0u64;
        while !stop.load(Ordering::Relaxed) {
            let mut ev: *mut SeqEvent = std::ptr::null_mut();
            let rc = (lib.event_input)(seq, &mut ev);
            if rc >= 0 {
                if !ev.is_null() {
                    let t = if (*ev).flags & 1 != 0 {
                        Micros((*ev).time_sec as u64 * 1_000_000 + (*ev).time_nsec as u64 / 1000)
                    } else {
                        Micros(start.elapsed().as_micros() as u64)
                    };
                    if let Some(msg) = convert_event(&*ev) {
                        if sink
                            .try_push(TransportEvent {
                                t_us: t,
                                seq: Sequence(seqno),
                                source: source_ref,
                                message: msg,
                            })
                            .is_err()
                        {
                            // Overflow is latched by the queue; keep draining
                            // physical events but do not fabricate text.
                        }
                        seqno += 1;
                    }
                    (lib.free_event)(ev);
                }
            } else if rc == -libc::EAGAIN {
                std::thread::sleep(std::time::Duration::from_micros(500));
            } else {
                let e = lib.error(rc);
                (lib.delete_port)(seq, port);
                (lib.close)(seq);
                return Err(Error::Midi(format!(
                    "ALSA input error: {e} (client {client_id}, {id})"
                )));
            }
        }
        (lib.delete_port)(seq, port);
        (lib.close)(seq);
    }
    Ok(())
}

fn convert_event(ev: &SeqEvent) -> Option<MidiMessage> {
    let ch = ev.data[0];
    if ch > 15 {
        return None;
    }
    let channel = pianosteno_model::Channel::new(ch).ok()?;
    match ev.type_ {
        SND_SEQ_EVENT_NOTEON | SND_SEQ_EVENT_NOTEOFF | SND_SEQ_EVENT_KEYPRESS => {
            let key = Pitch::new(ev.data[1]).ok()?;
            let vel = Velocity::new(ev.data[2]).ok()?;
            if ev.type_ == SND_SEQ_EVENT_NOTEON {
                if vel.is_silent() {
                    Some(MidiMessage::NoteOff {
                        channel,
                        key,
                        velocity: vel,
                    })
                } else {
                    Some(MidiMessage::NoteOn {
                        channel,
                        key,
                        velocity: vel,
                    })
                }
            } else {
                Some(MidiMessage::NoteOff {
                    channel,
                    key,
                    velocity: Velocity::new(ev.data[3].min(127)).unwrap(),
                })
            }
        }
        SND_SEQ_EVENT_CONTROLLER => {
            let param = u32::from_le_bytes(ev.data[4..8].try_into().ok()?);
            let value = i32::from_le_bytes(ev.data[8..12].try_into().ok()?);
            Some(MidiMessage::ControlChange {
                channel,
                controller: param.min(127) as u8,
                value: value.clamp(0, 127) as u8,
            })
        }
        SND_SEQ_EVENT_PGMCHANGE => Some(MidiMessage::ProgramChange {
            channel,
            program: ev.data[1].min(127),
        }),
        SND_SEQ_EVENT_PITCHBEND => {
            let value = i32::from_le_bytes(ev.data[8..12].try_into().ok()?);
            Some(MidiMessage::PitchBend {
                channel,
                value: value.clamp(-8192, 8191) as i16,
            })
        }
        SND_SEQ_EVENT_CHANPRESS => Some(MidiMessage::Other {
            status: 0xD0 | ch,
            data: [ev.data[1].min(127), 0],
        }),
        SND_SEQ_EVENT_CLIENT_START
        | SND_SEQ_EVENT_CLIENT_EXIT
        | SND_SEQ_EVENT_PORT_START
        | SND_SEQ_EVENT_PORT_EXIT => None,
        _ => None,
    }
}

/// Describe the current environment without opening a device. Useful for
/// `pianosteno ports --json` when ALSA is unavailable.
pub fn availability() -> Result<()> {
    let lib = AlsaLib::load()?;
    drop(lib);
    if !std::path::Path::new("/dev/snd/seq").exists() {
        return Err(Error::Unsupported(
            "/dev/snd/seq is absent; load snd-seq or use replay/QWERTY".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_layout_is_28_bytes() {
        assert_eq!(std::mem::size_of::<SeqEvent>(), 28);
    }

    #[test]
    fn library_loads_or_reports_explicit_error() {
        match availability() {
            Ok(()) => {
                let ports = list_ports();
                assert!(ports.is_ok(), "{ports:?}");
            }
            Err(e) => {
                assert!(matches!(e, Error::Unsupported(_)), "{e}");
            }
        }
    }

    #[test]
    fn note_event_conversion() {
        let mut ev = SeqEvent {
            type_: SND_SEQ_EVENT_NOTEON,
            flags: 0,
            tag: 0,
            queue: 0,
            time_sec: 0,
            time_nsec: 0,
            source_client: 0,
            source_port: 0,
            dest_client: 0,
            dest_port: 0,
            data: [0; 12],
        };
        ev.data[0] = 0;
        ev.data[1] = 60;
        ev.data[2] = 64;
        assert!(matches!(
            convert_event(&ev),
            Some(MidiMessage::NoteOn { .. })
        ));
        ev.data[2] = 0;
        assert!(matches!(
            convert_event(&ev),
            Some(MidiMessage::NoteOff { .. })
        ));
    }
}
