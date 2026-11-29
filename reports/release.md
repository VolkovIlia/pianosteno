# Local Linux release package

Built 2026-11-29 from code commit `f560b8f`; final docs/receipts included after that commit.

```text
dist/pianosteno-0.1.0-linux-x86_64.tar.gz
sha256 5fa120c1477a1a9fcbed6203162a357c6e23eb7bb1f76a14bea338bc33536bc9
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
