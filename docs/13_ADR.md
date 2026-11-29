# 13 — Architecture Decision Records (accepted)

| ADR | Decision | Alternatives rejected / rationale | Reconsider only if |
|---|---|---|---|
| 001 | Musical stenography: words/morphs/phrases + exact fallback | Fixed note=letter inefficient, pure phonetics loses orthography, AI text prediction not reversible | held-out data justifies additive lexicon changes |
| 002 | Finite certified grammar, not any music | Unconstrained composer may create invalid transitions; universal meaningful language/music equivalence impossible | richer style profiles have proof |
| 003 | Semantic code separate from musical carrier | Absolute pitches harm transposition, arbitrary dynamic remap destroys muscle memory | versioned aliases, no silent semantic change |
| 004 | R3 Hamming carrier for developer/alpha, P2 as faster comparison | P2 misses 96 slot-shift mutations; R3 detects all tested single edits with known grid | next carrier meets robustness and beats/word goals |
| 005 | Exact Unicode, explicit punctuation, no forced autocorrection | LM guessing intention loses arbitrary text; auto punctuation from cadence ambiguous | user opt-in formatting, reversible log |
| 006 | Symbolic hard constraints + offline optimization | Runtime LLM/solver unstable latency and unverifiable paths | only for ranked optional suggestions/analysis |
| 007 | Proposal vs observation of fingers separate | MIDI cannot identify finger or tension; no fake technique score | opt-in camera/teacher validated evidence |
| 008 | Rust core + native egui desktop, local-only | Browser Web MIDI/permission/Wayland fragility, external dependency; Python useful oracle not RT runtime | explicit platform/UX evidence |
| 009 | VMPK, focused QWERTY and deterministic replay; USB FP-10 primary | BLE/MIDI latency and laptop rollover; hardware not always present | BLE passes device acceptance |
| 010 | Local editor/copy first; IME after permission API | Global uinput/root or fake typing under Wayland unacceptable; focus risk | supported opt-in system input |
| 011 | Original/rights-cleared product data; NC datasets research only | PIG, MAESTRO useful but restrictive; copyright provenance needed | explicit commercial rights |
| 012 | User plays every note; no auto accompaniment | Beautiful generated audio can hide mistakes and defeats training | optional separate listen-only score preview, visibly distinct |
| 013 | Clocked baseline and elastic boundary after | Unbounded ambiguity from timeouts; forcing continuous playing conflicts with thinking | tested adaptive timing and explicit boundary |
| 014 | Versioned assets and independent verifier | Optimizer itself not trusted; crash/profile mismatch risks | proof equivalent and migration explicit |
| 015 | Acknowledge model vs human verification gates | Mathematical reach is not actual hand feasibility or pedagogy | real studies and expert reviews |

ADR status accepted for initial implementation; change with a documented decision, tests and migration. No agents separately redefine protocol or claim completion by changing criteria.
