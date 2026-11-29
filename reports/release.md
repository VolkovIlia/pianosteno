# Local Linux release package

Built 2026-11-29 from code commit `f560b8f`; final docs/receipts included after that commit.

```text
dist/pianosteno-0.1.0-linux-x86_64.tar.gz
sha256 b3fea1b74ff76644a74326433ffe9b5656be02c9b3107002099a273390ce58e7
size   7.6 MB
```

Contents: `bin/pianosteno-cli`, `bin/pianosteno-desktop`, compiled R3 profiles (3 policies + manifest), corpus/license manifests, docs, reports (including Deadlion PASS), `LICENSE`, `STATUS.json`, `scripts/verify.sh`, `SHA256SUMS`.

Smoke test in an extracted copy:

```text
pianosteno-cli validate-bundle profiles/transition_aware_swap-6da30aa94c25.json -> valid=true
pianosteno-cli verify-profile --profile R3 -> valid=true
sha256sum -c SHA256SUMS -> OK
/usr/bin/desktop binary is included; launch was verified separately under KDE Wayland
```

Not included: raw text/frequency corpora, audio, model weights, PIG/MAESTRO research data. System-wide IME/hardware/human validation remains NOT_RUN.
