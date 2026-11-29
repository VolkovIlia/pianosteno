# 14 — Machine contracts and protocol v1

## 1. Canonical IDs and event contract

`ProfileId`, `CodebookHash`, `LexiconVersion`, `StateId`, `GestureId`, `OutlineId`, `ActionId`, `SourceId`, `SessionId` stable newtypes, compare canonical byte strings. Integer `t_us`, monotonic within source; `seq` tie-break. Raw event schema JSONL example (production transport in-memory typed):

```json
{"kind":"header","schema_version":1,"session":"example","profile_id":"R3-C-major-v1","codebook_sha256":"<hash>","lexicon_sha256":"<hash>","source":"replay","synthetic":true,"start_state":0,"bpm_milli":72000,"origin_us":0,"clock":"fixed"}
{"kind":"midi","t_us":0,"seq":0,"source_id":"replay1","bytes":[144,48,65]}
{"kind":"midi","t_us":2,"seq":1,"source_id":"replay1","bytes":[144,60,70]}
{"kind":"midi","t_us":350000,"seq":2,"source_id":"replay1","bytes":[128,60,0]}
{"kind":"end","t_us":2500000,"seq":3}
```

`bytes` exact supported MIDI status/data; normalize note-on/off/CC to typed variants. End of replay is not automatically text END; session must have accepted Finish or explicit incomplete state. Header hash placeholders in example replaced by actual hashes in persisted file. Reject inconsistent capability/invalid lengths/notes/status. `LaptopKeys` emits same raw events plus synthetic capability; no separate decoder.

## 2. Profile asset

JSON (or binary with same schema) contains `schema_version`, `profile_id`, `style_id`, `key`, `meter`, `ticks_per_quarter`, `initial_state`, `states`, `required_actions`, `carriers`, `templates`, `max_stroke_beats`, `max_bridge_beats`, `supported_hand_profiles`, `tempo_bounds`, `clock_windows`, `proof`, `data_manifest_hash`. Each template stores `semantic_code`, ordered quantized slots with note multiset, optional expected duration/velocity roles for assessment, voice, hand/finger suggestion, harmonic roles, entry/exit and `observation_signature`. Canonical signature ignores order of simultaneous note-ons, velocity, actual finger ID; preserves pitch multiplicity and slot. If release/pedal carry semantic bit in advanced profile, explicitly add event kind/slot and prove window separation. `profile_sha256` hash of deterministic canonical serialization (UTF-8 JSON, sorted object keys, no floats in hashed canonical core). `proof` stores counts, verifier version, reachable states, hard-rule predicates, minimum error distance/mutation report, supported model calibration; verifier recomputes not trusts counts. Artifact examples `codebook.json` (P2) and `robust_codebook.json` (R3) are reference array format, adapt with explicit converter, do not assume full production asset schema.

## 3. Lexicon entry

```json
{"outline_id":"word:znayu:v1","code":[11,7],"kind":"WORD","literal":"знаю","attachment":"literal","actions":[{"type":"InsertLiteral","text":"знаю"}],"level":1,"aliases":[],"source_id":"frequency-sample","locked":true}
```

Actual seed `dictionary.json` maps hex outlines→exact strings. This example `B7` matches reference sample. `kind` WORD/MORPH/PUNCT/LITERAL/CONTROL/PHRASE; `literal` and `actions` agree; alias unique at observable boundary, case/attachment explicit. In exact mode no implicit spaces. In steno formatting mode actions store actual expanded text (not rely on changed version). License/provenance per derived asset.

## 4. Protocol command namespace

R3/P2 baseline consumes ordinary hex prefix classes described in 05. `F0` Finish with zero pad to tonic boundary; `F1` Unicode scalar six hex digits. Reserved in current Python oracle: F2–FF **reject**. Production v1 adds:

| Code | Action | Transaction / availability |
|---|---|---|
| F2 | UndoToken | at root; removes last committed semantic operation, leaves music phase progressed |
| F3 | DeleteGrapheme | at root; UAX29, no-op with explicit status if empty |
| F4 | CancelPrefix / recovery handshake | from root or explicit parser recovery branch, not blindly recognized inside F1 payload; UI cancel is always available |
| F5 | CapNext | explicit formatting state; exact mode may emit UI-selected uppercase literal instead |
| F6 | ToggleLiteralMode | root + safe boundary, mode stored and visible; same universal escape |
| F7 | FinishParagraph | emits declared newline bytes + close; exact LF vs CRLF explicit literal |
| F8–FD | Extension prefix | versioned fixed length subtree, don't reassign legacy codes; unallocated invalid |
| FE | Profile/key change handshake | only certified boundary, explicit UI selection and acknowledgment; fixed versioned subprotocol |
| FF | Reserved resync | no free-text emission; not an automatic recovery guess |

Important: a prefix code cannot be interpreted as cancel anywhere mid-payload because F4 may be legal hex inside a scalar/word. UI cancel (or separately reserved observed gesture not in alphabet with independent certificate) aborts pending; musical command root semantics only. Profile extension require A04/A05 proof and new version. Undo can't undo physical notes. On old version, reject F2–FF, never silently interpret new code.

## 5. State machine

`Disconnected → Ready(profile_loaded, source selected) → CountIn → AwaitCell → Collect → Match → PrefixPending / BridgePending / Commit → AwaitCell`; `AwaitCell` at safe boundary can `Pause`. `Match` invalid → `Recovery` (no commit, active keys release handling). `Finish` + accepted bridge → `Finished`. Device lost/queue overflow in any state → `Recovery/Disconnected`, discard pending, preserve committed text. Recovery can retry known expected cell if safe, or explicit release/reset and certified bridge/restart; if already wrong physical notes, flag performed segment invalid, do not pretend continuous accepted composition. `bridge_state` only accepts declared gesture sequence; padding zero not decoded as ordinary space. `Commit` requires valid complete outline, complete musical obligations for terminal actions, durable editor operation; generate `CommitId`, snapshot. GUI display `pending` before durable ack. Logical state only commits atomically; persistent storage failure halts new commits until recovered. Session restart uses new count-in, recorded state/version. Punctuation mark itself never derived from cadence; bridge may have no semantic output.

Core effects: `PendingChanged`, `GestureAccepted`, `GestureRejected(reason, observed, candidates<=K)`, `TextCommit(action, expected_revision)`, `RecoveryRequired`, `Snapshot`, `Feedback`, `SessionEnded`. `UiAction` only selects hint, explicit mode, device, recovery; it cannot forge real performed gesture. Developer simulator can synthesize gesture events with `Synthetic` source, separate flag. `Export` from planned or performed accepted score explicit; invalid raw events retained optional. `SkillEvidence` keyed by skill/provenance/reliability, optional value `None` for unknown. Logging never records full private document by default.

## 6. Build/report contracts

`verify-profile` output `{"valid":bool,"profile_hash":...,"reachable_count":...,"missing_required":[],"collisions":[],"rule_violations":[],"mutation_counts":{},"proof_version":...}`; `encode --text-file --profile --out`, `decode --replay --profile --lexicon`, `list-midi`, `monitor`, `replay --virtual-clock`, `benchmark`. Nonzero exit for invalid input or failed verification. Golden replay output exact UTF-8 plus JSON metrics, no whitespace normalization. All benchmark metrics label target/hardware vs simulation, versions/seeds, test split. `reports/<milestone>/acceptance.json` maps IDs from 10 to `status`, `command`, `evidence_paths`, `notes`. Do not let test runner regenerate expected values from implementation under test without independent oracle comparison.
