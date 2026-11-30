use super::*;
use pianosteno_model::{Channel, Pitch, Velocity};

fn ev(seq: u64) -> TransportEvent {
    TransportEvent {
        t_us: Micros(seq),
        seq: Sequence(seq),
        source: SourceIdRef(0),
        message: MidiMessage::NoteOn {
            channel: Channel::new(0).unwrap(),
            key: Pitch::new(60).unwrap(),
            velocity: Velocity::new(64).unwrap(),
        },
    }
}

#[test]
fn overflow_is_explicit_and_latched() {
    let (tx, mut rx) = bounded_queue(2);
    tx.try_push(ev(0)).unwrap();
    tx.try_push(ev(1)).unwrap();
    assert!(tx.try_push(ev(2)).is_err());
    assert!(tx.overflowed());
    assert!(rx.overflowed());
    let got = rx.drain(10);
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].seq.0, 0);
    assert_eq!(rx.metrics().pushed, 2);
}

#[test]
fn fault_is_latched_and_taken_once() {
    let (tx, rx) = bounded_queue(4);
    tx.fault("unplugged");
    tx.fault("a later error must not overwrite the first");
    assert_eq!(rx.take_fault().as_deref(), Some("unplugged"));
    assert_eq!(rx.take_fault(), None, "the fault is taken exactly once");
    assert_eq!(rx.generation(), 2, "each fault bumps the stream generation");
}

#[test]
fn discard_all_reports_count_and_max_sequence() {
    let (tx, mut rx) = bounded_queue(4);
    for i in 0..3 {
        tx.try_push(ev(i)).unwrap();
    }
    let (discarded, max_seq) = rx.discard_all();
    assert_eq!((discarded, max_seq), (3, 2));
    assert!(rx.drain(1).is_empty(), "the queue is empty after a discard");
    assert_eq!(rx.metrics().popped, 3);
}

#[test]
fn overflow_latch_can_be_cleared_after_a_fault() {
    let (tx, rx) = bounded_queue(1);
    tx.try_push(ev(0)).unwrap();
    assert!(tx.try_push(ev(1)).is_err());
    assert!(rx.overflowed());
    rx.reset_overflow();
    assert!(!rx.overflowed());
}
