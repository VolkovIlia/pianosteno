# PianoSteno — implementation decisions

Date: 2026-11-29. This file records decisions actually implemented in this workspace, not product claims. The original ADRs in `docs/13_ADR.md` remain the authority for product direction.

| ID | Decision | Why | Reconsider if |
|---|---|---|---|
| D-001 | Rust stable workspace with crates `model`, `carrier`, `stenocode`, `harmony`, `fingering`, `midi_io`, `engine`, `editor`, `learning`, `compiler`, `desktop`, `cli`. | Keeps the realtime codec free of GUI/device dependencies and lets the compiler be tested offline. | A crate boundary creates a cycle or a measurable realtime penalty. |
| D-002 | P2 (2/4 eight-cell arpeggio) and R3 (3/4 Hamming(7,4,3)) carriers are generated from the oracle formulas, not copied as a table. | Parity is testable against `reference.py` and every edge is enumerable. | A richer carrier passes the same independent proof and held-out goals. |
| D-003 | Reference codec keeps the oracle's 404-entry layout; production words use fixed-length `F8–FD` + three hex digits (24,576 slots). Controls `F2–F7` stay 2 digits. | Preserves compatibility island and prevents prefix collisions with `F0`/`F1` and controls. | A versioned migration can prove a better prefix tree without reassigning old codes. |
| D-004 | Exact Unicode; `F1` is the universal scalar escape; no normalization, no `ё→е`, no autocorrection. Cadences require explicit zero bridge cells. | Arbitrary text must round-trip byte-for-byte. | A user opts into a documented reversible formatter; exact mode still exists. |
| D-005 | The engine commits text only after a complete token; a rejected cell enters `Recovery` and rolls the token parser back to its boundary. Performed notes are never rewound by text undo. | Avoids guessed text and keeps the musical journal separate from the text journal. | A recovery protocol with equivalent observable guarantees is certified. |
| D-006 | ALSA is accessed through `libasound.so.2` loaded by `dlopen`, not through build-time ALSA headers. | Fedora target had the runtime library and `/dev/snd/seq` but no `alsa-lib-devel`; no root/global install was necessary. | Packaging can depend on distro `alsa-lib-devel` or `midir` without weakening portability. |
| D-007 | QWERTY is an in-focus egui source with physical-key mapping, repeat suppression, focus-loss release, synthetic velocity, and no global hook. | Wayland security and simulator honesty; laptop rollover is not piano technique. | A platform-approved opt-in IME adapter exists. |
| D-008 | Dictionary assignment is mandatory fallback first, then frequency/benefit tiers; transition-aware optimization only swaps equal-length slots against training bigrams. | Keeps prefix safety structural and makes the optimizer auditable. | A CP-SAT/LNS model on the same graph is independently verified and improves held-out metrics. |
| D-009 | Corpus artifacts are pinned with SHA-256, license, attribution, transformation and a document-level train/held-out split. FrequencyWords is CC BY-SA 4.0; held-out Dostoevsky chapters are PD-old. | Data provenance is part of correctness; held-out evaluation must not leak into assignment. | A source's license or snapshot changes; then add a new manifest and rerun. |
| D-010 | Fingering is a conservative physical model with a proposed witness; it never claims observed fingers. | MIDI carries no finger identity. | Validated camera/teacher evidence is available and separately labeled. |
| D-011 | Desktop is native eframe/egui; it observes MIDI, draws a keyboard/score hints, and never synthesizes accompaniment. | First-class Fedora KDE Wayland target and the user must play every note. | A different native toolkit preserves all contracts and accessibility. |
| D-012 | Assets carry canonical hashes that round floating measurements to 1e-6 before hashing. | JSON f64 round-trip can move the last ulp; a stored bundle must verify after reload. | A canonical binary encoding replaces JSON. |
| D-013 | `Engine` owns an `Arc<Codec>` and its decoder owns a clone of that handle or a borrow; no self-referential raw pointer. | Removes unsafe lifetime extension and keeps one codec allocation. | A profiled alternative is simpler with the same safety argument. |
| D-014 | Hardware, VMPK, real teacher review and human learning studies are `NOT_RUN` in this environment. | No VMPK binary, no Roland FP-10 enumerated, no participants. | Actual hardware and independent reviewers are available; results must be attached. |

## Open architectural risks

1. The R3 mutation model covers a single grid edit with known phase/clock; it is not a noisy-performance proof. Two simultaneous defects or a valid wrong cell are not detected by construction.
2. Fingering reach defaults are model parameters, not measurements of the user's hand. The certificate is a proposal.
3. Dictionary assignment optimizes measured cells/word, not human recall or motor learning. The pedagogical policy uses separate evidence and refuses simulator/technique overclaims.
4. The production dictionary has 25,141 word entries; 19.0% of held-out word tokens are OOV in this test and use the universal literal path. This is honest coverage for one fiction source, not all Russian.

| D-015 | Practice evidence is recorded only from observed cell acceptance (PitchAccuracy/Rhythm); technique skills require teacher/camera evidence. | Avoids claiming finger/posture learning from MIDI. | Validated external evidence is available. |
| D-016 | Desktop autosaves exact document revisions to local SQLite (`target/pianosteno.sqlite`), exports text and replay JSONL; release bundle is built by `scripts/package.sh`. | Crash recovery and reproducible handoff without telemetry. | A packaged installer or synced storage is approved. |

## 0.2.0 decisions

- **Rollback semantics.** Only the pending token and its uncommitted cell
  bookkeeping roll back; committed text and note history never do. The musical
  phase is recomputed as `decoder.phase() + pending.len()`, because the decoder
  advances its own phase only at token boundaries.
- **Worker ownership.** The desktop GUI never calls `tick`. A worker thread owns
  the `SessionRuntime`, the shared `Clock`, sequence freshness and the score; the
  GUI renders published snapshots and appends score deltas.
- **Replay schema 2.** The timeline records semantic commands (retry, reset,
  tempo, source switch, editor actions) alongside MIDI, and applies them in time
  order. Schema 1 files still parse with documented defaults.
- **Hash-chain journal.** Each entry commits to the previous head plus the action
  JSON and both text lengths; the full text is hashed only for content identity.
  `Storage::verify_journal` replays the chain.
- **Bundle schema 2.** The fingering certificate carries the full hand model, the
  certified tempo and all 1024 carrier edges. Schema 1 bundles are rejected with
  "recompile profiles".
- **Storage schema 4.** Documents gain `mode` and `literal_mode`; the migration
  adds columns instead of dropping text.
- **Vocabulary pinning.** `profiles/manifest.json` `selected` is the only
  resolution path; the desktop verifies the file's SHA-256 and blocks input when
  it cannot.
- **Version 0.2.0.** Breaking artifact schemas: bundles 2, replay 2, storage 4.
  Score schema stays 1.

## 0.2.0 UI/UX and system-input decisions

- **D-017 — Native egui reproduction of the HTML UX.** `PianoSteno.html` is an
  executable reference; the product surface is Rust/egui with one `Theme` token
  source, one shell, real staff/keyboard widgets and seven live pages. No web
  view, no second layout convention. *Reconsider if* a native toolkit preserves
  every contract and accessibility check with less code.
- **D-018 — PulseAudio simple API via `dlopen`.** Sound is PulseAudio/PipeWire
  through `libpulse-simple.so.0` loaded at runtime (S16LE, 48 kHz, mono), with a
  dedicated render thread and a bounded `try_send` command queue. Missing
  library/server yields `AudioStatus::Unavailable{reason}` and disables sound;
  no silent fallback. *Reconsider if* a distro-guaranteed backend removes the
  runtime probe without adding a system dependency.
- **D-019 — One local writing session; the external IME is the only alternative
  sink.** Learn, Write and Transcribe share one document and one engine session.
  Arming system input stops local input; the local document receives nothing.
  Disarming restores it. There is never a second decoder. *Reconsider if* a
  documented multi-document model preserves the one-sink invariant.
- **D-020 — Versioned IME protocol with focus epochs and unknown delivery.**
  Frames are magic + length + JSON (`MAGIC` `PSME`, version 1, ≤ 64 KiB);
  `focus_epoch` gates arm/key/ack/disarm; commit ids are service-issued,
  deduplicated and never retried. `UnknownDelivery` disarms and warns the user.
  *Reconsider if* a platform API provides a synchronous, idempotent commit with
  a stronger acknowledgement.
- **D-021 — External undo/delete unsupported rather than guessed.** TSF, IMK and
  Fcitx adapters cannot safely reproduce the editor's surrounding-text history,
  so `UndoToken`, `DeleteGrapheme` and `CancelPrefix` are rejected externally and
  the editor keeps its own undo. *Reconsider if* a platform exposes a verified
  surrounding-text/undo contract.
- **D-022 — Measured observations are additive.** Each accepted cell emits
  `CellObservation` (expected signature, raw attacks with absolute time and
  velocity, origin, slot width, caps) before `CellAccepted`. Decoder, carrier,
  phase and text semantics are unchanged; only hardware (`!caps.synthetic`)
  observations update pitch, rhythm and chord-evenness evidence.

- **D-023 — Catalog search uses bounded top-k, not a full sort.** Search ranks
  with the same `(rank, level, code)` key in both implementations; the candidate
  keeps only the requested limit, so memory and sort work are bounded by the
  limit rather than by the match count. A dual-implementation unit test and a
  paired digest oracle enforce identical results. Measured median ratio 0.9582
  (95% interval 0.9522–0.9633) against a 1.15 budget;
  `.performance/catalog-search/contract.json`. A prefix index was rejected
  because the catalog is built once per launch and queries are mostly unique.
