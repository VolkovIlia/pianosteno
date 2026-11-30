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
