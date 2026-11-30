//! ALSA sessions, port discovery, and score export actions.

use crate::PianoStenoApp;
use pianosteno_midi_io::{alsa, bounded_queue, SOURCE_ALSA, SOURCE_QWERTY};
use pianosteno_model::{SourceCaps, SourceIdRef};
use std::path::PathBuf;

impl PianoStenoApp {
    /// Open a real ALSA input and hand it to a fresh worker. The previous
    /// session is stopped and joined first, so two sources never run at once.
    pub(crate) fn connect_alsa(&mut self) {
        let (client, port) = match parse_port(&self.port_input) {
            Ok(pair) => pair,
            Err(message) => {
                self.status = message.into();
                return;
            }
        };
        let (tx, rx) = bounded_queue(4096);
        match alsa::open_input(Some((client, port)), tx, self.clock.clone()) {
            Ok(session) => {
                let caps = session.caps();
                match self.start_session(SourceIdRef(SOURCE_ALSA), caps, Some(rx)) {
                    Ok(()) => {
                        self.alsa = Some(session);
                        self.status = format!(
                            "ALSA connected to {client}:{port}; music session reset; text preserved"
                        );
                    }
                    Err(e) => {
                        let mut session = session;
                        session.stop();
                        self.status = format!("ALSA session: {e}");
                    }
                }
            }
            Err(e) => self.status = format!("ALSA: {e}"),
        }
    }

    pub(crate) fn disconnect_alsa(&mut self) {
        if let Some(mut s) = self.alsa.take() {
            s.stop();
        }
        match self.start_session(SourceIdRef(SOURCE_QWERTY), SourceCaps::qwerty(), None) {
            Ok(()) => self.status = "ALSA disconnected; QWERTY session restarted".into(),
            Err(e) => self.status = format!("source switch: {e}"),
        }
    }

    pub(crate) fn list_ports(&mut self) {
        match alsa::list_ports() {
            Ok(ps) => {
                self.ports = ps.into_iter().map(describe_port).collect();
                self.status = format!("{} ports", self.ports.len());
            }
            Err(e) => self.status = format!("ports: {e}"),
        }
    }

    pub(crate) fn export_midi(&mut self) {
        let Some(score) = &self.score else {
            self.status = "nothing accepted to export".into();
            return;
        };
        let p = PathBuf::from(&self.export_path);
        match pianosteno_midi_io::write_score_smf(score, &p) {
            Ok(()) => self.status = format!("wrote {}", p.display()),
            Err(e) => self.status = format!("export: {e}"),
        }
    }
}

fn parse_port(text: &str) -> Result<(u8, u8), &'static str> {
    let Some((a, b)) = text.split_once(':') else {
        return Err("port must be client:port (see List ports)");
    };
    let client = a.trim().parse::<u8>().map_err(|_| "bad client")?;
    let port = b.trim().parse::<u8>().map_err(|_| "bad port")?;
    Ok((client, port))
}

fn describe_port(p: alsa::AlsaPort) -> String {
    format!(
        "{}  {} / {}  cap={:#x}",
        p.address(),
        p.client_name,
        p.port_name,
        p.capability
    )
}
