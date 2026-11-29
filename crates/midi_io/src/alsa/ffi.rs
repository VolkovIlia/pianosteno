//! `libasound.so.2` loaded at runtime, plus the small sequencer surface we use.

use pianosteno_model::{Error, Result};
use std::ffi::{c_char, c_int, c_void, CStr, CString};

pub(crate) const SND_SEQ_OPEN_INPUT: c_int = 2;
pub(crate) const SND_SEQ_NONBLOCK: c_int = 0x0001;

pub(crate) const SND_SEQ_PORT_CAP_READ: u32 = 1 << 0;
pub(crate) const SND_SEQ_PORT_CAP_SUBS_READ: u32 = 1 << 5;
pub(crate) const SND_SEQ_PORT_CAP_WRITE: u32 = 1 << 1;
pub(crate) const SND_SEQ_PORT_CAP_SUBS_WRITE: u32 = 1 << 6;
pub(crate) const SND_SEQ_PORT_TYPE_MIDI_GENERIC: u32 = 1 << 1;
pub(crate) const SND_SEQ_PORT_TYPE_HARDWARE: u32 = 1 << 16;
pub(crate) const SND_SEQ_PORT_TYPE_APPLICATION: u32 = 1 << 20;

pub(crate) const SND_SEQ_EVENT_NOTEON: u8 = 6;
pub(crate) const SND_SEQ_EVENT_NOTEOFF: u8 = 7;
pub(crate) const SND_SEQ_EVENT_KEYPRESS: u8 = 8;
pub(crate) const SND_SEQ_EVENT_CONTROLLER: u8 = 10;
pub(crate) const SND_SEQ_EVENT_PGMCHANGE: u8 = 11;
pub(crate) const SND_SEQ_EVENT_CHANPRESS: u8 = 12;
pub(crate) const SND_SEQ_EVENT_PITCHBEND: u8 = 13;
pub(crate) const SND_SEQ_EVENT_CLIENT_START: u8 = 62;
pub(crate) const SND_SEQ_EVENT_CLIENT_EXIT: u8 = 63;
pub(crate) const SND_SEQ_EVENT_PORT_START: u8 = 64;
pub(crate) const SND_SEQ_EVENT_PORT_EXIT: u8 = 65;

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

pub(crate) struct AlsaLib {
    handle: *mut c_void,
    pub(crate) seq_open: FnSeqOpen,
    pub(crate) set_client_name: FnSeqSetName,
    pub(crate) client_id: FnSeqClientId,
    pub(crate) create_port: FnSeqCreatePort,
    pub(crate) delete_port: FnSeqDeletePort,
    pub(crate) connect_from: FnSeqConnectFrom,
    pub(crate) close: FnSeqClose,
    pub(crate) event_input: FnSeqInput,
    pub(crate) free_event: FnSeqFreeEvent,
    pub(crate) client_info_malloc: FnMalloc,
    pub(crate) client_info_free: FnFree,
    pub(crate) client_info_set_client: FnSetInt,
    pub(crate) client_info_get_client: FnGetInt,
    pub(crate) client_info_get_name: FnGetName,
    pub(crate) query_next_client: FnQueryNext,
    pub(crate) port_info_malloc: FnMalloc,
    pub(crate) port_info_free: FnFree,
    pub(crate) port_info_set_client: FnSetInt,
    pub(crate) port_info_set_port: FnSetInt,
    pub(crate) port_info_get_port: FnGetInt,
    pub(crate) port_info_get_name: FnGetName,
    pub(crate) port_info_get_capability: FnGetU32,
    pub(crate) port_info_get_type: FnGetU32,
    pub(crate) query_next_port: FnQueryNext,
    strerror: FnStrError,
}

impl AlsaLib {
    pub(crate) fn load() -> Result<Self> {
        unsafe {
            let handle = open_library()?;
            match Self::from_handle(handle) {
                Ok(lib) => Ok(lib),
                Err(e) => {
                    libc::dlclose(handle);
                    Err(e)
                }
            }
        }
    }

    unsafe fn from_handle(handle: *mut c_void) -> Result<Self> {
        macro_rules! sym {
            ($name:literal, $ty:ty) => {
                load_symbol::<$ty>(handle, $name)?
            };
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

    pub(crate) fn error(&self, rc: c_int) -> String {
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

unsafe fn open_library() -> Result<*mut c_void> {
    let name = CString::new("libasound.so.2").unwrap();
    let handle = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
    if handle.is_null() {
        return Err(Error::Unsupported(format!(
            "libasound.so.2 not loadable: {}",
            dlerror_string()
        )));
    }
    Ok(handle)
}

unsafe fn load_symbol<T: Copy>(handle: *mut c_void, name: &str) -> Result<T> {
    let n = CString::new(name).unwrap();
    let p = libc::dlsym(handle, n.as_ptr());
    if p.is_null() {
        return Err(Error::Unsupported(format!(
            "libasound symbol {name} missing"
        )));
    }
    Ok(std::mem::transmute_copy::<*mut c_void, T>(&p))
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
