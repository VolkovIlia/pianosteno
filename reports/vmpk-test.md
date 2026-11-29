# VMPK ALSA smoke test (P1/B01 scope)

Environment: Fedora Linux 44, KDE Wayland. VMPK 0.9.1 extracted user-local (no root); drumstick 2.10 extracted alongside. PianoSteno virtual ALSA input (`PianoSteno input`) was opened by:

```bash
pianosteno-cli monitor virtual --seconds 25
```

VMPK auto-connected 129:0 → 128:0 (confirmed by `aconnect -l`). `ydotool key` sent Z then S to the focused VMPK window. The Rust monitor captured real ALSA events:

```text
15829487 NoteOn  { channel: 0, key: 24, velocity: 100 }
15841633 NoteOff { channel: 0, key: 24, velocity: 0 }
16857460 NoteOn  { channel: 0, key: 26, velocity: 100 }
16869468 NoteOff { channel: 0, key: 26, velocity: 0 }
```

That verifies the VMPK → ALSA sequencer → Rust transport path. VMPK showed a missing SonivoxEAS warning because its built-in synth was not packaged; MIDI output was unaffected and no audio was synthesized by PianoSteno.

Not verified: full cell/text transcript driven by VMPK keys, callback p99, and Roland FP-10. Those require automated musical key sequences and the physical instrument, and remain NOT_RUN. No VMPK PASS is claimed for the full B01 gate.
