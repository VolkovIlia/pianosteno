# Исполнительный backlog
| ID | Зависит | Результат / критерий |
|---|---|---|
| P0.1 | — | Rust workspace, CI, typed core, versioned schema, fmt/clippy/test |
| P0.2 | P0.1 | Reference codec parity, property tests, exact Unicode and END |
| P0.3 | P0.2 | Graph checker with independent implementation, negative fixtures, certificate |
| P1.1 | P0.1 | midir device list, receive events, normalize, hotplug/errors |
| P1.2 | P1.1 | Virtual clock, replay fixture format, built-in QWERTY emulator |
| P1.3 | P0.2,P1.2 | Online recognizer for baseline cells, ambiguity/recovery, integration tests |
| P1.4 | P1.3 | Editor, preview/commit, undo, note/finger guide, MIDI export, VMPK smoke |
| P2.1 | P0.3 | P1 music grammar + independent checker, annotated fixtures |
| P2.2 | P0.3 | Hand geometry + DP fingering witness, calibration, negative tests |
| P2.3 | P2.1,P2.2 | Product graph, viable kernel, prefix path selection, certificate |
| P3.1 | P0.1 | Licensed corpus manifest, download/ETL, group splits and reproducibility |
| P3.2 | P3.1 | Russian lexical/subword candidates and musical gesture graph |
| P3.3 | P2.3,P3.2 | Optimizer frequency-first then transition-aware, fixed dictionary versions |
| P3.4 | P3.3 | DP text segmentation, free writing lookup, fallback integration, benchmarks |
| P4.1 | P1.4,P3.4 | Skill evidence, practice scheduling, progression, accessibility |
| P4.2 | P4.1 | Exact vs formatted mode, command opcodes, session recovery/export |
| P5.1 | P4.2 | Wayland IME investigation, explicit opt-in OS input, fake sink tests |
| P5.2 | P2.3,P4.2 | FP-10 hardware smoke, expert review, release report |
| P5.3 | P5.2 | Human pilot protocol, consent, outcome analysis; no efficacy claims until data |

Parallelize P2, P3.1 and P1 after P0.1 as appropriate. Every task produces tested code, actual evidence and documentation. If external source blocks a task, use legal alternatives or marked fixtures while independent tasks proceed. Revisit failed gates; no fixed task budget that terminates overall work. Stop only when no safe independent work remains or user explicitly stops. Prioritize R0 working vertical slice before expanding styles.
