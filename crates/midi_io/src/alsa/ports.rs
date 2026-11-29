//! ALSA sequencer client/port enumeration.

use super::ffi::{
    AlsaLib, SND_SEQ_NONBLOCK, SND_SEQ_OPEN_INPUT, SND_SEQ_PORT_CAP_READ,
    SND_SEQ_PORT_CAP_SUBS_READ, SND_SEQ_PORT_TYPE_HARDWARE, SND_SEQ_PORT_TYPE_MIDI_GENERIC,
};
use pianosteno_model::{Error, Result};
use std::ffi::{c_char, c_void, CStr, CString};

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
        collect_client_ports(lib, seq, cinfo, pinfo, &mut out);
    }
    (lib.client_info_free)(cinfo);
    (lib.port_info_free)(pinfo);
    out.sort_by_key(|p| (p.client, p.port));
    Ok(out)
}

unsafe fn collect_client_ports(
    lib: &AlsaLib,
    seq: *mut c_void,
    cinfo: *mut c_void,
    pinfo: *mut c_void,
    out: &mut Vec<AlsaPort>,
) {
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

unsafe fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}
