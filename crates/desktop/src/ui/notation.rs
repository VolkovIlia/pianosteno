//! Real staff rendering: two five-line staves, vector clefs, key signature,
//! noteheads, stems, beams, ledger lines and optional fingering. Expected notes
//! are hollow and warning-colored; performed notes keep their hand color. The
//! renderer reads only the current cell, so a long score is never rebuilt.

use super::labels::{hand_label, pitch_name_ru};
use super::theme::Theme;
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use pianosteno_carrier::Cell;
use pianosteno_model::{Finger, Hand, Key, Score};

pub struct StaffContext<'a> {
    pub score: Option<&'a Score>,
    pub expected: Option<&'a Cell>,
    pub cell_index: u64,
    pub active_slot: Option<u32>,
    pub show_fingers: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaffNote {
    pub pitch: u8,
    pub slot: u32,
    pub hand: Hand,
    pub expected: bool,
    pub finger: Option<u8>,
    pub duration_slots: u32,
}

const LINE_GAP: f32 = 7.0;
const STAFF_STEP: f32 = LINE_GAP / 2.0;
/// Diatonic step of E4 (bottom treble line) and G2 (bottom bass line).
const TREBLE_BOTTOM: i32 = 30;
const BASS_BOTTOM: i32 = 18;
const DEGREE: [i32; 12] = [0, 0, 1, 1, 2, 3, 3, 4, 4, 5, 5, 6];

struct StaffLayout {
    left: f32,
    right: f32,
    treble_top: f32,
    treble_bottom: f32,
    bass_top: f32,
    bass_bottom: f32,
}

impl StaffLayout {
    fn new(rect: Rect) -> Self {
        let left = rect.left() + 6.0;
        let right = rect.right() - 6.0;
        let treble_top = rect.top() + 18.0;
        let treble_bottom = treble_top + 4.0 * LINE_GAP;
        let bass_top = treble_bottom + 52.0;
        let bass_bottom = bass_top + 4.0 * LINE_GAP;
        Self {
            left,
            right,
            treble_top,
            treble_bottom,
            bass_top,
            bass_bottom,
        }
    }
}

pub fn diatonic_step(pitch: u8) -> i32 {
    ((pitch / 12) as i32 - 1) * 7 + DEGREE[(pitch % 12) as usize]
}

pub fn draw_staff(ui: &mut egui::Ui, ctx: &StaffContext<'_>) -> egui::Response {
    let theme = Theme::current(ui.ctx());
    let width = ui.available_width().max(240.0);
    let height = 178.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let notes = staff_notes(ctx);
    let layout = StaffLayout::new(rect);

    draw_staff_lines(&painter, &layout, ctx.active_slot, theme);
    draw_staff_marks(&painter, &layout, ctx, theme);

    if notes.is_empty() {
        draw_rest(
            &painter,
            Pos2::new(
                (layout.left + layout.right) / 2.0,
                (layout.treble_top + layout.treble_bottom) / 2.0,
            ),
            theme.muted,
        );
    }

    let mut by_hand: Vec<StaffNote> = notes.clone();
    by_hand.sort_by_key(|n| (n.hand, n.slot, n.pitch));
    for hand in [Hand::Left, Hand::Right] {
        let group: Vec<&StaffNote> = by_hand.iter().filter(|n| n.hand == hand).collect();
        draw_hand(&painter, &group, &layout, theme, ctx.show_fingers);
    }

    response
}

fn draw_staff_lines(
    painter: &egui::Painter,
    layout: &StaffLayout,
    active_slot: Option<u32>,
    theme: Theme,
) {
    if let Some(slot) = active_slot {
        let x = slot_x(layout.left, layout.right, slot);
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(x - 9.0, layout.treble_top - 12.0),
                Pos2::new(x + 9.0, layout.bass_bottom + 12.0),
            ),
            3.0,
            theme.accent.gamma_multiply(0.14),
        );
    }

    let line_stroke = Stroke::new(1.0, theme.muted.gamma_multiply(0.55));
    for (top, bottom) in [
        (layout.treble_top, layout.treble_bottom),
        (layout.bass_top, layout.bass_bottom),
    ] {
        for i in 0..5 {
            let y = top + i as f32 * LINE_GAP;
            painter.line_segment(
                [Pos2::new(layout.left, y), Pos2::new(layout.right, y)],
                line_stroke,
            );
        }
        painter.line_segment(
            [Pos2::new(layout.left, top), Pos2::new(layout.left, bottom)],
            Stroke::new(1.0, theme.line),
        );
        painter.line_segment(
            [
                Pos2::new(layout.right - 3.0, top),
                Pos2::new(layout.right - 3.0, bottom),
            ],
            Stroke::new(1.5, theme.text),
        );
    }
}

fn draw_staff_marks(
    painter: &egui::Painter,
    layout: &StaffLayout,
    ctx: &StaffContext<'_>,
    theme: Theme,
) {
    draw_treble_clef(
        painter,
        layout.left + 14.0,
        layout.treble_bottom,
        theme.text,
    );
    draw_bass_clef(painter, layout.left + 16.0, layout.bass_bottom, theme.text);
    let key = ctx.score.map(|s| s.key).unwrap_or(Key::C);
    let meter = ctx.score.map(|s| s.meter.label());
    let sig_x = draw_key_signature(
        painter,
        key,
        layout.left + 34.0,
        layout.treble_top,
        theme.muted,
    );
    if let Some(label) = meter {
        painter.text(
            Pos2::new(
                sig_x + 12.0,
                (layout.treble_top + layout.treble_bottom) / 2.0,
            ),
            Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(11.0),
            theme.muted,
        );
    }
}

/// Notes read from the current expected cell and the performed score cell.
pub fn staff_notes(ctx: &StaffContext<'_>) -> Vec<StaffNote> {
    let mut out = Vec::new();
    if let Some(cell) = ctx.expected {
        let phase = cell.phase;
        for (slot, pitch) in cell.right.iter().enumerate() {
            out.push(StaffNote {
                pitch: *pitch,
                slot: slot as u32,
                hand: Hand::Right,
                expected: true,
                finger: finger_proposal(*pitch, Hand::Right, phase, slot as u32),
                duration_slots: 1,
            });
        }
        for slot in &cell.left_attacks {
            out.push(StaffNote {
                pitch: cell.bass,
                slot: *slot as u32,
                hand: Hand::Left,
                expected: true,
                finger: Some(5),
                duration_slots: 1,
            });
        }
    }
    if let Some(score) = ctx.score {
        let slots = score.slots_per_cell.max(1);
        for n in &score.notes {
            if n.slot as u64 / slots as u64 != ctx.cell_index {
                continue;
            }
            out.push(StaffNote {
                pitch: n.pitch,
                slot: n.slot % slots,
                hand: n.hand,
                expected: false,
                finger: n.finger.map(Finger::get),
                duration_slots: n.duration_slots,
            });
        }
    }
    out
}

/// Text alternative under the staff; also the accessibility readout and the
/// testable surface of the renderer.
pub fn staff_text_alternative(ctx: &StaffContext<'_>) -> String {
    let notes = staff_notes(ctx);
    if notes.is_empty() {
        return "Ноты: пустой такт (пауза)".into();
    }
    let mut parts: Vec<String> = notes
        .iter()
        .map(|n| {
            format!(
                "{} {}{}",
                hand_label(n.hand),
                pitch_name_ru(n.pitch),
                n.finger.map(|f| format!(" ({f})")).unwrap_or_default()
            )
        })
        .collect();
    parts.sort();
    format!("Ноты: {}", parts.join(", "))
}

/// Reference arpeggio fingering: thumb on the low chord tone, fifth on the
/// upper neighbor, third on the middle. A proposal, never observed technique.
fn finger_proposal(pitch: u8, hand: Hand, phase: u8, slot: u32) -> Option<u8> {
    if hand == Hand::Left {
        return Some(5);
    }
    let base = 60 + (phase as i32 % 4) / 2;
    let diff = pitch as i32 - base;
    Some(match (slot, diff) {
        (0 | 2 | 4, 0) => 1,
        (0 | 2 | 4, 4) => 3,
        (_, 7..=8) => 5,
        (_, 5..=6) => 4,
        (_, 3..=4) => 3,
        _ => 2,
    })
}

fn note_position(layout: &StaffLayout, n: &StaffNote) -> (f32, i32, i32) {
    let (staff_top, bottom_step) = if n.hand == Hand::Left {
        (layout.bass_top, BASS_BOTTOM)
    } else {
        (layout.treble_top, TREBLE_BOTTOM)
    };
    let bottom_y = staff_top + 4.0 * LINE_GAP;
    let step = diatonic_step(n.pitch);
    (
        bottom_y - (step - bottom_step) as f32 * STAFF_STEP,
        step,
        bottom_step,
    )
}

fn draw_hand(
    painter: &egui::Painter,
    notes: &[&StaffNote],
    layout: &StaffLayout,
    theme: Theme,
    show_fingers: bool,
) {
    let mut beams: Vec<&StaffNote> = Vec::new();
    for n in notes {
        draw_staff_note(painter, n, layout, theme, show_fingers);
        if n.duration_slots <= 1 {
            beams.push(n);
        }
    }
    draw_beams(painter, &beams, layout, theme);
}

fn draw_staff_note(
    painter: &egui::Painter,
    n: &StaffNote,
    layout: &StaffLayout,
    theme: Theme,
    show_fingers: bool,
) {
    let (y, step, bottom_step) = note_position(layout, n);
    let x = slot_x(layout.left, layout.right, n.slot);
    let color = if n.expected {
        theme.warn
    } else if n.hand == Hand::Left {
        theme.lh
    } else {
        theme.rh
    };
    draw_ledger(painter, x, y, step, bottom_step, theme);
    draw_notehead(painter, Pos2::new(x, y), color, n.expected, theme);
    let stem_up = step < bottom_step + 4;
    let stem_end = if stem_up { y - 24.0 } else { y + 24.0 };
    let stem_x = if stem_up { x + 5.0 } else { x - 5.0 };
    painter.line_segment(
        [Pos2::new(stem_x, y), Pos2::new(stem_x, stem_end)],
        Stroke::new(1.2, color),
    );
    if show_fingers {
        if let Some(f) = n.finger {
            painter.text(
                Pos2::new(x - 9.0, if stem_up { y + 9.0 } else { y - 9.0 }),
                Align2::CENTER_CENTER,
                f.to_string(),
                egui::FontId::proportional(10.0),
                theme.muted,
            );
        }
    }
}

fn slot_x(left: f32, right: f32, slot: u32) -> f32 {
    let inner = (right - left - 40.0).max(80.0);
    left + 70.0 + (slot.min(5) as f32 + 0.5) * inner / 6.0
}

fn draw_ledger(painter: &egui::Painter, x: f32, y: f32, step: i32, bottom_step: i32, theme: Theme) {
    let stroke = Stroke::new(1.0, theme.muted.gamma_multiply(0.8));
    let mut steps: Vec<i32> = Vec::new();
    if step < bottom_step {
        let mut s = bottom_step - 2;
        while s >= step {
            steps.push(s);
            s -= 2;
        }
    } else if step > bottom_step + 8 {
        let mut s = bottom_step + 10;
        while s <= step {
            steps.push(s);
            s += 2;
        }
    }
    for s in steps {
        let line_y = y + (step - s) as f32 * STAFF_STEP;
        painter.line_segment(
            [Pos2::new(x - 9.0, line_y), Pos2::new(x + 9.0, line_y)],
            stroke,
        );
    }
}

fn draw_rest(painter: &egui::Painter, center: Pos2, color: Color32) {
    painter.rect_filled(
        Rect::from_center_size(Pos2::new(center.x, center.y - 5.0), Vec2::new(14.0, 5.0)),
        1.0,
        color,
    );
}

fn draw_notehead(
    painter: &egui::Painter,
    center: Pos2,
    color: Color32,
    hollow: bool,
    theme: Theme,
) {
    let mut points = Vec::with_capacity(12);
    for i in 0..12 {
        let a = std::f32::consts::TAU * i as f32 / 12.0;
        let (s, c) = a.sin_cos();
        let rx = 5.6;
        let ry = 4.0;
        let rot = -0.32f32;
        let x = c * rx;
        let y = s * ry;
        points.push(Pos2::new(
            center.x + x * rot.cos() - y * rot.sin(),
            center.y + x * rot.sin() + y * rot.cos(),
        ));
    }
    if hollow {
        painter.add(egui::Shape::convex_polygon(
            points.clone(),
            theme.bg.gamma_multiply(0.6),
            Stroke::new(1.6, color),
        ));
    } else {
        painter.add(egui::Shape::convex_polygon(
            points,
            color,
            Stroke::new(1.0, color),
        ));
    }
}

fn draw_beams(painter: &egui::Painter, notes: &[&StaffNote], layout: &StaffLayout, theme: Theme) {
    let mut i = 0;
    while i + 1 < notes.len() {
        let a = notes[i];
        let b = notes[i + 1];
        if a.slot / 2 == b.slot / 2 && a.slot != b.slot {
            let ya = note_position(layout, a).0;
            let yb = note_position(layout, b).0;
            let xa = slot_x(layout.left, layout.right, a.slot);
            let xb = slot_x(layout.left, layout.right, b.slot);
            let top = ya.min(yb) - 24.0;
            painter.line_segment(
                [Pos2::new(xa + 5.0, top), Pos2::new(xb + 5.0, top)],
                Stroke::new(2.2, theme.rh),
            );
            i += 2;
        } else {
            i += 1;
        }
    }
}

fn draw_treble_clef(painter: &egui::Painter, x: f32, bottom: f32, color: Color32) {
    // A spiral plus a vertical stroke: a vector clef, not a missing font glyph.
    let stroke = Stroke::new(1.6, color);
    let center = Pos2::new(x, bottom - 2.2 * LINE_GAP);
    let mut last = center;
    for i in 1..=28 {
        let t = i as f32 / 28.0;
        let a = t * std::f32::consts::TAU * 1.6;
        let r = 1.0 + t * 5.5;
        let p = Pos2::new(center.x + a.cos() * r, center.y + a.sin() * r);
        painter.line_segment([last, p], stroke);
        last = p;
    }
    painter.line_segment(
        [
            Pos2::new(x + 4.0, bottom - 4.6 * LINE_GAP),
            Pos2::new(x + 4.0, bottom + 1.4 * LINE_GAP),
        ],
        stroke,
    );
}

fn draw_bass_clef(painter: &egui::Painter, x: f32, bottom: f32, color: Color32) {
    let stroke = Stroke::new(2.0, color);
    let center = Pos2::new(x, bottom - 1.0 * LINE_GAP);
    let mut last = Pos2::new(center.x + 4.5, center.y - 6.0);
    for i in 1..=20 {
        let t = i as f32 / 20.0;
        let a = t * std::f32::consts::PI * 1.5;
        let p = Pos2::new(
            center.x + a.sin() * 5.0,
            center.y - 6.0 + a.cos() * -7.0 + t * 14.0,
        );
        painter.line_segment([last, p], stroke);
        last = p;
    }
    painter.circle_filled(Pos2::new(center.x + 8.0, center.y - 2.0), 1.6, color);
    painter.circle_filled(Pos2::new(center.x + 8.0, center.y + 5.0), 1.6, color);
}

/// Data-driven key signature: sharps/flats placed in staff order. The
/// reference profile is C major, so nothing is drawn there.
fn draw_key_signature(painter: &egui::Painter, key: Key, x: f32, top: f32, color: Color32) -> f32 {
    let fifths = key.fifths();
    let sharp_steps = [38, 35, 39, 36, 33, 37, 34];
    let flat_steps = [34, 37, 33, 36, 32, 35, 31];
    let count = fifths.unsigned_abs() as usize;
    for i in 0..count.min(7) {
        let step = if fifths > 0 {
            sharp_steps[i]
        } else {
            flat_steps[i]
        };
        let y = top + 4.0 * LINE_GAP - (step - TREBLE_BOTTOM) as f32 * STAFF_STEP;
        painter.text(
            Pos2::new(x + i as f32 * 6.0, y),
            Align2::CENTER_CENTER,
            if fifths > 0 { "#" } else { "b" },
            egui::FontId::proportional(12.0),
            color,
        );
    }
    x + count.min(7) as f32 * 6.0 + 10.0
}

#[cfg(test)]
#[path = "notation_tests.rs"]
mod tests;
