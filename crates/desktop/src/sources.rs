//! ALSA sessions, port discovery, and score export actions.

use crate::PianoStenoApp;
use std::path::PathBuf;

impl PianoStenoApp {
    pub(crate) fn drain_alsa(&mut self) {
        let (evs, overflow) = match &mut self.alsa_rx {
            Some(rx) => (rx.drain(256), rx.overflowed()),
            None => return,
        };
        for ev in evs {
            self.replay_log.push(ev);
            let fx = self.engine.step(ev);
            self.apply(fx);
        }
        if overflow {
            self.status = "ALSA queue overflow: resync required; no silent text commit".into();
        }
    }

    pub(crate) fn connect_alsa(&mut self) {
        let (client, port) = match parse_port(&self.port_input) {
            Ok(pair) => pair,
            Err(message) => {
                self.status = message.into();
                return;
            }
        };
        let (tx, rx) = pianosteno_midi_io::bounded_queue(4096);
        match pianosteno_midi_io::alsa::open_input(Some((client, port)), tx, self.now().0) {
            Ok(s) => {
                self.alsa = Some(s);
                self.alsa_rx = Some(rx);
                self.status = format!("ALSA connected to {client}:{port}");
            }
            Err(e) => self.status = format!("ALSA: {e}"),
        }
    }

    pub(crate) fn list_ports(&mut self) {
        match pianosteno_midi_io::alsa::list_ports() {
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

fn describe_port(p: pianosteno_midi_io::alsa::AlsaPort) -> String {
    format!(
        "{}  {} / {}  cap={:#x}",
        p.address(),
        p.client_name,
        p.port_name,
        p.capability
    )
}
