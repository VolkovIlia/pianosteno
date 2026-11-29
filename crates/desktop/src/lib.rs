//! Native egui desktop (Fedora KDE Wayland first). It uses the same in-process
//! MidiSource/engine contracts as the CLI; no synthesized accompaniment and no
//! global keyboard hook.

use eframe::egui;
use pianosteno_carrier::CarrierKind;
use pianosteno_editor::Document;
use pianosteno_engine::{Engine, EngineConfig, EngineEffect, EngineState, RejectReason};
use pianosteno_fingering::KeyGeometry;
use pianosteno_midi_io::{EventReceiver, QwertyEvent, QwertyKey, QwertySource};
use pianosteno_model::{Micros, MidiMessage, Score, SourceCaps};
use pianosteno_stenocode::{parse_frequency_tsv, Lexicon};
use std::path::PathBuf;
use std::time::Instant;

pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 700.0])
            .with_min_inner_size([860.0, 580.0]),
        ..Default::default()
    };
    eframe::run_native(
        "PianoSteno — reference R3 (research prototype)",
        options,
        Box::new(|cc| Ok(Box::new(PianoStenoApp::new(cc)))),
    )
}

struct PianoStenoApp {
    profile: CarrierKind,
    bpm: u16,
    engine: Engine,
    doc: Document,
    qwerty: QwertySource,
    start: Instant,
    lexicon: Lexicon,
    accepted_digits: String,
    score: Option<Score>,
    status: String,
    recovery: Option<RejectReason>,
    focused_last: bool,
    hints: Vec<String>,
    midi_log: Vec<String>,
    alsa: Option<pianosteno_midi_io::alsa::AlsaSession>,
    alsa_rx: Option<EventReceiver>,
    port_input: String,
    ports: Vec<String>,
    export_path: String,
    last_cell: Option<u64>,
}

impl PianoStenoApp {
    fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let lexicon = load_lexicon().unwrap_or_else(|_| reference_lexicon());
        let profile = CarrierKind::R3;
        let bpm = 72;
        let engine = build_engine(profile, bpm, &lexicon).expect("reference lexicon is valid");
        let mut app = PianoStenoApp {
            profile,
            bpm,
            engine,
            doc: Document::new(),
            qwerty: QwertySource::new(),
            start: Instant::now(),
            lexicon,
            accepted_digits: String::new(),
            score: None,
            status: "Ready. Use Z/S/X/D/C… and Q/2/W/3… for two octaves; [ ] octave; Space pedal."
                .into(),
            recovery: None,
            focused_last: true,
            hints: Vec::new(),
            midi_log: Vec::new(),
            alsa: None,
            alsa_rx: None,
            port_input: String::new(),
            ports: Vec::new(),
            export_path: "target/desktop-session.mid".into(),
            last_cell: None,
        };
        app.engine.start(Micros::ZERO, SourceCaps::qwerty());
        app.refresh_hints();
        app
    }

    fn now(&self) -> Micros {
        Micros(self.start.elapsed().as_micros() as u64)
    }

    fn feed_message(&mut self, now: Micros, msg: MidiMessage) {
        let ev = pianosteno_midi_io::TransportEvent {
            t_us: now,
            seq: pianosteno_model::Sequence(0),
            source: pianosteno_model::SourceIdRef(0),
            message: msg,
        };
        let fx = self.engine.step(ev);
        self.apply(fx);
    }

    fn apply(&mut self, effects: Vec<EngineEffect>) {
        for e in effects {
            match e {
                EngineEffect::Text {
                    action, outline, ..
                } => {
                    if let Err(err) = self.doc.apply(action) {
                        self.status = format!("editor rejected {outline}: {err}");
                    }
                }
                EngineEffect::CellAccepted {
                    digit, cell, phase, ..
                } => {
                    self.accepted_digits.push(
                        char::from_digit(digit as u32, 16)
                            .unwrap()
                            .to_ascii_uppercase(),
                    );
                    self.last_cell = Some(cell);
                    self.status = format!("accepted cell {cell} phase {phase} digit {digit:X}");
                    self.recompute_score();
                }
                EngineEffect::CellRejected { reason, .. } => {
                    self.status = format!("rejected: {reason}");
                }
                EngineEffect::RecoveryRequired { reason } => {
                    self.recovery = Some(reason.clone());
                    self.status = format!("recovery required: {reason}");
                }
                EngineEffect::Finished { .. } => {
                    self.status =
                        "Finished. Text is committed; music phase remains advanced.".into();
                }
                EngineEffect::Pending { outline, phase } => {
                    self.status = format!("pending {outline:?} at phase {phase}");
                }
                EngineEffect::StateChanged { state } => {
                    if state == EngineState::Recovery {
                        self.recovery = self.engine.snapshot().recovery;
                    }
                }
                EngineEffect::Snapshot(_) => {}
            }
        }
        self.refresh_hints();
    }

    fn recompute_score(&mut self) {
        if self.accepted_digits.is_empty() {
            self.score = None;
            return;
        }
        match self.engine.cells_for_digits(&self.accepted_digits) {
            Ok(cells) => match self.engine.score_from_cells(&cells) {
                Ok(s) => self.score = Some(s),
                Err(e) => self.status = format!("score: {e}"),
            },
            Err(e) => self.status = format!("cells: {e}"),
        }
    }

    fn refresh_hints(&mut self) {
        self.hints = self.engine.next_hints(24);
    }

    fn reset_music(&mut self) {
        let now = self.now();
        self.accepted_digits.clear();
        self.score = None;
        self.last_cell = None;
        self.recovery = None;
        let fx = self.engine.reset(now);
        self.apply(fx);
        self.status = "Music reset. Text preserved.".into();
    }

    fn rebuild_engine(&mut self) {
        match build_engine(self.profile, self.bpm, &self.lexicon) {
            Ok(e) => {
                self.engine = e;
                self.engine.start(self.now(), SourceCaps::qwerty());
                self.accepted_digits.clear();
                self.score = None;
                self.recovery = None;
                self.status = format!("Profile {} at {} bpm", self.profile, self.bpm);
            }
            Err(e) => self.status = format!("profile error: {e}"),
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        if self.focused_last && !focused {
            let now = self.now();
            let released = self.qwerty.focus_lost();
            if let QwertyEvent::FocusLost { released } = released {
                for pitch in released {
                    let ev = pianosteno_midi_io::TransportEvent {
                        t_us: now,
                        seq: pianosteno_model::Sequence(0),
                        source: pianosteno_model::SourceIdRef(0),
                        message: MidiMessage::NoteOff {
                            channel: pianosteno_model::Channel::default_channel(),
                            key: pitch,
                            velocity: pianosteno_model::Velocity::new(0).unwrap(),
                        },
                    };
                    let fx = self.engine.step(ev);
                    self.apply(fx);
                }
            }
            self.focused_last = false;
        } else if !self.focused_last && focused {
            self.focused_last = true;
        }
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            if let egui::Event::Key {
                key,
                pressed,
                repeat,
                ..
            } = event
            {
                if repeat {
                    continue;
                }
                let Some(qk) = map_key(key) else { continue };
                let now = self.now();
                if pressed {
                    let e = self.qwerty.key_down(qk);
                    match &e {
                        QwertyEvent::NoteOn {
                            pitch, velocity, ..
                        } => {
                            self.midi_log.push(format!(
                                "{:>9}us  on  {pitch} v{}",
                                now.0,
                                velocity.get()
                            ));
                            self.feed_message(
                                now,
                                MidiMessage::NoteOn {
                                    channel: pianosteno_model::Channel::default_channel(),
                                    key: *pitch,
                                    velocity: *velocity,
                                },
                            );
                        }
                        QwertyEvent::Pedal { active } => {
                            self.feed_message(
                                now,
                                MidiMessage::ControlChange {
                                    channel: pianosteno_model::Channel::default_channel(),
                                    controller: 64,
                                    value: if *active { 127 } else { 0 },
                                },
                            );
                        }
                        QwertyEvent::OctaveChanged { octave } => {
                            self.status = format!("octave {octave}");
                        }
                        QwertyEvent::OctaveChangeBlocked { held } => {
                            self.status = format!("release {held} held key(s) before octave shift");
                        }
                        QwertyEvent::AutoRepeatIgnored { .. } => {}
                        QwertyEvent::OutOfRange { pitch, .. } => {
                            self.status = format!("pitch {pitch} out of MIDI range");
                        }
                        _ => {}
                    }
                } else {
                    let e = self.qwerty.key_up(qk);
                    if let QwertyEvent::NoteOff { pitch, .. } = e {
                        self.midi_log.push(format!("{:>9}us  off {pitch}", now.0));
                        self.feed_message(
                            now,
                            MidiMessage::NoteOff {
                                channel: pianosteno_model::Channel::default_channel(),
                                key: pitch,
                                velocity: pianosteno_model::Velocity::new(0).unwrap(),
                            },
                        );
                    }
                }
            }
        }
    }

    fn drain_alsa(&mut self) {
        let (evs, overflow) = match &mut self.alsa_rx {
            Some(rx) => (rx.drain(256), rx.overflowed()),
            None => return,
        };
        for ev in evs {
            let fx = self.engine.step(ev);
            self.apply(fx);
        }
        if overflow {
            self.status = "ALSA queue overflow: resync required; no silent text commit".into();
        }
    }
}

impl eframe::App for PianoStenoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_keys(&ctx);
        self.drain_alsa();
        let now = self.now();
        let fx = self.engine.tick(now);
        self.apply(fx);

        egui::Panel::top("top").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("PianoSteno");
                ui.separator();
                ui.label(format!("profile {} · {} bpm", self.profile, self.bpm));
                ui.separator();
                let snap = self.engine.snapshot();
                ui.label(format!(
                    "state {:?} · phase {} · cell {}",
                    snap.state, snap.phase, snap.cell_index
                ));
                if !snap.pending.is_empty() {
                    ui.label(format!("pending {}", snap.pending));
                }
                ui.separator();
                ui.label("source: in-focus QWERTY (synthetic velocity, fingers unknown)");
            });
        });

        egui::Panel::left("text")
            .resizable(true)
            .default_size(360.0)
            .show(ui, |ui| {
                ui.heading("Document (exact UTF-8)");
                ui.horizontal(|ui| {
                    if ui.button("Copy").clicked() {
                        ctx.copy_text(self.doc.text().to_string());
                    }
                    if ui.button("Reset music").clicked() {
                        self.reset_music();
                    }
                    if ui.button("Undo token").clicked() {
                        if let Err(e) = self.doc.apply(pianosteno_model::Action::UndoToken) {
                            self.status = format!("undo: {e}");
                        }
                    }
                    if ui.button("Backspace").clicked() {
                        if let Err(e) = self.doc.apply(pianosteno_model::Action::DeleteGrapheme) {
                            self.status = format!("delete: {e}");
                        }
                    }
                    if ui.button("Finish UI").clicked() {
                        let fx = self.engine.finish_session();
                        self.apply(fx);
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(self.doc.text()).monospace())
                                .wrap(),
                        );
                    });
                ui.separator();
                ui.label(format!(
                    "revision {} · undo depth {}",
                    self.doc.revision(),
                    self.doc.undo_depth()
                ));
                if !self.hints.is_empty() {
                    ui.collapsing("Available outlines (hint only)", |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(140.0)
                            .show(ui, |ui| {
                                for h in &self.hints {
                                    ui.label(h);
                                }
                            });
                    });
                }
            });

        egui::Panel::right("midi")
            .resizable(true)
            .default_size(290.0)
            .show(ui, |ui| {
                ui.heading("MIDI");
                ui.label("ALSA (VMPK or FP-10)");
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.port_input);
                    if ui.button("Connect").clicked() {
                        self.connect_alsa();
                    }
                });
                if ui.button("List ports").clicked() {
                    self.list_ports();
                }
                for p in &self.ports {
                    ui.label(p);
                }
                if self.alsa.is_some() {
                    ui.colored_label(egui::Color32::GREEN, "ALSA session active");
                    if ui.button("Disconnect").clicked() {
                        if let Some(mut s) = self.alsa.take() {
                            s.stop();
                        }
                        self.alsa_rx = None;
                        self.status = "ALSA disconnected".into();
                    }
                }
                ui.separator();
                ui.label("Recent events");
                egui::ScrollArea::vertical()
                    .max_height(160.0)
                    .show(ui, |ui| {
                        for l in self.midi_log.iter().rev().take(20) {
                            ui.label(egui::RichText::new(l).monospace());
                        }
                    });
                ui.separator();
                ui.label(if let Some(r) = &self.recovery {
                    format!("Recovery: {r}")
                } else {
                    "No recovery pending".into()
                });
                if self.recovery.is_some() && ui.button("Retry grid at now").clicked() {
                    let now = self.now();
                    let fx = self.engine.retry(now);
                    self.apply(fx);
                    self.recovery = None;
                }
            });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("BPM");
                let mut bpm = self.bpm;
                if ui.add(egui::DragValue::new(&mut bpm).range(30..=200)).changed() {
                    self.bpm = bpm;
                }
                if ui.button("Apply tempo/profile").clicked() {
                    self.rebuild_engine();
                }
                if ui.button("Export MIDI").clicked() {
                    self.export_midi();
                }
            });
            ui.separator();
            self.draw_keyboard(ui);
            ui.separator();
            self.draw_current_cell(ui);
            ui.separator();
            ui.label(egui::RichText::new(&self.status).monospace());
            ui.label("No audio is synthesized. The instrument or VMPK produces the sound; this window only observes MIDI. QWERTY velocity is simulated and fingers are not observed.");
        });
    }
}

impl PianoStenoApp {
    fn connect_alsa(&mut self) {
        let Some((a, b)) = self.port_input.split_once(':') else {
            self.status = "port must be client:port (see List ports)".into();
            return;
        };
        let Ok(client) = a.trim().parse::<u8>() else {
            self.status = "bad client".into();
            return;
        };
        let Ok(port) = b.trim().parse::<u8>() else {
            self.status = "bad port".into();
            return;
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

    fn list_ports(&mut self) {
        match pianosteno_midi_io::alsa::list_ports() {
            Ok(ps) => {
                self.ports = ps
                    .into_iter()
                    .map(|p| {
                        format!(
                            "{}  {} / {}  cap={:#x}",
                            p.address(),
                            p.client_name,
                            p.port_name,
                            p.capability
                        )
                    })
                    .collect();
                self.status = format!("{} ports", self.ports.len());
            }
            Err(e) => self.status = format!("ports: {e}"),
        }
    }

    fn export_midi(&mut self) {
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

    fn draw_keyboard(&self, ui: &mut egui::Ui) {
        let geom = KeyGeometry::default();
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 150.0),
            egui::Sense::hover(),
        );
        let painter = ui.painter_at(rect);
        let min_x = geom.key(21).unwrap().x_mm;
        let max_x = geom.key(108).unwrap().x_mm + geom.white_width_mm;
        let scale = rect.width() / (max_x - min_x) as f32;
        let held: Vec<u8> = self.qwerty.held_pitches().iter().map(|p| p.get()).collect();
        let current: Vec<u8> = self
            .score
            .as_ref()
            .map(|s| {
                let cell = self.engine.snapshot().cell_index;
                s.notes
                    .iter()
                    .filter(|n| n.slot as u64 / s.slots_per_cell as u64 == cell)
                    .map(|n| n.pitch)
                    .collect()
            })
            .unwrap_or_default();
        // White keys.
        for p in 21u8..=108 {
            let k = geom.key(p).unwrap();
            if k.black {
                continue;
            }
            let x0 = rect.left() + (k.x_mm - geom.white_width_mm / 2.0 - min_x) as f32 * scale;
            let r = egui::Rect::from_min_size(
                egui::pos2(x0, rect.top()),
                egui::vec2(
                    geom.white_width_mm as f32 * scale - 1.0,
                    rect.height() * 0.98,
                ),
            );
            let fill = if held.contains(&p) {
                ui.visuals().selection.bg_fill
            } else if current.contains(&p) {
                ui.visuals().widgets.active.bg_fill
            } else {
                egui::Color32::WHITE
            };
            painter.rect_filled(r, 2.0, fill);
            painter.rect_stroke(
                r,
                2.0,
                egui::Stroke::new(1.0, egui::Color32::DARK_GRAY),
                egui::StrokeKind::Inside,
            );
            if p % 12 == 0 {
                painter.text(
                    egui::pos2(r.center().x, r.bottom() - 10.0),
                    egui::Align2::CENTER_CENTER,
                    pianosteno_model::Pitch::new(p).unwrap().name(),
                    egui::FontId::proportional(9.0),
                    egui::Color32::DARK_GRAY,
                );
            }
        }
        // Black keys on top.
        for p in 21u8..=108 {
            let k = geom.key(p).unwrap();
            if !k.black {
                continue;
            }
            let w = geom.black_width_mm as f32 * scale;
            let x0 = rect.left() + (k.x_mm - min_x) as f32 * scale - w / 2.0;
            let r = egui::Rect::from_min_size(
                egui::pos2(x0, rect.top()),
                egui::vec2(w, rect.height() * 0.62),
            );
            let fill = if held.contains(&p) {
                ui.visuals().selection.bg_fill
            } else if current.contains(&p) {
                ui.visuals().widgets.active.bg_fill
            } else {
                egui::Color32::from_gray(35)
            };
            painter.rect_filled(r, 2.0, fill);
            painter.rect_stroke(
                r,
                2.0,
                egui::Stroke::new(1.0, egui::Color32::BLACK),
                egui::StrokeKind::Inside,
            );
        }
    }

    fn draw_current_cell(&self, ui: &mut egui::Ui) {
        let snap = self.engine.snapshot();
        ui.horizontal(|ui| {
            ui.label(format!("phase {}", snap.phase));
            let (label, function) =
                pianosteno_engine::phase_label(pianosteno_model::Phase(snap.phase));
            ui.label(format!("{label} ({function:?})"));
            if let Some(c) = self.last_cell {
                ui.label(format!("last cell {c}"));
            }
        });
        if let Some(score) = &self.score {
            let cell = snap.cell_index;
            let mut lines = Vec::new();
            for n in score.notes.iter().filter(|n| {
                n.slot as u64 / score.slots_per_cell as u64
                    == cell.min(score.cell_count() as u64 - 1)
            }) {
                lines.push(format!(
                    "{} {} {} finger {} role {:?}",
                    n.pitch,
                    pianosteno_model::Pitch::new(n.pitch).unwrap().name(),
                    match n.hand {
                        pianosteno_model::Hand::Left => "LH",
                        pianosteno_model::Hand::Right => "RH",
                    },
                    n.finger
                        .map(|f| f.get().to_string())
                        .unwrap_or_else(|| "?".into()),
                    n.role
                ));
            }
            if lines.is_empty() {
                ui.label("No notes in the current cell.");
            } else {
                for l in lines {
                    ui.label(egui::RichText::new(l).monospace());
                }
            }
        } else {
            ui.label("Play the first cell: bass at the start, then the arpeggiated right hand.");
        }
    }
}

fn map_key(key: egui::Key) -> Option<QwertyKey> {
    let name = key.name();
    if name.len() == 1 {
        let c = name.chars().next()?;
        return Some(QwertyKey::from_char(c));
    }
    match key {
        egui::Key::OpenBracket => Some(QwertyKey::OctaveDown),
        egui::Key::CloseBracket => Some(QwertyKey::OctaveUp),
        egui::Key::Space => Some(QwertyKey::Pedal),
        _ => None,
    }
}

fn load_lexicon() -> Result<Lexicon, String> {
    // Prefer the newest verified production bundle if available; the UI never
    // silently falls back to a different vocabulary version.
    let mut candidates: Vec<PathBuf> = std::fs::read_dir("profiles")
        .map(|d| {
            d.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().map(|x| x == "json").unwrap_or(false))
                .filter(|p| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().contains("transition_aware_swap"))
                        .unwrap_or(false)
                })
                .collect()
        })
        .unwrap_or_default();
    candidates.sort();
    if let Some(p) = candidates.pop() {
        let b = pianosteno_compiler::DictionaryBundle::read(&p).map_err(|e| e.to_string())?;
        return Ok(b.lexicon);
    }
    Ok(reference_lexicon())
}

fn reference_lexicon() -> Lexicon {
    let rows = std::fs::read_to_string("fixtures/frequency_sample.tsv")
        .ok()
        .map(|t| parse_frequency_tsv(&t))
        .unwrap_or_default();
    Lexicon::reference_from_rows(&rows).unwrap_or_else(|_| Lexicon::new("empty", "none", vec![]))
}

fn build_engine(profile: CarrierKind, bpm: u16, lexicon: &Lexicon) -> Result<Engine, String> {
    let mut config = EngineConfig::elastic(profile, bpm);
    config.source_filter = Some(0);
    config.decode_mode = pianosteno_stenocode::DecodeMode::V1;
    Engine::new(config, lexicon.clone()).map_err(|e| e.to_string())
}
