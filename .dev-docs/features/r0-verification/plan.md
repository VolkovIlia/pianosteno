# PianoSteno R0 verification
Status: active

## Context
Verify the R0 workspace with the current OMP 19.3.0 runtime and deadlion 4.6.9. The refactor is complete; this campaign only runs the existing verification suite.

## Approach
### T1: Run the reproducible verification suite
Files: scripts/verify.sh
Change: none — this milestone runs the existing suite and records its result.
Test: `./scripts/verify.sh`
Verify: `./scripts/verify.sh`
Depends: —
- [ ] done

## Checks
- oracle, fmt, clippy, workspace tests, exhaustive Unicode, P2/R3, harmony, bundle validation
