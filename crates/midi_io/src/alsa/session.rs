//! Live ALSA input sessions: own virtual port or subscription to a source.

use super::convert::convert_event;
use super::ffi::{
    AlsaLib, SeqEvent, SND_SEQ_NONBLOCK, SND_SEQ_OPEN_INPUT, SND_SEQ_PORT_CAP_SUBS_WRITE,
    SND_SEQ_PORT_CAP_WRITE, SND_SEQ_PORT_TYPE_APPLICATION, SND_SEQ_PORT_TYPE_MIDI_GENERIC,
};
use crate::queue::{EventSender, TransportEvent, SOURCE_ALSA};
use pianosteno_model::{Clock, Error, Result, Sequence, SourceCaps, SourceId, SourceIdRef};
use std::ffi::{c_int, c_void, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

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
    clock: Arc<dyn Clock>,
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
            if let Err(e) = run_input(target, sink, stop_thread, clock, &thread_id) {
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
    clock: Arc<dyn Clock>,
    id: &SourceId,
) -> Result<()> {
    let lib = AlsaLib::load()?;
    unsafe {
        let seq = open_seq(&lib)?;
        let port = match setup_port(&lib, seq, target) {
            Ok(p) => p,
            Err(e) => {
                (lib.close)(seq);
                return Err(e);
            }
        };
        let result = poll_events(&lib, seq, &sink, &stop, clock, id);
        (lib.delete_port)(seq, port);
        (lib.close)(seq);
        result
    }
}

unsafe fn open_seq(lib: &AlsaLib) -> Result<*mut c_void> {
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
    Ok(seq)
}

unsafe fn setup_port(lib: &AlsaLib, seq: *mut c_void, target: Option<(u8, u8)>) -> Result<c_int> {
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
        return Err(Error::Midi(format!(
            "create input port: {}",
            lib.error(port)
        )));
    }
    if let Some((c, p)) = target {
        let rc = (lib.connect_from)(seq, port, c as c_int, p as c_int);
        if rc < 0 {
            let e = lib.error(rc);
            (lib.delete_port)(seq, port);
            return Err(Error::Midi(format!(
                "connect from {c}:{p}: {e} (is the source port active?)"
            )));
        }
    }
    Ok(port)
}

unsafe fn poll_events(
    lib: &AlsaLib,
    seq: *mut c_void,
    sink: &EventSender,
    stop: &AtomicBool,
    clock: Arc<dyn Clock>,
    id: &SourceId,
) -> Result<()> {
    let client_id = (lib.client_id)(seq);
    let mut seqno = 0u64;
    while !stop.load(Ordering::Relaxed) {
        let mut ev: *mut SeqEvent = std::ptr::null_mut();
        let rc = (lib.event_input)(seq, &mut ev);
        if rc >= 0 {
            if !ev.is_null() {
                if let Some(msg) = convert_event(&*ev) {
                    // Every event is stamped on the shared monotonic clock at
                    // receipt. ALSA's own timestamps are diagnostics only.
                    if sink
                        .try_push(TransportEvent {
                            t_us: clock.now_us(),
                            seq: Sequence(seqno),
                            source: SourceIdRef(SOURCE_ALSA),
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
            // A dead input is a latched fault: the consumer must resynchronize
            // explicitly instead of treating the silence as a pause.
            sink.fault(format!("ALSA input stopped: {e}"));
            return Err(Error::Midi(format!(
                "ALSA input error: {e} (client {client_id}, {id})"
            )));
        }
    }
    Ok(())
}

/// ALSA's hardware stamp, kept for diagnostics only. It is never used as an
/// event time: the shared monotonic clock stamps every event at receipt.
#[cfg(test)]
pub(crate) fn alsa_stamp(ev: &SeqEvent) -> Option<(u64, u64)> {
    (ev.flags & 1 != 0).then_some((ev.time_sec as u64, ev.time_nsec as u64))
}

/// The microsecond value the engine would see for this event.
#[cfg(test)]
pub(crate) fn receipt_time(clock: &dyn Clock, _ev: &SeqEvent) -> pianosteno_model::Micros {
    clock.now_us()
}
