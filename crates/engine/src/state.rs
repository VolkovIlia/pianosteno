//! Persistent and emitted descriptions of the engine's public contract.

use pianosteno_carrier::CarrierKind;
use pianosteno_model::{
    Action, Error, GestureSignature, Result, SourceCaps, TimingMode, TokenKind,
};
use pianosteno_stenocode::DecodeMode;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineState {
    Idle,
    AwaitCell,
    Collecting,
    Recovery,
    Finished,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RejectReason {
    OutOfWindow {
        slot: i64,
        deviation_us: i64,
    },
    MissingCell {
        expected: u64,
        observed: u64,
    },
    LateEvent {
        cell: u64,
        current: u64,
    },
    UnknownSignature {
        observed: String,
    },
    DuplicateOnset {
        slot: u32,
        pitch: u8,
    },
    Decoder {
        message: String,
        code: String,
    },
    Lifecycle {
        message: String,
    },
    NoSession,
    AlreadyFinished,
    TempoChangeRequiresBoundary,
    SourceFiltered,
    /// The musical grid and the text parser disagree; nothing is committed.
    PhaseMismatch {
        musical: u8,
        parser: u8,
    },
    /// `max_cells` reached: the session is terminal.
    SessionLimit {
        cells: u64,
    },
    /// Strict retry cannot rebase: the requested instant precedes the grid.
    CannotResync {
        cell: u64,
        now_us: u64,
    },
    /// The transport queue dropped events; the source is untrustworthy.
    QueueOverflow {
        source: u16,
    },
    /// A sequence number repeated or went backwards.
    StaleSequence {
        source: u16,
        seq: u64,
        expected: u64,
    },
    /// The source stopped delivering (disconnect, driver error).
    SourceFault {
        source: u16,
        message: String,
    },
    /// A session command could not be applied (invalid config, bad tempo).
    Config {
        message: String,
    },
}

impl fmt::Display for RejectReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// One attack as the transport delivered it. Duplicates are recorded, not
/// collapsed: they are measurements, never invented.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedAttack {
    pub slot: u32,
    pub pitch: u8,
    pub t_us: u64,
    pub velocity: u8,
}

/// What one accepted cell actually measured against its expected gesture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellObservation {
    pub cell: u64,
    pub phase: u8,
    pub digit: u8,
    pub expected: GestureSignature,
    pub observed: Vec<ObservedAttack>,
    pub origin_us: u64,
    pub slot_us: u64,
    pub caps: SourceCaps,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EngineEffect {
    StateChanged {
        state: EngineState,
    },
    CellAccepted {
        cell: u64,
        phase: u8,
        digit: u8,
        observed: String,
    },
    /// Measured attacks of an accepted cell, emitted immediately before
    /// `CellAccepted`. Read-only: it never changes text or phase.
    CellObservation(CellObservation),
    CellRejected {
        cell: u64,
        phase: u8,
        reason: RejectReason,
        observed: String,
    },
    /// Text insertion or explicit editor control. The caller applies it.
    Text {
        action: Action,
        outline: String,
        token_kind: TokenKind,
    },
    Pending {
        outline: String,
        phase: u8,
    },
    Finished {
        outline_len: usize,
    },
    RecoveryRequired {
        reason: RejectReason,
    },
    /// The pending token was rolled back to `to_cell`; committed text is kept.
    RolledBack {
        to_cell: u64,
        to_phase: u8,
    },
    /// `max_cells` reached; the session is terminal and accepts no more cells.
    SessionLimit {
        cells: u64,
    },
    /// A transport event was dropped because its sequence was not fresh.
    StaleEvent {
        seq: u64,
    },
    Snapshot(EngineSnapshot),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineSnapshot {
    pub state: EngineState,
    pub phase: u8,
    pub cell_index: u64,
    pub pending: String,
    pub bpm: u16,
    pub slot_us: u64,
    pub timing: TimingMode,
    pub recovery: Option<RejectReason>,
    pub accepted_cells: u64,
    pub rejected_cells: u64,
    pub text_actions: u64,
    pub caps: SourceCaps,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineConfig {
    pub carrier: CarrierKind,
    pub timing: TimingMode,
    pub bpm: u16,
    pub clock_window_us: u64,
    pub count_in_beats: u8,
    pub source_filter: Option<u16>,
    pub max_cells: u64,
    pub decode_mode: DecodeMode,
}

impl EngineConfig {
    pub fn strict(kind: CarrierKind, bpm: u16) -> Self {
        Self {
            carrier: kind,
            timing: TimingMode::Strict,
            bpm,
            clock_window_us: 45_000,
            count_in_beats: 0,
            source_filter: None,
            max_cells: 100_000,
            decode_mode: DecodeMode::V1,
        }
    }
    pub fn elastic(kind: CarrierKind, bpm: u16) -> Self {
        Self {
            timing: TimingMode::Elastic,
            ..Self::strict(kind, bpm)
        }
    }
    pub fn validate(&self) -> Result<()> {
        if self.bpm == 0 {
            return Err(Error::Validation("bpm must be positive".into()));
        }
        if self.clock_window_us == 0 {
            return Err(Error::Validation("clock window must be positive".into()));
        }
        if self.max_cells == 0 {
            return Err(Error::Validation("max_cells must be positive".into()));
        }
        Ok(())
    }
}
