//! ALSA sessions, port discovery, and score export actions.

use crate::ui::StatusKind;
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
                self.ui.set_status(StatusKind::Error, message);
                return;
            }
        };
        let (tx, rx) = bounded_queue(4096);
        match alsa::open_input(Some((client, port)), tx, self.clock.clone()) {
            Ok(session) => {
                let caps = session.caps();
                match self.start_session(
                    SourceIdRef(SOURCE_ALSA),
                    caps,
                    pianosteno_midi_io::SourceKind::Hardware,
                    Some(rx),
                ) {
                    Ok(()) => {
                        self.alsa = Some(session);
                        self.ui.set_status(
                            StatusKind::Info,
                            format!("ALSA {client}:{port}: сессия запущена; текст сохранён"),
                        );
                    }
                    Err(e) => {
                        let mut session = session;
                        session.stop();
                        self.ui
                            .set_status(StatusKind::Error, format!("ALSA сессия: {e}"));
                    }
                }
            }
            Err(e) => self.ui.set_status(StatusKind::Error, format!("ALSA: {e}")),
        }
    }

    pub(crate) fn disconnect_alsa(&mut self) {
        if let Some(mut s) = self.alsa.take() {
            s.stop();
        }
        match self.start_session(
            SourceIdRef(SOURCE_QWERTY),
            SourceCaps::qwerty(),
            pianosteno_midi_io::SourceKind::Qwerty,
            None,
        ) {
            Ok(()) => self.ui.set_status(
                StatusKind::Info,
                "ALSA отключён; сессия QWERTY перезапущена.",
            ),
            Err(e) => self
                .ui
                .set_status(StatusKind::Error, format!("смена источника: {e}")),
        }
    }

    pub(crate) fn list_ports(&mut self) {
        match alsa::list_ports() {
            Ok(ps) => {
                self.ports = ps.into_iter().map(describe_port).collect();
                self.ui.set_status(
                    StatusKind::Info,
                    format!("Портов ALSA: {}", self.ports.len()),
                );
            }
            Err(e) => self.ui.set_status(StatusKind::Error, format!("порты: {e}")),
        }
    }

    pub(crate) fn export_midi(&mut self) {
        let Some(score) = &self.score else {
            self.ui.set_status(
                StatusKind::Warn,
                "Нечего экспортировать: нет принятых ячеек.",
            );
            return;
        };
        let p = PathBuf::from(&self.export_path);
        match pianosteno_midi_io::write_score_smf(score, &p) {
            Ok(()) => self
                .ui
                .set_status(StatusKind::Info, format!("Записано {}", p.display())),
            Err(e) => self
                .ui
                .set_status(StatusKind::Error, format!("экспорт MIDI: {e}")),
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
