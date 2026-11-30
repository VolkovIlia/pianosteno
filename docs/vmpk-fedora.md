# VMPK on Fedora: operator procedure

Status in this checkout: **NOT_RUN**. There is no `vmpk` package installed and no
display in the build environment, so the full VMPK → ALSA → text transcript has
never been produced here. Only the automatable simulation runs in tests
(`crates/desktop/src/session_sim.rs`).

## Install

```bash
sudo dnf install -y vmpk qjackctl alsa-utils
```

No root is needed for PianoSteno itself: ALSA is reached through
`libasound.so.2` via `dlopen`, so `alsa-lib-devel` is not required.

## Route VMPK into PianoSteno

1. Start VMPK. In *Edit → MIDI Connections* enable **Output → ALSA**.
2. List ports:
   ```bash
   cargo run -p pianosteno-cli -- ports
   ```
3. Either connect the virtual input:
   ```bash
   aconnect <vmpk-client>:0 <pianosteno-client>:0
   ```
   or start listening on the virtual port and connect from the GUI:
   ```bash
   cargo run -p pianosteno-cli -- listen --profile R3 --bpm 72 --seconds 120
   ```
4. Play the text below, one cell per beat group, exactly on the click.

## Checks (record real output, never assume)

| Check | Command | Expected | Status here |
|---|---|---|---|
| Ports visible | `cargo run -p pianosteno-cli -- ports` | VMPK client listed | NOT_RUN |
| Event stream | `cargo run -p pianosteno-cli -- monitor --port <c>:<p> --seconds 20` | note-on/off with monotonic `t_us` | NOT_RUN |
| Velocity present | monitor output | `NoteOn { velocity: 1..127 }` | NOT_RUN |
| Sustain | hold VMPK pedal | `ControlChange { controller: 64 }` | NOT_RUN |
| Disconnect | kill VMPK mid-cell | `RecoveryRequired { SourceFault }`, no text | NOT_RUN |
| Full transcript | listen + play "я не знаю." | exact text, `finished: true` | NOT_RUN |

Attach `reports/vmpk-<date>.md` with the commands, the raw JSON, and the exact
text compared byte-for-byte. Do not mark a row PASS from the simulation.
