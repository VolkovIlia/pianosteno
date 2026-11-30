# Catalog-search performance contract: verifiable decomposition

The contract is split into four independent checks. Each can run alone; the
later steps do not repair an earlier failure.

## Step 1 — Contract structure (independent, PASS)

```
dl-contract .performance/catalog-search/contract.json
```

Expected: `{"status":"CHECKED","scope":"contract structure"}`. Covers mode,
required text fields, at least two distinct alternatives, a declared choice,
finite budget keys, `ci_inconclusive`, benchmark argv arrays, expected file and
`candidate_root` containment (via the performance skill's validator).

## Step 2 — Correctness equivalence (independent, PASS)

```
cargo test -p pianosteno-desktop --lib catalog
```

`bounded_top_k_matches_the_full_sort_exactly` compares `search_full_sort` with
`search` for every probe and limits 0, 1, 5, 12, 40 and `len + 10`, and asserts
the identical ordered code sequence. Both functions share `rank_of`, so only the
selection strategy differs. The example benchmark prints the same digest for
both implementations (`a0c424337f67955d`), which is the byte oracle.

## Step 3 — Paired measurement (independent, PASS)

```
cargo build --release -p pianosteno-desktop --example catalog_bench
dl-perf \
  --baseline "target/release/examples/catalog_bench full 200" \
  --candidate "target/release/examples/catalog_bench bounded 200" \
  --input /dev/null \
  --expected .performance/catalog-search/expected.txt \
  --build "rustc release,lto=thin,codegen-units=1" \
  --tolerance 0.15
```

Recorded result: `status: VERIFIED`, median ratio 0.9582, 95% paired interval
[0.9522, 0.9633], 16 runs, 1 warm-up. This is the executable budget check against
`max_wall_ratio` 1.15.

## Step 4 — Isolated gate (independent, PASS)

```
cargo build --release -p pianosteno-desktop --example catalog_bench
cp target/release/examples/catalog_bench catalog_bench
cp target/release/examples/catalog_bench .performance/catalog-search/catalog_bench
dl-perf-gate .performance/catalog-search/contract.json --isolated --candidate-dir "$PWD"
```

The baseline file list is resolved from the contract directory and the
candidate list from the candidate root, so the binary must exist in both places
(both copies are gitignored). They are declared in `benchmark.baseline_files`
and `benchmark.candidate_files`, which is what the sandbox mounts under `/work`.
`--candidate-dir` must be absolute: the gate rejects relative roots.
Recorded: `status: VERIFIED`, median ratio 0.9637, 95% interval
[0.9530, 0.9729], 16 runs. The copied binary is gitignored.

## Why Deadlion still reports BLOCKED

The Deadlion *task* has no contract binding: `task.contract` and
`task.approved` are fixed at task creation from `DL_PERF_CONTRACT` or a single
`.performance/*/contract.json` in the baseline snapshot. This task predates the
directory, `replan` requires an active campaign, `campaign` refuses because a
refactoring baseline exists, and `import_receipt` accepts only a passing gate
from a donor task with pinned scoped checks. Editing `task.json`,
`baseline.json`, the allowlist or the task identity was not done.

To bind this contract: commit it, then start a new Deadlion task with
`DL_PERF_CONTRACT=.performance/catalog-search/contract.json` (or with exactly one
contract present in the baseline snapshot).
