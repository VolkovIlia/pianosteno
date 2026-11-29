# Local Linux release package

Built 2026-11-29 from code commit `9342f7a`; final docs/receipts included after that commit.

```text
dist/pianosteno-0.1.0-linux-x86_64.tar.gz
sha256 67e0b67d668b14156a8c9d63eff25ec3ff0256871f2190e6d377741e3e274021
size   7.3 MB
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
