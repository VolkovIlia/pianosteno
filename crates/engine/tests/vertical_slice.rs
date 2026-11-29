use pianosteno_carrier::CarrierKind;
use pianosteno_editor::Document;
use pianosteno_engine::{events_for_cells, Engine, EngineConfig, EngineEffect, EngineState};
use pianosteno_model::{Micros, SourceCaps};
use pianosteno_stenocode::{parse_frequency_tsv, Codec, Lexicon};

fn lexicon() -> Lexicon {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/frequency_sample.tsv"
    ))
    .unwrap();
    let rows = parse_frequency_tsv(&text);
    Lexicon::reference_from_rows(&rows).unwrap()
}

fn run(kind: CarrierKind, text: &str) -> (String, EngineState, Vec<EngineEffect>) {
    let lex = lexicon();
    let codec = Codec::new(lex.clone()).unwrap();
    let digits = codec.encode(text).unwrap();
    let mut engine = Engine::new(EngineConfig::strict(kind, 72), lex).unwrap();
    let cells = engine.cells_for_digits(&digits).unwrap();
    let events = events_for_cells(&cells, kind.slots_per_cell(), 72, 0, 7);
    let mut fx = engine.start(Micros::ZERO, SourceCaps::replay());
    for e in events {
        fx.extend(engine.step(e));
    }
    let cell_us = 30_000_000u64 / 72 * kind.slots_per_cell() as u64;
    fx.extend(engine.tick(Micros(cells.len() as u64 * cell_us + 200_000)));
    let mut doc = Document::new();
    for e in &fx {
        if let EngineEffect::Text { action, .. } = e {
            doc.apply(action.clone()).unwrap();
        }
    }
    (doc.text().to_string(), engine.state(), fx)
}

#[test]
fn exact_utf8_roundtrip_through_both_carriers() {
    let texts = [
        "",
        "я не знаю.",
        "Я пишу музыку.",
        "Привет, мир! Как дела?",
        "Ёж — ёлка; «плот» ≠ «плод».\n  123,45 ₽\t@a+b=c #️⃣ 🎹",
        "e\u{301} é \r\n\u{a0}",
        "😀 𠀀 \u{10FFFF}",
    ];
    for kind in [CarrierKind::P2, CarrierKind::R3] {
        for t in texts {
            let (out, state, _) = run(kind, t);
            assert_eq!(out, t, "{kind} {t:?}");
            assert_eq!(state, EngineState::Finished, "{kind} {t:?}");
        }
    }
}

#[test]
fn jitter_30ms_roundtrips_within_clock_window() {
    for kind in [CarrierKind::P2, CarrierKind::R3] {
        for text in ["я не знаю.", "Привет, мир! 2026", "Ёж — ёлка; «плот»."]
        {
            let lex = lexicon();
            let codec = Codec::new(lex.clone()).unwrap();
            let digits = codec.encode(text).unwrap();
            let mut engine = Engine::new(EngineConfig::strict(kind, 72), lex).unwrap();
            let cells = engine.cells_for_digits(&digits).unwrap();
            let events = events_for_cells(&cells, kind.slots_per_cell(), 72, 30_000, 99);
            let mut fx = engine.start(Micros::ZERO, SourceCaps::replay());
            for e in events {
                fx.extend(engine.step(e));
            }
            let cell_us = 30_000_000u64 / 72 * kind.slots_per_cell() as u64;
            fx.extend(engine.tick(Micros(cells.len() as u64 * cell_us + 200_000)));
            let mut doc = Document::new();
            for e in &fx {
                if let EngineEffect::Text { action, .. } = e {
                    doc.apply(action.clone()).unwrap();
                }
            }
            assert_eq!(doc.text(), text, "{kind} {text:?}");
            assert_eq!(engine.state(), EngineState::Finished);
        }
    }
}

#[test]
fn replay_is_deterministic_across_100_runs() {
    let text = "я не знаю. Привет, мир! 2026";
    let first = run(CarrierKind::R3, text);
    for _ in 0..99 {
        let next = run(CarrierKind::R3, text);
        assert_eq!(first.0, next.0);
        assert_eq!(first.1, next.1);
        assert_eq!(first.2, next.2);
    }
}

#[test]
fn unknown_cell_does_not_commit_text() {
    let lex = lexicon();
    let mut engine = Engine::new(EngineConfig::strict(CarrierKind::R3, 72), lex).unwrap();
    let mut fx = engine.start(Micros::ZERO, SourceCaps::replay());
    let ev = pianosteno_midi_io::TransportEvent {
        t_us: Micros(0),
        seq: pianosteno_model::Sequence(0),
        source: pianosteno_model::SourceIdRef(0),
        message: pianosteno_model::MidiMessage::NoteOn {
            channel: pianosteno_model::Channel::default_channel(),
            key: pianosteno_model::Pitch::new(21).unwrap(),
            velocity: pianosteno_model::Velocity::new(64).unwrap(),
        },
    };
    fx.extend(engine.step(ev));
    fx.extend(engine.tick(Micros(6 * 416_666 + 100_000)));
    assert_eq!(engine.state(), EngineState::Recovery);
    assert!(!fx.iter().any(|e| matches!(e, EngineEffect::Text { .. })));
}
