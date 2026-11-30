use super::*;
use pianosteno_model::{Error, MidiMessage};

#[test]
fn event_layout_is_28_bytes() {
    assert_eq!(std::mem::size_of::<SeqEvent>(), 28);
}

#[test]
fn library_loads_or_reports_explicit_error() {
    match availability() {
        Ok(()) => {
            let ports = list_ports();
            assert!(ports.is_ok(), "{ports:?}");
        }
        Err(e) => {
            assert!(matches!(e, Error::Unsupported(_)), "{e}");
        }
    }
}

#[test]
fn note_event_conversion() {
    let mut ev = SeqEvent {
        type_: SND_SEQ_EVENT_NOTEON,
        flags: 0,
        tag: 0,
        queue: 0,
        time_sec: 0,
        time_nsec: 0,
        source_client: 0,
        source_port: 0,
        dest_client: 0,
        dest_port: 0,
        data: [0; 12],
    };
    ev.data[0] = 0;
    ev.data[1] = 60;
    ev.data[2] = 64;
    assert!(matches!(
        convert_event(&ev),
        Some(MidiMessage::NoteOn { .. })
    ));
    ev.data[2] = 0;
    assert!(matches!(
        convert_event(&ev),
        Some(MidiMessage::NoteOff { .. })
    ));
}

#[test]
fn timestamp_flags_are_ignored_for_semantics() {
    use super::session::{alsa_stamp, receipt_time};
    use pianosteno_model::{Clock, ManualClock, Micros};

    // The semantic clock is the shared monotonic one, never ALSA's stamp.
    let clock = ManualClock::at(Micros(7_000_000));
    for flags in [0u8, 1, 2, 3] {
        let mut ev = SeqEvent {
            type_: SND_SEQ_EVENT_NOTEON,
            flags,
            tag: 0,
            queue: 0,
            time_sec: 1,
            time_nsec: 500_000,
            source_client: 0,
            source_port: 0,
            dest_client: 0,
            dest_port: 0,
            data: [0; 12],
        };
        ev.data[0] = 0;
        ev.data[1] = 60;
        ev.data[2] = 64;

        let expected_stamp = (flags & 1 != 0).then_some((1u64, 500_000u64));
        assert_eq!(alsa_stamp(&ev), expected_stamp, "flags {flags}");
        assert_eq!(
            receipt_time(&clock, &ev).0,
            clock.now_us().0,
            "flags {flags} must not move the semantic timestamp"
        );
    }
}
