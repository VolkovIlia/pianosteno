//! Keyboard painting for the current cell and held QWERTY pitches.

use crate::PianoStenoApp;
use eframe::egui;
use pianosteno_fingering::KeyGeometry;
use pianosteno_model::Pitch;

impl PianoStenoApp {
    pub(crate) fn draw_keyboard(&self, ui: &mut egui::Ui) {
        let geom = KeyGeometry::default();
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 150.0),
            egui::Sense::hover(),
        );
        let min_x = geom.key(21).unwrap().x_mm;
        let max_x = geom.key(108).unwrap().x_mm + geom.white_width_mm;
        let paint = KeyboardPaint {
            painter: ui.painter_at(rect),
            rect,
            geom,
            min_x,
            scale: rect.width() / (max_x - min_x) as f32,
            held: self.qwerty.held_pitches().iter().map(|p| p.get()).collect(),
            current: self.current_cell_pitches(),
        };
        paint.white_keys(ui);
        paint.black_keys(ui);
    }

    fn current_cell_pitches(&self) -> Vec<u8> {
        self.score
            .as_ref()
            .map(|s| {
                let cell = self.engine.snapshot().cell_index;
                s.notes
                    .iter()
                    .filter(|n| n.slot as u64 / s.slots_per_cell as u64 == cell)
                    .map(|n| n.pitch)
                    .collect()
            })
            .unwrap_or_default()
    }
}

struct KeyboardPaint {
    painter: egui::Painter,
    rect: egui::Rect,
    geom: KeyGeometry,
    min_x: f64,
    scale: f32,
    held: Vec<u8>,
    current: Vec<u8>,
}

impl KeyboardPaint {
    fn white_keys(&self, ui: &egui::Ui) {
        for p in 21u8..=108 {
            let k = self.geom.key(p).unwrap();
            if k.black {
                continue;
            }
            let x0 = self.rect.left()
                + (k.x_mm - self.geom.white_width_mm / 2.0 - self.min_x) as f32 * self.scale;
            let r = egui::Rect::from_min_size(
                egui::pos2(x0, self.rect.top()),
                egui::vec2(
                    self.geom.white_width_mm as f32 * self.scale - 1.0,
                    self.rect.height() * 0.98,
                ),
            );
            self.painter
                .rect_filled(r, 2.0, self.fill(ui, p, egui::Color32::WHITE));
            self.painter.rect_stroke(
                r,
                2.0,
                egui::Stroke::new(1.0, egui::Color32::DARK_GRAY),
                egui::StrokeKind::Inside,
            );
            if p % 12 == 0 {
                self.painter.text(
                    egui::pos2(r.center().x, r.bottom() - 10.0),
                    egui::Align2::CENTER_CENTER,
                    Pitch::new(p).unwrap().name(),
                    egui::FontId::proportional(9.0),
                    egui::Color32::DARK_GRAY,
                );
            }
        }
    }

    fn black_keys(&self, ui: &egui::Ui) {
        for p in 21u8..=108 {
            let k = self.geom.key(p).unwrap();
            if !k.black {
                continue;
            }
            let w = self.geom.black_width_mm as f32 * self.scale;
            let x0 = self.rect.left() + (k.x_mm - self.min_x) as f32 * self.scale - w / 2.0;
            let r = egui::Rect::from_min_size(
                egui::pos2(x0, self.rect.top()),
                egui::vec2(w, self.rect.height() * 0.62),
            );
            self.painter
                .rect_filled(r, 2.0, self.fill(ui, p, egui::Color32::from_gray(35)));
            self.painter.rect_stroke(
                r,
                2.0,
                egui::Stroke::new(1.0, egui::Color32::BLACK),
                egui::StrokeKind::Inside,
            );
        }
    }

    fn fill(&self, ui: &egui::Ui, pitch: u8, idle: egui::Color32) -> egui::Color32 {
        if self.held.contains(&pitch) {
            ui.visuals().selection.bg_fill
        } else if self.current.contains(&pitch) {
            ui.visuals().widgets.active.bg_fill
        } else {
            idle
        }
    }
}
