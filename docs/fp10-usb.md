# Roland FP-10 over USB: operator procedure

Status in this checkout: **NOT_RUN**. No Roland USB device is attached, so
velocity, sustain and unplug behaviour have not been observed on hardware.

## Connect

```bash
lsusb | grep -i roland
aconnect -l
cargo run -p pianosteno-cli -- ports
```

The FP-10 exposes a USB-MIDI port. Connect it explicitly:

```bash
aconnect <fp10-client>:0 <pianosteno-client>:0
```

## Checks (record real output)

| Check | Command | Expected | Status here |
|---|---|---|---|
| Device enumerated | `lsusb` | Roland entry | NOT_RUN |
| Ports | `cargo run -p pianosteno-cli -- ports` | FP-10 client/port | NOT_RUN |
| Hardware velocity | `monitor --json` while playing soft/hard | distinct `velocity` values, `caps.hardware_velocity = true` | NOT_RUN |
| Sustain pedal | hold pedal | `ControlChange { controller: 64, value: 127 }` then `0` | NOT_RUN |
| Unplug while holding | pull the cable mid-cell | `SourceFault`, keys released, no text commit | NOT_RUN |
| Callback latency p99 | `monitor --seconds 60` + timestamps | recorded, not asserted | NOT_RUN |

The desktop reports `caps` from the session, so a hardware run must show
`hardware_velocity: true`, `synthetic: false`. Anything else means the port was
not the instrument.
