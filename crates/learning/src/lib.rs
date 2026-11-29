//! Pedagogical evidence and spaced retrieval. This crate never infers finger
//! identity, posture, or tension from MIDI. Those require teacher/camera
//! evidence or remain unknown.

use pianosteno_model::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Skill {
    PitchAccuracy,
    Rhythm,
    Articulation,
    DynamicControl,
    ChordEvenness,
    Coordination,
    ScaleFingering,
    PositionShifts,
    VoiceLeading,
    SightReading,
    MotorRecall,
}

impl Skill {
    pub fn all() -> [Skill; 11] {
        [
            Skill::PitchAccuracy,
            Skill::Rhythm,
            Skill::Articulation,
            Skill::DynamicControl,
            Skill::ChordEvenness,
            Skill::Coordination,
            Skill::ScaleFingering,
            Skill::PositionShifts,
            Skill::VoiceLeading,
            Skill::SightReading,
            Skill::MotorRecall,
        ]
    }
    pub fn label(self) -> &'static str {
        match self {
            Skill::PitchAccuracy => "pitch_accuracy",
            Skill::Rhythm => "rhythm",
            Skill::Articulation => "articulation",
            Skill::DynamicControl => "dynamic_control",
            Skill::ChordEvenness => "chord_evenness",
            Skill::Coordination => "coordination",
            Skill::ScaleFingering => "scale_fingering",
            Skill::PositionShifts => "position_shifts",
            Skill::VoiceLeading => "voice_leading",
            Skill::SightReading => "sight_reading",
            Skill::MotorRecall => "motor_recall",
        }
    }
    /// MIDI cannot identify the finger used or the hand's posture. These skills
    /// need external observation with its own reliability.
    pub fn requires_external_evidence(self) -> bool {
        matches!(
            self,
            Skill::ScaleFingering | Skill::PositionShifts | Skill::VoiceLeading
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSource {
    MidiObserved,
    Teacher,
    CameraValidated,
    SelfReport,
    Simulator,
}

impl EvidenceSource {
    /// 0..=1 reliability weight. Simulator evidence is not technique evidence.
    pub fn reliability(self) -> f64 {
        match self {
            EvidenceSource::MidiObserved => 0.8,
            EvidenceSource::Teacher => 1.0,
            EvidenceSource::CameraValidated => 0.7,
            EvidenceSource::SelfReport => 0.25,
            EvidenceSource::Simulator => 0.0,
        }
    }
    pub fn is_technique_evidence(self) -> bool {
        matches!(
            self,
            EvidenceSource::Teacher | EvidenceSource::CameraValidated
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillState {
    pub skill: Skill,
    pub profile: String,
    pub alpha: f64,
    pub beta: f64,
    pub samples: u64,
    pub last_us: Option<u64>,
    /// Next review interval in microseconds.
    pub interval_us: u64,
    pub due_us: Option<u64>,
    pub max_comfortable_bpm: Option<u16>,
}

impl SkillState {
    pub fn new(skill: Skill, profile: impl Into<String>) -> Self {
        SkillState {
            skill,
            profile: profile.into(),
            alpha: 1.0,
            beta: 1.0,
            samples: 0,
            last_us: None,
            interval_us: 86_400_000_000, // 1 day
            due_us: None,
            max_comfortable_bpm: None,
        }
    }
    pub fn mastery(&self) -> f64 {
        self.alpha / (self.alpha + self.beta)
    }
    pub fn variance(&self) -> f64 {
        let n = self.alpha + self.beta;
        (self.alpha * self.beta) / (n * n * (n + 1.0))
    }
    pub fn stddev(&self) -> f64 {
        self.variance().sqrt()
    }
    /// Normal approximation to the Beta credible interval, clamped to [0,1].
    /// The interval narrows with evidence; it is not a proof of mastery.
    pub fn credible_interval_95(&self) -> (f64, f64) {
        let m = self.mastery();
        let d = 1.96 * self.stddev();
        ((m - d).max(0.0), (m + d).min(1.0))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LearningState {
    pub profile: String,
    pub skills: BTreeMap<Skill, SkillState>,
}

impl LearningState {
    pub fn new(profile: impl Into<String>) -> Self {
        let profile = profile.into();
        let mut skills = BTreeMap::new();
        for s in Skill::all() {
            skills.insert(s, SkillState::new(s, profile.clone()));
        }
        LearningState { profile, skills }
    }

    pub fn get(&self, s: Skill) -> &SkillState {
        self.skills.get(&s).expect("all skills initialized")
    }

    /// Update with a quality q in [0,1] and an evidence source. Invalid
    /// evidence is an error, never silently upgraded.
    pub fn observe(
        &mut self,
        skill: Skill,
        quality: f64,
        source: EvidenceSource,
        now_us: u64,
        tempo_bpm: Option<u16>,
    ) -> Result<()> {
        if !(0.0..=1.0).contains(&quality) || !quality.is_finite() {
            return Err(Error::Validation(format!(
                "quality out of range: {quality}"
            )));
        }
        if source == EvidenceSource::Simulator {
            return Err(Error::Validation(
                "simulator events cannot update technique evidence".into(),
            ));
        }
        if skill.requires_external_evidence() && !source.is_technique_evidence() {
            return Err(Error::Validation(format!(
                "{} requires teacher or validated camera evidence, got {source:?}",
                skill.label()
            )));
        }
        let w = source.reliability();
        if w == 0.0 {
            return Err(Error::Validation("zero-reliability evidence".into()));
        }
        let st = self.skills.get_mut(&skill).expect("initialized");
        st.alpha += w * quality;
        st.beta += w * (1.0 - quality);
        st.samples += 1;
        st.last_us = Some(now_us);
        // Spaced retrieval: success lengthens, failure resets to one day.
        if quality >= 0.8 {
            st.interval_us = (st.interval_us.saturating_mul(2)).min(60 * 86_400_000_000);
        } else if quality < 0.6 {
            st.interval_us = 86_400_000_000;
        }
        st.due_us = Some(now_us.saturating_add(st.interval_us));
        if let Some(bpm) = tempo_bpm {
            if quality >= 0.7 {
                st.max_comfortable_bpm = Some(st.max_comfortable_bpm.unwrap_or(0).max(bpm));
            }
        }
        Ok(())
    }

    pub fn due(&self, now_us: u64) -> Vec<SkillState> {
        let mut v: Vec<SkillState> = self
            .skills
            .values()
            .filter(|s| s.due_us.map(|d| d <= now_us).unwrap_or(false))
            .cloned()
            .collect();
        v.sort_by_key(|s| (s.due_us.unwrap_or(0), s.skill));
        v
    }

    pub fn weakest(&self) -> Vec<SkillState> {
        let mut v: Vec<SkillState> = self.skills.values().cloned().collect();
        v.sort_by(|a, b| {
            a.mastery()
                .partial_cmp(&b.mastery())
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.skill.cmp(&b.skill))
        });
        v
    }

    /// Deterministic practice selection: all due skills, then one weakest
    /// untaught skill, with a bounded batch. No max-tempo forcing.
    pub fn select_practice(&self, now_us: u64, limit: usize) -> Vec<PracticeItem> {
        let mut out: Vec<PracticeItem> = self
            .due(now_us)
            .into_iter()
            .map(|s| PracticeItem {
                skill: s.skill,
                reason: PracticeReason::Due,
                mastery: s.mastery(),
                interval_us: s.interval_us,
                max_comfortable_bpm: s.max_comfortable_bpm,
            })
            .collect();
        if out.len() < limit {
            for s in self.weakest() {
                if s.samples == 0 && out.len() < limit {
                    out.push(PracticeItem {
                        skill: s.skill,
                        reason: PracticeReason::New,
                        mastery: s.mastery(),
                        interval_us: s.interval_us,
                        max_comfortable_bpm: s.max_comfortable_bpm,
                    });
                }
            }
        }
        out.truncate(limit);
        out
    }

    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self).map_err(|e| Error::Serialization(e.to_string()))
    }
    pub fn from_json(s: &str) -> Result<Self> {
        serde_json::from_str(s).map_err(|e| Error::Serialization(e.to_string()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PracticeReason {
    Due,
    New,
    Weak,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PracticeItem {
    pub skill: Skill,
    pub reason: PracticeReason,
    pub mastery: f64,
    pub interval_us: u64,
    pub max_comfortable_bpm: Option<u16>,
}

/// Curriculum stages from the specification. Prerequisites are checked by
/// `stage_ready`; they are not a claim of conservatory equivalence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    L0,
    L1,
    L2,
    L3,
    L4,
    L5,
}

impl Stage {
    pub fn skills(self) -> &'static [Skill] {
        match self {
            Stage::L0 => &[Skill::PitchAccuracy, Skill::Rhythm],
            Stage::L1 => &[Skill::PitchAccuracy, Skill::Rhythm, Skill::Coordination],
            Stage::L2 => &[
                Skill::Articulation,
                Skill::DynamicControl,
                Skill::MotorRecall,
            ],
            Stage::L3 => &[
                Skill::ChordEvenness,
                Skill::PositionShifts,
                Skill::ScaleFingering,
            ],
            Stage::L4 => &[Skill::VoiceLeading, Skill::SightReading],
            Stage::L5 => &[Skill::SightReading, Skill::VoiceLeading],
        }
    }
    pub fn prerequisite(self) -> Option<Stage> {
        match self {
            Stage::L0 => None,
            Stage::L1 => Some(Stage::L0),
            Stage::L2 => Some(Stage::L1),
            Stage::L3 => Some(Stage::L2),
            Stage::L4 => Some(Stage::L3),
            Stage::L5 => Some(Stage::L4),
        }
    }
}

pub fn stage_ready(state: &LearningState, stage: Stage, threshold: f64) -> bool {
    match stage.prerequisite() {
        None => true,
        Some(p) => p
            .skills()
            .iter()
            .all(|s| state.get(*s).mastery() >= threshold),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midi_cannot_claim_fingering() {
        let mut s = LearningState::new("R3");
        assert!(s
            .observe(
                Skill::ScaleFingering,
                0.9,
                EvidenceSource::MidiObserved,
                0,
                None
            )
            .is_err());
        assert!(s
            .observe(Skill::ScaleFingering, 0.9, EvidenceSource::Teacher, 0, None)
            .is_ok());
    }

    #[test]
    fn simulator_cannot_update_technique() {
        let mut s = LearningState::new("R3");
        assert!(s
            .observe(
                Skill::PitchAccuracy,
                0.9,
                EvidenceSource::Simulator,
                0,
                None
            )
            .is_err());
    }

    #[test]
    fn success_lengthens_interval_and_raises_mastery() {
        let mut s = LearningState::new("R3");
        let before = s.get(Skill::Rhythm).mastery();
        let i0 = s.get(Skill::Rhythm).interval_us;
        s.observe(
            Skill::Rhythm,
            0.9,
            EvidenceSource::MidiObserved,
            10,
            Some(72),
        )
        .unwrap();
        assert!(s.get(Skill::Rhythm).mastery() > before);
        assert!(s.get(Skill::Rhythm).interval_us > i0);
        assert_eq!(s.get(Skill::Rhythm).max_comfortable_bpm, Some(72));
    }

    #[test]
    fn failure_resets_interval() {
        let mut s = LearningState::new("R3");
        for i in 0..3 {
            s.observe(Skill::Rhythm, 0.95, EvidenceSource::MidiObserved, i, None)
                .unwrap();
        }
        s.observe(Skill::Rhythm, 0.2, EvidenceSource::MidiObserved, 10, None)
            .unwrap();
        assert_eq!(s.get(Skill::Rhythm).interval_us, 86_400_000_000);
    }

    #[test]
    fn scheduler_is_deterministic() {
        let mut s = LearningState::new("R3");
        s.observe(Skill::Rhythm, 0.9, EvidenceSource::MidiObserved, 0, None)
            .unwrap();
        let a = s.select_practice(10 * 86_400_000_000, 3);
        let b = s.select_practice(10 * 86_400_000_000, 3);
        assert_eq!(a, b);
        assert!(!a.is_empty());
    }

    #[test]
    fn credible_interval_narrows() {
        let mut s = LearningState::new("R3");
        let (a0, b0) = s.get(Skill::Rhythm).credible_interval_95();
        for i in 0..20 {
            s.observe(Skill::Rhythm, 0.9, EvidenceSource::MidiObserved, i, None)
                .unwrap();
        }
        let (a1, b1) = s.get(Skill::Rhythm).credible_interval_95();
        assert!(b1 - a1 < b0 - a0);
    }

    #[test]
    fn json_roundtrip() {
        let mut s = LearningState::new("R3");
        s.observe(
            Skill::Rhythm,
            0.9,
            EvidenceSource::MidiObserved,
            42,
            Some(80),
        )
        .unwrap();
        let j = s.to_json().unwrap();
        assert_eq!(LearningState::from_json(&j).unwrap(), s);
    }
}
