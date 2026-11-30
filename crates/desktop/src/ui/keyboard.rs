//! Two-octave (default) and full 88-key keybeds. Expected notes come from the
//! prepared plan/cell, never from already accepted score notes; the score is
//! only the performed record.

use super::labels::{key_label, pitch_name_ru};
use super::theme::Theme;
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use pianosteno_model::{Finger, Hand};

pub struct KeyboardState {
    pub octave: i8,
    pub compact: bool,
    pub expected: Vec<(u8, Hand, Option<Finger>)>,
    pub held: Vec<u8>,
    pub wrong: Option<u8>,
    pub labels: bool,
}

#[derive(Debug, Default)]
pub struct KeyboardOutput {
    pub pressed: Option<u8>,
    pub released: Option<u8>,
}

impl KeyboardState {
    pub fn new(compact: bool, octave: i8) -> Self {
        Self {
            octave,
            compact,
            expected: Vec::new(),
            held: Vec::new(),
            wrong: None,
            labels: true,
        }
    }

    pub fn range(&self) -> (u8, u8) {
        if self.compact {
            let low = (48i16 + self.octave as i16 * 12).clamp(21, 84) as u8;
            (low, low + 24)
        } else {
            (21, 109)
        }
    }
}

pub fn draw_keyboard(ui: &mut egui::Ui, state: &KeyboardState) -> KeyboardOutput {
    let theme = Theme::current(ui.ctx());
    let (low, high) = state.range();
    let height = if state.compact { 150.0 } else { 110.0 };
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        Sense::click_and_drag(),
    );
    let painter = ui.painter_at(rect);
    let whites = white_positions(low, high);
    if whites.is_empty() {
        return KeyboardOutput::default();
    }
    let white_w = rect.width() / whites.len() as f32;

    paint_white_keys(&painter, state, rect, low, &whites, white_w, theme);
    paint_black_keys(&painter, state, rect, low, high, white_w, theme);
    handle_mouse(ui, &response, rect, low, high)
}

fn paint_white_keys(
    painter: &egui::Painter,
    state: &KeyboardState,
    rect: Rect,
    low: u8,
    whites: &[(u8, usize)],
    white_w: f32,
    theme: Theme,
) {
    for (pitch, white_index) in whites {
        let x = rect.left() + *white_index as f32 * white_w;
        let r = Rect::from_min_size(
            Pos2::new(x, rect.top()),
            Vec2::new(white_w - 1.0, rect.height()),
        );
        let fill = key_fill(
            state,
            *pitch,
            Color32::WHITE,
            Color32::from_gray(225),
            theme,
        );
        painter.rect_filled(r, 3.0, fill);
        painter.rect_stroke(
            r,
            3.0,
            Stroke::new(1.0, theme.line),
            egui::StrokeKind::Inside,
        );
        paint_white_labels(painter, state, *pitch, low, r, theme);
    }
}

fn paint_white_labels(
    painter: &egui::Painter,
    state: &KeyboardState,
    pitch: u8,
    low: u8,
    r: Rect,
    theme: Theme,
) {
    if state.labels {
        if let Some(label) = key_label(pitch, low) {
            painter.text(
                Pos2::new(r.center().x, r.bottom() - 11.0),
                Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(10.0),
                theme.muted,
            );
        }
    }
    if expected_pitch(state, pitch) {
        if let Some(f) = expected_finger(state, pitch) {
            painter.text(
                Pos2::new(r.center().x, r.top() + 12.0),
                Align2::CENTER_CENTER,
                f.get().to_string(),
                egui::FontId::proportional(11.0),
                theme.accent_ink,
            );
        }
    }
    if pitch % 12 == 0 {
        painter.text(
            Pos2::new(r.center().x, r.top() + 3.0),
            Align2::CENTER_TOP,
            pitch_name_ru(pitch),
            egui::FontId::proportional(9.0),
            theme.muted,
        );
    }
}

fn paint_black_keys(
    painter: &egui::Painter,
    state: &KeyboardState,
    rect: Rect,
    low: u8,
    high: u8,
    white_w: f32,
    theme: Theme,
) {
    for (pitch, white_index) in black_positions(low, high) {
        let x = rect.left() + white_index as f32 * white_w;
        let w = white_w * 0.62;
        let r = Rect::from_min_size(
            Pos2::new(x - w / 2.0, rect.top()),
            Vec2::new(w, rect.height() * 0.62),
        );
        let fill = key_fill(
            state,
            pitch,
            Color32::from_gray(28),
            Color32::from_gray(55),
            theme,
        );
        painter.rect_filled(r, 3.0, fill);
        painter.rect_stroke(
            r,
            3.0,
            Stroke::new(1.0, Color32::BLACK),
            egui::StrokeKind::Inside,
        );
        paint_black_labels(painter, state, pitch, low, r, theme);
    }
}

fn paint_black_labels(
    painter: &egui::Painter,
    state: &KeyboardState,
    pitch: u8,
    low: u8,
    r: Rect,
    theme: Theme,
) {
    if state.labels {
        if let Some(label) = key_label(pitch, low) {
            painter.text(
                Pos2::new(r.center().x, r.bottom() - 9.0),
                Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(9.0),
                Color32::from_gray(200),
            );
        }
    }
    if let Some(f) = expected_finger(state, pitch) {
        painter.text(
            Pos2::new(r.center().x, r.top() + 9.0),
            Align2::CENTER_CENTER,
            f.get().to_string(),
            egui::FontId::proportional(10.0),
            theme.accent_ink,
        );
    }
}

fn handle_mouse(
    ui: &mut egui::Ui,
    response: &egui::Response,
    rect: Rect,
    low: u8,
    high: u8,
) -> KeyboardOutput {
    let id = response.id.with("mouse-pitch");
    let mut mouse_pitch: Option<u8> = ui.ctx().data(|d| d.get_temp(id));
    let pointer_down = ui.input(|i| i.pointer.primary_down());
    let pressed_now = ui.input(|i| i.pointer.primary_pressed());
    let mut out = KeyboardOutput::default();
    if pressed_now && response.contains_pointer() {
        if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            if let Some(pitch) = pitch_at(pos, rect, low, high) {
                mouse_pitch = Some(pitch);
                out.pressed = Some(pitch);
            }
        }
    } else if mouse_pitch.is_some() && !pointer_down {
        out.released = mouse_pitch.take();
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, mouse_pitch));

    out
}

fn expected_pitch(state: &KeyboardState, pitch: u8) -> bool {
    state.expected.iter().any(|(p, _, _)| *p == pitch)
}

fn expected_finger(state: &KeyboardState, pitch: u8) -> Option<Finger> {
    state
        .expected
        .iter()
        .find(|(p, _, _)| *p == pitch)
        .and_then(|(_, _, f)| *f)
}

fn key_fill(
    state: &KeyboardState,
    pitch: u8,
    idle_white: Color32,
    idle_black: Color32,
    theme: Theme,
) -> Color32 {
    if state.wrong == Some(pitch) {
        return theme.err;
    }
    if state.held.contains(&pitch) {
        return theme.warn;
    }
    if let Some((_, hand, _)) = state.expected.iter().find(|(p, _, _)| *p == pitch) {
        return match hand {
            Hand::Left => theme.lh,
            Hand::Right => theme.rh,
        };
    }
    if is_black(pitch) {
        idle_black
    } else {
        idle_white
    }
}

fn is_black(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

fn white_positions(low: u8, high: u8) -> Vec<(u8, usize)> {
    let mut out = Vec::new();
    let mut index = 0;
    for p in low..=high.min(127) {
        if !is_black(p) {
            out.push((p, index));
            index += 1;
        }
    }
    out
}

fn black_positions(low: u8, high: u8) -> Vec<(u8, usize)> {
    let mut out = Vec::new();
    let mut whites = 0usize;
    for p in low..=high.min(127) {
        if is_black(p) {
            out.push((p, whites));
        } else {
            whites += 1;
        }
    }
    out
}

fn pitch_at(pos: Pos2, rect: Rect, low: u8, high: u8) -> Option<u8> {
    let whites = white_positions(low, high);
    if whites.is_empty() || !rect.contains(pos) {
        return None;
    }
    let white_w = rect.width() / whites.len() as f32;
    for (pitch, white_index) in black_positions(low, high) {
        let center_x = rect.left() + white_index as f32 * white_w;
        let w = white_w * 0.62;
        let black = Rect::from_min_size(
            Pos2::new(center_x - w / 2.0, rect.top()),
            Vec2::new(w, rect.height() * 0.62),
        );
        if black.contains(pos) {
            return Some(pitch);
        }
    }
    let rel_x = (pos.x - rect.left()) / white_w;
    let white_index = (rel_x.floor() as i32).clamp(0, whites.len() as i32 - 1) as usize;
    whites.get(white_index).map(|(p, _)| *p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_range_is_two_octaves_and_shifts_by_octave() {
        let mut s = KeyboardState::new(true, 0);
        assert_eq!(s.range(), (48, 72));
        s.octave = 1;
        assert_eq!(s.range(), (60, 84));
        s.octave = -2;
        assert_eq!(s.range(), (24, 48));
    }

    #[test]
    fn full_range_covers_the_piano() {
        let s = KeyboardState::new(false, 0);
        assert_eq!(s.range(), (21, 109));
        let whites = white_positions(21, 109);
        assert_eq!(whites.len(), 52);
        assert_eq!(whites.first().unwrap().0, 21);
    }

    #[test]
    fn hit_testing_maps_whites_and_blacks() {
        let rect = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(24.0 * 20.0, 150.0));
        let whites = white_positions(48, 72);
        let white_w = rect.width() / whites.len() as f32;
        let c4 = pitch_at(Pos2::new(white_w * 7.5, 130.0), rect, 48, 72);
        assert_eq!(c4, Some(60));
        let c4_sharp = pitch_at(Pos2::new(white_w * 8.0, 20.0), rect, 48, 72);
        assert_eq!(c4_sharp, Some(61));
    }

    #[test]
    fn expected_notes_use_hand_colors_not_the_score() {
        let theme = Theme::dark();
        let mut s = KeyboardState::new(true, 0);
        s.expected = vec![
            (48, Hand::Left, Some(Finger::new(5).unwrap())),
            (60, Hand::Right, Some(Finger::new(1).unwrap())),
        ];
        assert_eq!(
            key_fill(&s, 48, Color32::WHITE, Color32::BLACK, theme),
            theme.lh
        );
        assert_eq!(
            key_fill(&s, 60, Color32::WHITE, Color32::BLACK, theme),
            theme.rh
        );
        s.wrong = Some(60);
        assert_eq!(
            key_fill(&s, 60, Color32::WHITE, Color32::BLACK, theme),
            theme.err
        );
    }
}
