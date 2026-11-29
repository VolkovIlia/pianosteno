# MIDI: development quickstart
Fedora KDE Wayland:
```
sudo dnf install vmpk alsa-utils
vmpk
aconnect -l
aseqdump -l
aseqdump -p CLIENT:PORT
```
CLIENT:PORT = actual VMPK output ID; press/release notes and chords, verify NoteOn/Off. Configure VMPK MIDI output backend ALSA, select application input/output routing as supported by installed version; if no sequencer port, inspect /dev/snd/seq, `lsmod | grep snd_seq`, ALSA permissions, and VMPK connections; `sudo modprobe snd_seq` only if necessary. No root app. Native package preferred over Flatpak for MIDI permissions. Fedora 44 package 0.9.1, Fedora 45 0.9.2 at verification; upstream 0.9.3 includes Wayland event handling changes. Sources https://packages.fedoraproject.org/pkgs/vmpk/vmpk/index.html and https://sourceforge.net/projects/vmpk/files/vmpk/0.9.3/ .

FP-10: USB MIDI via computer port, check `aconnect -l`, select instrument port in app; Bluetooth MIDI optional after USB works. Avoid connecting MIDI output back to input, avoid synth double sound. Test note velocity, repeated notes, CC64 if pedal present, reconnect. No hardware tests performed here.

Own emulator (P1): GUI focus-only physical key events (not text events), configurable map two octaves, suppress auto-repeat, release on keyup/focus loss, octave shift releases active notes, velocity slider, pedal toggle, chord highlighting, output same MidiSource interface. QWERTY rollover limits real chords. Optional virtual ALSA output via midir backend, not necessary for internal testing. No global keyboard hook in MVP.

Replay harness (P0): deterministic clock and event list JSONL, note on/off/CC, jitter/drop/duplicate injection seeded, expected committed text and error trace. Can generate ideal gestures without physical keyboard. Separate integration test feeds virtual ALSA MIDI port; CI without ALSA runs in-memory. `python3 reference.py` generates demo.mid; optionally `aplaymidi -p CLIENT:PORT demo.mid` to send to a selected synth/input (not to VMPK output); check port direction first. The MIDI demo is an authored synthetic score, not recorded user playing. Soundfont/synth optional, verify license separately.
