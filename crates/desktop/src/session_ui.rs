//! Plan/lesson/transcription actions and the derived expected-cell view model.
//! All text changes still come from `EngineEffect::Text` only.

use crate::catalog::CatalogEntry;
use crate::lessons::LESSONS;
use crate::plan::Plan;
use crate::ui::StatusKind;
use crate::PianoStenoApp;
use pianosteno_carrier::Cell;
use pianosteno_model::{Finger, Hand, Phase};

impl PianoStenoApp {
    pub(crate) fn pending_token(&self) -> bool {
        !self.snapshot.pending.is_empty()
            && self.snapshot.state != pianosteno_engine::EngineState::Finished
    }

    /// Prepare an exact plan; refuses while a token is partially played.
    pub(crate) fn prepare_plan(&mut self, mut plan: Plan, label: String) -> bool {
        if self.pending_token() {
            self.ui.set_status(
                StatusKind::Warn,
                "Сначала завершите или отмените текущий жест.",
            );
            return false;
        }
        if plan.is_empty() {
            self.ui
                .set_status(StatusKind::Warn, "Пустой жест: нечего готовить.");
            return false;
        }
        plan.start_phase = self.snapshot.phase;
        plan.start_cell = self.snapshot.cell_index;
        self.ui.plan_digits.clear();
        self.ui.off_plan = false;
        self.ui.plan = Some(plan);
        self.ui.set_status(
            StatusKind::Info,
            format!("Подготовлено: {label}. Играет только пользователь."),
        );
        true
    }

    pub(crate) fn prepare_text_plan(&mut self, text: &str) -> bool {
        if text.is_empty() {
            self.ui
                .set_status(StatusKind::Warn, "Введите текст или выберите жест.");
            return false;
        }
        match Plan::from_text(&self.codec, text, self.snapshot.phase) {
            Ok(plan) => {
                let cells = plan.len();
                self.prepare_plan(plan, format!("{text:?} · {cells} ячеек"))
            }
            Err(e) => {
                self.ui
                    .set_status(StatusKind::Error, format!("План не построен: {e}"));
                false
            }
        }
    }

    pub(crate) fn prepare_entry_plan(&mut self, entry: &CatalogEntry) -> bool {
        let plan = Plan::from_entry(entry, self.snapshot.phase);
        self.prepare_plan(
            plan,
            format!(
                "{} ({})",
                crate::ui::labels::literal_display(&entry.literal),
                entry.code
            ),
        )
    }

    pub(crate) fn prepare_lesson(&mut self, idx: usize) -> bool {
        let Some(lesson) = LESSONS.get(idx) else {
            return false;
        };
        self.ui.lesson = idx;
        match Plan::from_text(&self.codec, lesson.target, self.snapshot.phase) {
            Ok(plan) => self.prepare_plan(plan, format!("урок «{}»", lesson.title)),
            Err(e) => {
                self.ui
                    .set_status(StatusKind::Error, format!("Урок не закодирован: {e}"));
                false
            }
        }
    }

    pub(crate) fn expected_cell(&self) -> Option<Cell> {
        let plan = self.ui.plan.as_ref()?;
        let inside = self.ui.plan_digits.len();
        plan.expected_cell(inside, &self.carrier)
    }

    pub(crate) fn expected_phase(&self) -> u8 {
        self.ui
            .plan
            .as_ref()
            .map(|p| p.phase_at(self.ui.plan_digits.len()))
            .unwrap_or(self.snapshot.phase)
    }

    /// Expected pitches with a finger proposal. The proposal is never treated
    /// as observed technique.
    pub(crate) fn expected_keys(&self) -> Vec<(u8, Hand, Option<Finger>)> {
        let Some(cell) = self.expected_cell() else {
            return Vec::new();
        };
        let phase = cell.phase;
        let mut out = Vec::new();
        for (slot, pitch) in cell.right.iter().enumerate() {
            let f = self
                .carrier
                .rh_finger(phase, *pitch)
                .and_then(|f| Finger::new(f).ok());
            out.push((*pitch, Hand::Right, f));
            let _ = slot;
        }
        for slot in &cell.left_attacks {
            out.push((cell.bass, Hand::Left, Finger::new(5).ok()));
            let _ = slot;
        }
        out
    }

    pub(crate) fn plan_progress(&self) -> Option<(usize, usize, usize)> {
        let plan = self.ui.plan.as_ref()?;
        let accepted = self.ui.plan_digits.len().min(plan.len());
        Some((accepted, plan.len(), plan.start_cell as usize))
    }

    pub(crate) fn on_cell_accepted_plan(&mut self, digit: u8) {
        let Some(plan) = self.ui.plan.as_ref() else {
            return;
        };
        let idx = self.ui.plan_digits.len();
        let expected = plan.expected_digit(idx).map(|c| c.to_ascii_uppercase());
        let total = plan.len();
        let hex = char::from_digit(digit as u32, 16)
            .unwrap()
            .to_ascii_uppercase();
        let Some(expected) = expected else {
            return;
        };
        let mismatch = expected != hex;
        self.ui.plan_digits.push(hex);
        if mismatch {
            self.ui.off_plan = true;
            self.ui.set_status(
                StatusKind::Warn,
                "Сыграно другое; текст не исправляется автоматически.",
            );
        } else if total == self.ui.plan_digits.len() {
            self.ui
                .set_status(StatusKind::Info, "Жест завершён. Текст записан движком.");
        }
    }

    pub(crate) fn on_rolled_back(&mut self, to_cell: u64) {
        let Some(plan) = self.ui.plan.as_ref() else {
            return;
        };
        let inside = to_cell.saturating_sub(plan.start_cell) as usize;
        let keep = inside.min(plan.len());
        self.ui.plan_digits.truncate(keep);
        self.ui.off_plan = !plan.matches_prefix(&self.ui.plan_digits);
    }

    /// Undo/backspace invalidates the prepared plan; the next prepare starts at
    /// the engine's current phase. Committed text is preserved.
    pub(crate) fn invalidate_plan_for_edit(&mut self, reason: &str) {
        if self.ui.plan.take().is_some() {
            self.ui.plan_digits.clear();
            self.ui.off_plan = false;
            self.ui.set_status(
                StatusKind::Info,
                format!("{reason} План сброшен: продолжите с текущего места."),
            );
        }
    }

    pub(crate) fn reset_exercise(&mut self) {
        self.ui.plan = None;
        self.ui.plan_digits.clear();
        self.ui.off_plan = false;
        self.ui.transcript_started = None;
        self.release_all_held("");
        self.send(pianosteno_engine::SessionCommand::CancelPending);
        self.reset_music();
        self.ui
            .set_status(StatusKind::Info, "Упражнение сброшено. Текст сохранён.");
    }

    pub(crate) fn current_digit_label(&self) -> Option<String> {
        let plan = self.ui.plan.as_ref()?;
        plan.expected_digit(self.ui.plan_digits.len())
            .map(|c| c.to_string())
    }

    pub(crate) fn phase_pill(&self) -> String {
        let (label, function) =
            pianosteno_engine::phase_label(Phase::new(self.expected_phase()).unwrap_or(Phase(0)));
        format!(
            "До мажор · 3/4 · {label} · {}",
            match function {
                pianosteno_model::HarmonicFunction::Tonic => "Тоника",
                pianosteno_model::HarmonicFunction::Subdominant => "Субдоминанта",
                pianosteno_model::HarmonicFunction::Dominant => "Доминанта",
                pianosteno_model::HarmonicFunction::TonicClose => "Тоника (закрытие)",
            }
        )
    }
}
