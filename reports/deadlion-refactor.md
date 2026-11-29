# Deadlion 4.6.9 re-verification

Date: 2026-11-29. Plugin updated from 4.6.8 to 4.6.9.

## Plugin issue fixes

- **#5 fixed**: `compatibility('omp/19.3.0', true)` now returns
  `{"core":"NOT VERIFIED","lifecycle":"VERIFIED","rpc":"NOT VERIFIED","lsp":"NOT VERIFIED","subagents":"NOT VERIFIED","evolution":"NOT VERIFIED"}`.
  `deadlion_verify` now reaches project checks instead of failing at the lifecycle allowlist.
- **#6 fixed**: `parsePlan` accepts the `--plan` alias and requires `Files`, `Change`, `Test`, `Verify`, `Depends`. The R0 plan parses to one `T1` milestone (verified with `node` against `omp/refactor-plan.mjs`).

## Project refactor

The first 4.6.9 run exposed only `dl-size` failures. Refactor across 117 paths:

- split large files by job (model MIDI, codec/decoder/lexicon, carrier, fingering, harmony, editor, engine, desktop, ALSA/replay/SMF, CLI, compiler, checker, optimizer);
- moved inline unit tests to `*_tests.rs` / `tests.rs` modules;
- split functions >50 NLOC and lizard CCN warnings into named phases;
- no public API, oracle, replay format, bundle format or metric changed.

Result:

```text
dl-size .          -> silent, exit 0
cargo fmt --check  -> exit 0
cargo clippy --workspace --all-targets -- -D warnings -> exit 0
cargo test --workspace -> 111 passed, 0 failed, 2 ignored
./scripts/verify.sh -> PASS (oracle, P2/R3, harmony, bundle validation, exhaustive audits)
```

The exhaustive Unicode/property tests still pass (1,112,064 scalars and 10,000 adversarial strings). `reference/` is untouched by the refactor.

## Remaining verifier-state blocker (not a project failure)

The current Deadlion task was created by the previous plugin integration. Its recorded integration fingerprint is:

```text
task.tools.integration = bcb4c3a4d9dfdae652d0ca014ed3bfaa06b9e4a106e2e77ecb37b309865e8191
current integration    = e3b9c56999822c6a9262f3291c799f77558032379e087086f9434e08e1ceacdd
```

Receipt `gate-d01d7845-c601-4a77-a57f-25ba19d05377.json` reports only:

```json
{"name":"verification","status":"NOT VERIFIED",
 "reason":"verification inputs, analyzer installation or Core changed"}
```

The second mismatch is the analyzer input hash:

```text
task.tools.inputs["/home/volk/.omp/agent/lsp.json"] = 319636f8…a567d (original)
current input                                       = 4899130c…ffaa  (rust-src sysroot fix)
```

`verifyToolInputs` therefore reports `verification inputs, analyzer installation or Core changed`. Deadlion 4.6.9 explicitly requires a restart/new task after a verifier change; a `campaign` cannot rebase this task because its baseline has `base: null` (the repo had no git baseline when the task was created). The approved resolution is a **new Deadlion task**, not editing `task.json` or the allowlist. The plugin exposes `/deadlion new` (next prompt starts a new task) and also accepts a fresh task after OMP restart. To verify the already-committed refactor against its real parent, start the new task while the worktree is at `c975bb5`, then restore `master` before `deadlion_verify`; otherwise the new baseline already includes the refactor and the diff is empty. A `campaign` cannot do this here because the current task's baseline has `base: null`.

Analyzer installation note: Fedora rustc ships without `rust-src`, which made rust-analyzer produce false `!bool`/slice-index errors. A user-local `rust-src` extraction was installed and the user LSP config points rust-analyzer at that sysroot; per-file diagnostics now return `no issues from rust-analyzer` (the plugin still labels Rust diagnostics INCONCLUSIVE/WARNING by design, not FAIL).

No PASS receipt is claimed for this task. The project verification evidence is independent and executable; the verifier-state limitation is recorded in `STATUS.json` and `EVIDENCE.md`.
