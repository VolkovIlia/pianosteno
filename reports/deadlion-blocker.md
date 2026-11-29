# Deadlion verifier blocker: omp/19.3.0 compatibility allowlist

## Symptom

`deadlion_verify --action verify` returns:

```json
{"status":"NOT VERIFIED","failures":[{"name":"verification","status":"NOT VERIFIED",
"reason":"Mandatory OMP lifecycle enforcement is NOT VERIFIED for omp/19.3.0"}]}
```

Receipt: `gate-c1578fa5-753e-48cf-86a0-1278792aa228.json`.

Upstream issue: https://github.com/VolkovIlia/deadlion-studio/issues/5 (lifecycle allowlist). Related campaign CLI contract issue: https://github.com/VolkovIlia/deadlion-studio/issues/6.

## Root cause

Installed plugin: `deadlion@deadlion-studio` **4.6.8**.
Installed runtime: **omp/19.3.0**.

`/home/volk/.omp/plugins/cache/plugins/deadlion-studio___deadlion___4.6.8/omp/gate.mjs:378`:

```js
if (task.enforcement === false || compatibility(task.tools.omp).lifecycle !== "VERIFIED")
    throw new Error("Mandatory OMP lifecycle enforcement is NOT VERIFIED for " + task.tools.omp);
```

`omp/omp-compat.mjs` allowlists only `omp/19.2.0` and `omp/19.2.1`. Evaluating the export directly:

```text
{"core":"NOT VERIFIED","lifecycle":"NOT VERIFIED","rpc":"NOT VERIFIED",
 "lsp":"NOT VERIFIED","subagents":"NOT VERIFIED","evolution":"NOT VERIFIED"}
```

The active task's runtime API check itself passed:

```json
{"enforcement": true, "tools_omp": "omp/19.3.0"}
```

So this is **not** a missing `pi.appendEntry`/`ctx.abort`/session lifecycle API in the running OMP 19.3.0. It is a hard-coded version allowlist that does not include 19.3.0. No project check fails: `./scripts/verify.sh` passes oracle, fmt, clippy, 111 tests, exhaustive audits, carriers, harmony and the independent bundle checker.

## Status: fixed in plugin 4.6.9 (2026-11-29); new task PASS

A new task (`719a7f54…`) at baseline `c975bb5` with the master tree produced `reports/deadlion-pass.json`, status PASS, 121 paths, 117/117 coverage. The old task remains NOT VERIFIED only because its integration/input fingerprint predates 4.6.9.

Plugin 4.6.9 replaces the hard allowlist with a lifecycle-enforced compatibility check. See `reports/deadlion-refactor.md`.

## Approved resolution paths (historical)

1. **Run Deadlion verification on an allowlisted OMP version** (`19.2.1` or `19.2.0`). This is the only path approved by the installed plugin without modifying it.
2. **Upgrade the plugin** when upstream adds `omp/19.3.0` after its lifecycle compatibility test. `omp plugin upgrade --dry-run deadlion@deadlion-studio` reports `4.6.8 -> 4.6.8`; latest upstream `main` and tag `v4.6.8` still allowlist only 19.2.0/19.2.1, so no approved update exists today.
3. **Upstream change** to `omp-compat.mjs` adding 19.3.0 with `lifecycle: "VERIFIED"`, backed by the plugin's own lifecycle probe and tests, then a new plugin release.

## Rejected workarounds

- Editing the cached `omp-compat.mjs` or `task.tools.omp` to manufacture PASS.
- Importing an unrelated or fabricated gate receipt.
- Setting `task.enforcement=false`: the gate condition is `enforcement === false || lifecycle !== VERIFIED`, so it still fails.
- Claiming `deadlion_verify` PASS from `./scripts/verify.sh`; the two are different gates.

## Reproducible evidence

```bash
omp --version                                      # omp/19.3.0
node -e "import('/home/volk/.omp/plugins/cache/plugins/deadlion-studio___deadlion___4.6.8/omp/omp-compat.mjs').then(m=>console.log(m.compatibility('omp/19.3.0')))"
jq '{enforcement,tools:.tools.omp}' ~/.local/state/deadlion/87d5d0d6-51a5-40af-b5cb-08194b25b811/task.json
omp plugin upgrade deadlion@deadlion-studio --dry-run
./scripts/verify.sh
```

The oracle and implementation are unchanged by this diagnosis.
