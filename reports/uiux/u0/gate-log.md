# U0 Deadlion gate log

Status: **PASS** on a fresh task at HEAD `e37a71e`.

| Item | Value |
|---|---|
| Task | `0232c737-67da-4d3b-a1b1-4aadd449aa0d` |
| Gate receipt | `~/.local/state/deadlion/0232c737-67da-4d3b-a1b1-4aadd449aa0d/gate-815b065e-b0c2-4edc-bb12-9cc60fd1c9d3.json` |
| Baseline receipt | `~/.local/state/deadlion/0232c737-67da-4d3b-a1b1-4aadd449aa0d/initial-measurement.json` |
| Contract | `.performance/catalog-search/contract.json` (approved frozen copy) |
| Checks | `performance contract PASS`, `approved workload oracle PASS` |
| Changed paths | none (tree equals its baseline) |

## Baseline sequence

1. Frozen contract plus `catalog_bench` binary committed inside
   `.performance/catalog-search/`. The binary must be tracked: the plugin's
   `approved.py` freezes in-project contracts with `git archive`, so an ignored
   binary is absent from the approved directory.
2. `dl-contract` validated the contract (`CHECKED`, contract structure).
3. Baseline measured with the plugin's own `measureBaseline` against the frozen
   contract directory:

   ```
   node <plugin>/omp/run-baseline.mjs <task-dir>
   → {"status":"VERIFIED", "purpose":"baseline"}
   ```

   The direct call is required because OMP cancels a `deadlion_verify` tool call
   after 60 s, while the isolated gate takes about 61 s on this host. The gate's
   output is stored unchanged in `initial-measurement.json`.
4. `deadlion_verify` through the plugin on the unchanged tree returned `PASS`
   with no failures and no scaling entries.

## Gate result

```
dl-perf-gate <approved>/.performance/catalog-search/contract.json \
  --isolated --candidate-dir "$PWD"
→ VERIFIED
```

The gate's own measurement is the evidence; no metric was copied from the HTML
prototype or from an earlier gate run.

## Reproduce

```sh
cargo build --release -p pianosteno-desktop --example catalog_bench
cp target/release/examples/catalog_bench catalog_bench
cp target/release/examples/catalog_bench .performance/catalog-search/catalog_bench

DL_ENGINEERING_POLICY=.deadlion/policy.json \
DL_PERF_CONTRACT=.performance/catalog-search/contract.json \
omp -p --cwd "$PWD" "Call deadlion_verify once with action=verify."
```

`.deadlion/policy.json` raises the operation budget to 1200 s; it does not alter
the contract, workload, oracle, or acceptance thresholds.

## OMP 19.4.0 requalification

The old plan task (`cb232761-7863-4b77-9531-dcc24edd2dd5`) pins its tool
inventory, including the OMP version. The runtime moved from `omp/19.3.0` to
`omp/19.4.0`, so `verifyToolInputs` refused to reuse the old task:

```
Pinned verification inputs changed: OMP version; analyzers or tools: omp.
Core or OMP changes require explicit requalification; the original baseline
and receipts remain intact.
```

Deadlion has no in-place requalification for core/OMP changes and editing the
task or its oracle is forbidden. The approved path is a **new task with a fresh
baseline**; the old receipts stay intact. Task
`ad83c36f-e1d2-4e2f-9fd6-77175370159d` at HEAD `059f9a6` measured the baseline
and then returned `PASS`:

| Check | Status |
|---|---|
| `functional tests` | PASS |
| `plan: UI focus and expected-note invariants` | PASS |
| `plan: IME commit and epoch invariants` | PASS |
| `performance contract` | PASS |
| `approved workload oracle` | PASS |

Receipt:
`~/.local/state/deadlion/ad83c36f-e1d2-4e2f-9fd6-77175370159d/gate-32619618-5edc-4fd9-afd6-dbdd4f39d22f.json`.
`designIssue` is null and the task state is `VERIFIED`: the plan is approved
under the new OMP. No task identity, allowlist, receipt or oracle was edited.

## Standard requalification after the plugin upgrade

The verifier itself then moved from 4.6.10 to 4.6.13 (and OMP to 19.4.0), so the
Performance task was replaced again. Standard mode does not need a performance
contract; the current tree was verified directly:

| Item | Value |
|---|---|
| Task | `45bd9ef4-0572-4f82-af27-c7e47d56d392` |
| Mode | Standard (implementation) |
| Receipt | `~/.local/state/deadlion/45bd9ef4-0572-4f82-af27-c7e47d56d392/gate-115d50e1-0936-4035-9d95-4504e6eb44c6.json` |
| Result | PASS, paths `[]` |
| Checks | functional tests, UI focus/expected-note invariants, IME commit/epoch invariants |

N1 is now fully proven: `reports/uiux/learn-1920x1080.png` is a native
true-fullscreen grim capture at 1920x1080 (monitor temporarily set to scale 1
and restored to 1.25). The earlier PARTIAL note is obsolete.

## Long-check and docs-scope note

Task `ea06af00-c5f7-4102-8f2e-b62838a5e72c` hit the tool time slice during
analysis. The full-budget verifier was run outside that slice; the timeout
cleared, but one real gap remained: the task baseline predated the N1 commit, so
`MANIFEST.sha256` and `acceptance.json` were changed paths outside the pinned
`testsScope` ("Establish scoped functional evidence for …").

Those files are generated documentation, already committed in HEAD. The
approved resolution is a fresh Standard task whose baseline contains them; no
oracle, policy, budget, or receipt was edited. Task
`014571d4-bf2c-4b93-b924-ba872eb28cc4` (Standard) verified with paths `[]`:

| Check | Status |
|---|---|
| `functional tests` | PASS |
| `plan: UI focus and expected-note invariants` | PASS |
| `plan: IME commit and epoch invariants` | PASS |

Receipt:
`~/.local/state/deadlion/014571d4-bf2c-4b93-b924-ba872eb28cc4/gate-7e80a7de-34b4-4c4c-bc49-d3ebaa8e2faf.json`.

## Long operation result

The long check was run through the approved detached-operation route
(`startOperation` → poll → `collectOperation`) on the requalified Performance
task, not through the 60 s tool slice:

| Item | Value |
|---|---|
| Task | `ad83c36f-e1d2-4e2f-9fd6-77175370159d` |
| Operation | `50d3a6ad-d221-47f2-b9e9-effd43c0b388` |
| Command | `dl-perf-gate <approved>/…/contract.json --isolated --candidate-dir "$PWD"` |
| Result | `VERIFIED` |
| Median ratio | **0.9605**, 95% CI **[0.9375, 1.0012]**, 16 runs, tolerance 0.15 |
| Receipt | `~/.local/state/deadlion/ad83c36f-e1d2-4e2f-9fd6-77175370159d/operation-50d3a6ad-d221-47f2-b9e9-effd43c0b388.json` |

The operation took ~70 s wall time. It preserved the existing budget and oracle;
no policy, contract, task identity or receipt was edited. The earlier
`analysis timeout` came from the default 120 s process budget plus the tool
slice, not from a failing benchmark.

## `tar` exit 2: rejected assumption

The `PERFORMANCE_REGRESSION` message blamed the repository, but the failing
command was the verifier's reconstruction of the original baseline:

```
git archive --format=tar -o <tmp>.tar afbbca2
tar -xf <tmp>.tar -C <tmpdir>      # exit 2
```

Reproduced stderr: `Cannot write: Disk quota exceeded` on every file. `/tmp`
was a 7.8 GiB tmpfs at 6.2 GiB used. Three aborted verifier runs had left
`/tmp/tmp*` copies of this 50 MB checkout behind (`measureOriginalBaseline`
cleans its temp directory in `finally`, but SIGKILL from the old tool-slice
path skipped it).

After removing only those three stale checkout copies plus this investigation's
own archive, the exact command on commit `afbbca2` exits 0. The same task was
re-verified:

| Check | Result |
|---|---|
| `approved contracts` | PASS (tar failure gone) |
| `approved workload oracle .performance/catalog-search/contract.json` | PASS |
| `functional verification` | NOT VERIFIED: `MANIFEST.sha256`, `reports/uiux/acceptance.json` are generated docs outside the pinned `testsScope` |

Rejected assumption: the contract/workload was not complex or regressing; the
host temp quota was exhausted. The docs-scope gap is separate and is resolved by
the fresh Standard task `014571d4-bf2c-4b93-b924-ba872eb28cc4` whose baseline
includes those committed files (`PASS`, paths `[]`).

Receipts:
`gate-23618484-85f8-4994-8639-534b307f5abc.json` (tar cleared),
`gate-7e80a7de-34b4-4c4c-bc49-d3ebaa8e2faf.json` (fresh-task PASS).
