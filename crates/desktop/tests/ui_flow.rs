//! Native end-to-end flows through the real app, worker and engine. No
//! screenshot substitute and no mocked engine: every assertion reads the
//! document the engine actually wrote.

use pianosteno_desktop::test_support::Harness;
use pianosteno_desktop::ui::shell::Page;

fn harness() -> (Harness, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path().to_path_buf());
    (h, dir)
}

#[test]
fn lesson_target_text_is_exact() {
    let (mut h, _dir) = harness();
    assert!(h.prepare_lesson(2), "lesson plan prepared");
    assert!(h.play_plan(), "the whole plan is accepted");
    assert_eq!(h.doc_text(), "я не знаю.");
}

#[test]
fn free_writing_oov_word_goes_through_unicode_literals() {
    let (mut h, _dir) = harness();
    let word = "щъюэ";
    assert!(h.prepare_text(word));
    assert!(h.play_plan());
    assert_eq!(h.doc_text(), word, "OOV scalars use the F1 reserve");
}

#[test]
fn search_only_prepares_and_never_commits() {
    let (mut h, _dir) = harness();
    let hits = h.search("я");
    assert!(!hits.is_empty());
    assert!(h.prepare_selected_search_result(0));
    h.settle();
    assert_eq!(h.doc_text(), "", "search must not write");
    assert_eq!(h.plan_len(), 1, "one prepared cell");
}

#[test]
fn focus_loss_releases_keys_and_commits_nothing() {
    let (mut h, _dir) = harness();
    assert!(h.prepare_lesson(0));
    h.hold_qwerty('q');
    h.focus_lost();
    h.settle();
    assert_eq!(h.held_keys(), 0, "no stuck keys");
    assert_eq!(h.doc_text(), "", "focus loss never commits");
    assert!(h.status_text().contains("фокус"), "{}", h.status_text());
}

#[test]
fn undo_preserves_the_musical_phase() {
    let (mut h, _dir) = harness();
    assert!(h.prepare_lesson(2));
    assert!(h.play_plan());
    let phase = h.phase();
    let before = h.doc_text().to_string();
    h.undo();
    h.settle();
    assert_ne!(h.doc_text(), before);
    assert_eq!(h.phase(), phase, "text undo never rewinds notes");
}

#[test]
fn rejected_gesture_requires_explicit_retry() {
    let (mut h, _dir) = harness();
    assert!(h.prepare_lesson(0));
    h.wrong_attack_then_finalize();
    assert!(h.recovery().is_some(), "recovery is visible");
    assert_eq!(h.doc_text(), "", "nothing guessed");
    h.retry();
    assert!(h.wait_until_ms(2000, |h| h.recovery().is_none()));
}

#[test]
fn dictionary_audition_does_not_feed_the_engine() {
    let (mut h, _dir) = harness();
    let hits = h.dictionary_query("я");
    assert!(!hits.is_empty());
    let hits = h.search("я");
    assert!(!hits.is_empty());
    assert!(h.prepare_selected_search_result(0));
    let before = h.midi_events();
    h.audition();
    h.settle();
    assert_eq!(h.midi_events(), before, "audio is not input");
    assert_eq!(h.doc_text(), "");
}

#[test]
fn transcription_progress_matches_the_target_prefix() {
    let (mut h, _dir) = harness();
    assert!(h.multi_line_target("я не"));
    assert!(h.play_plan());
    assert_eq!(h.doc_text(), "я не");
    assert_eq!(h.plan_text().as_deref(), Some("я не"));
}

#[test]
fn adaptive_selection_changes_when_a_skill_is_due() {
    let (mut h, _dir) = harness();
    assert_eq!(h.due_skills(), 0, "no due skills before evidence");
    h.observe_hardware(pianosteno_learning::Skill::Rhythm, 0.9);
    assert!(h.due_skills() > 0, "evidence makes a skill due");
}

#[test]
fn simulator_evidence_never_updates_technique_skills() {
    let (mut h, _dir) = harness();
    assert!(h.prepare_lesson(0));
    assert!(h.play_plan());
    assert_eq!(h.hardware_cells(), 0);
    assert_eq!(h.learning_samples(), 0, "QWERTY is not technique evidence");
}

#[test]
fn switching_pages_preserves_text_and_phase() {
    let (mut h, _dir) = harness();
    assert!(h.prepare_lesson(0));
    assert!(h.play_plan());
    let text = h.doc_text().to_string();
    let phase = h.phase();
    h.set_page(Page::Write);
    assert_eq!(h.page(), Page::Write);
    assert_eq!(h.doc_text(), text);
    assert_eq!(h.phase(), phase);
}

#[test]
fn system_mode_stops_local_input() {
    let (mut h, _dir) = harness();
    assert!(h.prepare_lesson(0));
    h.set_system_armed(true);
    h.press_local(60);
    h.settle();
    assert_eq!(h.doc_text(), "", "the local document receives nothing");
    assert_eq!(
        h.state(),
        pianosteno_engine::EngineState::AwaitCell,
        "engine never saw the local note"
    );
}
