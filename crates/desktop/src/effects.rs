//! Engine effect application: text, score mirror, observations and recovery.
//! The app never steps the engine; this module only consumes published effects.

use crate::load::engine_config;
use crate::ui::StatusKind;
use crate::PianoStenoApp;
use pianosteno_engine::{Engine, EngineEffect, SessionCommand};
use pianosteno_model::Action;

impl PianoStenoApp {
    pub(crate) fn apply_score(
        &mut self,
        reset: bool,
        rolled_back_to: Option<u64>,
        delta: Vec<pianosteno_model::ScoreNote>,
    ) {
        if reset {
            self.score = None;
        }
        if let Some(to_cell) = rolled_back_to {
            let slots = self.profile.slots_per_cell() as u32;
            let cutoff = u32::try_from(to_cell)
                .ok()
                .and_then(|c| c.checked_mul(slots))
                .unwrap_or(u32::MAX);
            if let Some(score) = self.score.as_mut() {
                score.notes.retain(|n| n.slot < cutoff);
                if score.notes.is_empty() {
                    self.score = None;
                }
            }
        }
        if delta.is_empty() {
            return;
        }
        if self.score.is_none() {
            self.score = Some(
                Engine::new(
                    engine_config(self.profile, self.ui.settings.bpm, self.runtime.source().0),
                    self.lexicon.clone(),
                )
                .map(|e| e.empty_score())
                .unwrap_or_else(|_| unreachable!("config was valid at startup")),
            );
        }
        if let Some(score) = self.score.as_mut() {
            score.notes.extend(delta);
        }
    }

    pub(crate) fn apply(&mut self, effects: Vec<EngineEffect>) {
        for e in effects {
            self.stats.on_effect(&e);
            self.apply_effect(e);
        }
        self.flush_pending();
    }

    pub(crate) fn apply_effect(&mut self, e: EngineEffect) {
        match e {
            EngineEffect::CellObservation(obs) => self.apply_observation(obs),
            EngineEffect::Text {
                action, outline, ..
            } => self.apply_text_effect(action, outline),
            EngineEffect::CellAccepted {
                digit, cell, phase, ..
            } => self.apply_accepted(digit, cell, phase),
            EngineEffect::CellRejected { reason, .. } => self.apply_rejected(reason),
            EngineEffect::RecoveryRequired { reason } => self.apply_recovery(reason),
            EngineEffect::RolledBack { to_cell, to_phase } => {
                self.apply_rollback(to_cell, to_phase)
            }
            EngineEffect::Finished { .. } => self.ui.set_status(
                StatusKind::Info,
                "Партитура завершена. Текст записан; фаза остаётся продвинутой.",
            ),
            EngineEffect::Pending { outline, phase } => self.ui.set_status(
                StatusKind::Info,
                format!("Ожидает {outline} · фаза {phase}"),
            ),
            EngineEffect::SessionLimit { cells } => self.ui.set_status(
                StatusKind::Warn,
                format!("Достигнут лимит сессии: {cells} ячеек; ввод остановлен."),
            ),
            EngineEffect::StaleEvent { seq } => self.ui.set_status(
                StatusKind::Warn,
                format!("Отброшено устаревшее событие {seq}"),
            ),
            EngineEffect::StateChanged { .. } | EngineEffect::Snapshot(_) => {}
        }
    }

    pub(crate) fn apply_accepted(&mut self, digit: u8, cell: u64, phase: u8) {
        self.last_cell = Some(cell);
        self.on_cell_accepted_plan(digit);
        self.ui.set_status(
            StatusKind::Info,
            format!("Принята ячейка {cell} · фаза {phase} · цифра {digit:X}"),
        );
    }

    pub(crate) fn apply_rejected(&mut self, reason: pianosteno_engine::RejectReason) {
        self.ui
            .set_status(StatusKind::Warn, format!("Жест отклонён: {reason}"));
    }

    pub(crate) fn apply_recovery(&mut self, reason: pianosteno_engine::RejectReason) {
        self.recovery = Some(reason.clone());
        self.ui.set_status(
            StatusKind::Warn,
            format!("Требуется восстановление: {reason}"),
        );
    }

    pub(crate) fn apply_rollback(&mut self, to_cell: u64, to_phase: u8) {
        self.on_rolled_back(to_cell);
        self.last_cell = to_cell.checked_sub(1);
        self.ui.set_status(
            StatusKind::Warn,
            format!("Откат к ячейке {to_cell}, фаза {to_phase}; текст сохранён."),
        );
    }

    pub(crate) fn apply_observation(&mut self, obs: pianosteno_engine::CellObservation) {
        let updates = self.stats.on_observation(&obs);
        if !updates.is_empty() {
            let now = self.now().0;
            let bpm = self.ui.settings.bpm;
            let errors =
                crate::practice_metrics::apply_learning(&mut self.learning, &updates, now, bpm);
            if !errors.is_empty() {
                self.ui.set_status(StatusKind::Warn, errors.join("; "));
            }
        }
        self.ui.last_observed = Some(obs);
    }

    pub(crate) fn apply_text_effect(&mut self, action: Action, outline: String) {
        if let Err(err) = self.apply_doc(action) {
            self.ui.set_status(
                StatusKind::Error,
                format!("editor rejected {outline}: {err}"),
            );
        }
    }

    pub(crate) fn reset_music(&mut self) {
        self.score = None;
        self.last_cell = None;
        self.recovery = None;
        self.ui.plan = None;
        self.ui.plan_digits.clear();
        self.ui.off_plan = false;
        self.send(SessionCommand::Reset);
        self.ui
            .set_status(StatusKind::Info, "Музыка сброшена. Текст сохранён.");
    }

    /// Apply tempo/timing/count-in by rebuilding at a boundary. Text, notes
    /// already committed and the document are preserved.
    pub(crate) fn apply_engine_settings(&mut self) {
        let mut config = engine_config(self.profile, self.ui.settings.bpm, self.runtime.source().0);
        config.timing = self.ui.settings.timing;
        config.count_in_beats = self.ui.settings.count_in_beats;
        self.send(SessionCommand::Rebuild {
            config: Box::new(config),
            lexicon: Box::new(self.lexicon.clone()),
        });
        self.score = None;
        self.recovery = None;
        self.ui.plan = None;
        self.ui.plan_digits.clear();
        self.ui.off_plan = false;
        self.meta.timing = self.ui.settings.timing;
        self.meta.bpm = self.ui.settings.bpm;
        self.meta.generation = self.generation;
        self.ui.set_status(
            StatusKind::Info,
            format!(
                "Сетка {:?} · {} bpm · отсчёт {}; текст сохранён.",
                self.ui.settings.timing, self.ui.settings.bpm, self.ui.settings.count_in_beats
            ),
        );
    }

    pub(crate) fn resync_engine(&mut self) {
        let mut config = engine_config(self.profile, self.ui.settings.bpm, self.runtime.source().0);
        config.timing = self.ui.settings.timing;
        config.count_in_beats = self.ui.settings.count_in_beats;
        self.send(SessionCommand::Rebuild {
            config: Box::new(config),
            lexicon: Box::new(self.lexicon.clone()),
        });
    }
}
