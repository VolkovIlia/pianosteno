# 06 — MIDI, Roland FP-10, VMPK и детерминированный симулятор

## 1. Fedora KDE: внешний готовый эмулятор

Решение: VMPK (Virtual MIDI Piano Keyboard), отдельное приложение из Fedora packages. Оно производит настоящие MIDI-события с QWERTY, мыши или входного порта; наличие аудиосинтезатора необязательно для работы приложения.

```bash
sudo dnf install vmpk alsa-utils
# Для Rust/ALSA на Fedora
sudo dnf install gcc pkgconf-pkg-config alsa-lib-devel
vmpk
# В отдельном терминале:
aconnect -l
aseqdump -l
# Подставь фактические client:port из вывода, например 128:0 (НЕ фиксировать этот номер)
aseqdump -p CLIENT:PORT
```

В VMPK выбрать MIDI backend ALSA Sequencer, включить MIDI output, настроить default computer keyboard mapping и октаву. Конкретные названия меню зависят от версии. Проверка: нажать/отпустить клавишу ноутбука, в `aseqdump` видны Note on/off. Зажать две-три клавиши и проверить polyphony; laptop keyboard rollover/ghosting может блокировать комбинации. Для реальных аккордов использовать VMPK mouse или программный replay; отсутствие события из-за keyboard rollover не является ошибкой декодера. Встроенная звуковая отдача VMPK зависит от доступного synthesizer/backend; если нужно, отдельно подключить MIDI synth/DAW (опционально), не блокировать разработку отсутствием звука. Не делать audio loopback обязательным.

План Rust: `midir::MidiInput::ports()` обнаруживает VMPK output и реальные устройства; `connect(&port, ...)`; альтернатива — Unix virtual input через `midir::os::unix::VirtualInput::create_virtual`, VMPK output→PianoSteno input через настройки или `aconnect SOURCE DEST`. Не подключаться одновременно к VMPK output и его дублирующему virtual input. В Linux использовать ALSA sequencer, не хардкодить client IDs, не требовать root, не ломать PipeWire/KDE. Для диагностики: `aconnect -l`, `ls /dev/snd/seq`, `aseqdump -p ...`. Если sandbox приложения ограничивает ALSA, проверить разрешения/сборку; developer MVP native binary, не Flatpak.

На Windows/macOS в дальнейшем `midir` соответствующего backend. Внешний MIDI-эмулятор остается опционален; внутренний simulator работает без ALSA, виртуального порта и доступа к устройству. Windows legacy virtual ports не универсальны, поэтому не обещать одинаковый setup.

## 2. FP-10

USB COMPUTER Type-B → USB компьютера (поддержка MIDI, не аудио по этому соединению как обязательная предпосылка). USB-A UPDATE port не использовать как host-MIDI input. Выбрать фактический порт из списка. BLE MIDI поддерживается устройством, но Linux BLE route/latency требует отдельного тестирования; USB — основной MVP путь. Local sound оставляем включённым: человек слышит реально нажатые ноты. Не посылать echo MIDI обратно в FP-10 (loop/double notes). При использовании software synth явно выбрать `monitor_output` и исключить loop. Transpose/tuning: проверяем note 60 по MIDI, не принимаем визуальную подпись клавиши как гарантированную MIDI высоту. MIDI test: chromatic C4..B4, chord, simultaneous two hands, repeated same note, sustain press/release, unplug/replug.

## 3. Встроенный эмулятор / replay

Три реализаций одного контракта `MidiSource`: `HardwareMidir`, `LaptopKeys` (app focused), `ReplaySource` (virtual clock). `LaptopKeys`: physical scan code → pitch, layout-independent (не кириллические символы); два октавных банка, octave +/- только когда no active keys, chord holds, release, fixed velocity с UI presets; optional on-screen click keys, pedal toggle explicit. В Linux Wayland обрабатывается keyboard focus в GUI, не глобальный перехват. Игнорировать OS autorepeat. На focus lost/close device отправить локально synthetic note-off/all release и закрыть текущий stroke как interrupted. Не считать эти события физическими доказательствами техники. User can view note mapping; difficulty of computer chord irrelevant to real piano validation. Для keyboard testing R3 удобно использовать шаговый debug mode: simulator emits exact planned gesture by hex ID (только developer, маркировать Synthetic, не выдавать как обучение), а ручной ввод проверяет timing pipeline.

Replay JSONL содержит header (schema_version, profile_hash, lexicon_hash, start state, clock origin, bpm, source_capabilities), записи (t_us, sequence, source_id, status/channel, data bytes) и end marker; timestamps monotonically nondecreasing per source. В replay не спать в unit tests: виртуальный clock, event-driven; real-time playback только manual demo. Test generator: chords with reordered onset within window; jitter distributions; note_on velocity=0; missing note-off; missing/extra note-on; duplicate notes; wrong pitch; shifted slot; dropped cell; tempo drift; sustain; queue overflow; unplug; focus lost; same-time note-off/on; interleaved sources; malformed/truncated MIDI/JSON; device reconnect. Golden artifacts from Python and synthetic random seed. MIDI export not replay of physical instrument unless captured; label generated example.

## 4. Realtime event pipeline

```
MIDI callback → monotonic timestamp + bounded SPSC/queue → worker:
 normalize MIDI 1.0 → key/sustain lifecycle → clock alignment / chord grouping
 → gesture matcher → prefix / bridge state → commit text operation
 → publish immutable UI snapshot + feedback metrics
```

Normalize: note-on vel>0; note-on vel=0 = note-off; note-off release velocity optional; channel 0..15; MIDI notes 0..127, instrument profile range 21..108; CC64 pedal >=64 active (do not map to key-down), CC120 all sound off, CC123 all notes off; active sensing/clock ignore in semantic parser unless configured; support device capability differences; raw bytes bounded; not parse Sysex content by default. Track `(source,channel,pitch)` physical key state and sounding state separately. Repeated on without expected off -> policy reject/resync, never count duplicate as new text. Note-on and off same tick sorted by sequence, not arbitrary reorder; for score-synth same tick off before re-on. Per-device timestamps converted into one monotonic domain, handle wrap/reconnect with new session origin; `midir` callback timestamp not assumed absolute system clock. Single device active per session MVP; source change requires explicit boundary/restart.

Clocked mode (R3/P2): count-in 1 measure, known t0, `T_slot=30_000/BPM` ms, onset nearest grid k, accept `|t−(t0+k·T_slot)|≤w`; `w<0.5 T_slot`. Reference w=45 ms, synthetic ±30 ms. Real calibration: separate clock/latency offset from player errors; use initial 45–70 ms at slow BPM where windows disjoint; adapt at boundary only, never silently relabel previous events. Close cell after last legal onset window; collect keys by multiset and slot. R3 has six eighth slots. Missing RH or mismatched bass/parity -> reject; no automatic correction even if Hamming suggests unique. No text until whole accepted outline and closure. Score-level release/legato and chord spread are feedback unless hard playback constraints required; distinguish note-on code from note duration metrics. All-notes-off or device disconnect → abort pending, stop clock, reset active notes, display recovery, do not commit partials.

Elastic mode: count-in on stroke start, explicit known profile, local adaptive pulse from RH/meter within bounded tempo band, robust clock tracker (median/PLL on recent onsets, robust residual clipping), disjoint windows; pause only at boundary/release, no wall-time expiration for unstarted next word. Chord grouping with max spread (initial 35 ms, calibrated at slow tempo; rolled chords separate rhythmic class). Chord and arp observation sets must not overlap; if ambiguity then reject/request retry. Timeouts only close pending window, never infer punctuation or word. If missing whole cell/phase slip, do not blindly advance phase: frozen state, explicit user retry/recovery musical handshake from safe release boundary, reset via UI not emitted text. Already sounding incorrect notes remain historical evidence; replay to restore logical state, not music.

## 5. MVP device acceptance

- VMPK real ALSA: hardware input selected, ≥100 note-on/off and multi-key chords, actual replay transcript; no requirement to physically connect FP-10 during development.
- `ReplaySource` CI: no nondeterminism, exact same result across 100 repeats and speeds; fail on overflow (no silent dropping events). Queue sizing initial 4096 events; metrics high-water mark/dropped; if full stop/abort, show resync.
- FP-10 USB: device enumeration, stable connect/disconnect, all tested notes/velocity, real repeated chords and scale, sustain; user/teacher validates timing. Log device capability `Real`; do not use VMPK velocity or camera as evidence of technique. Document actual measured latency on Fedora target.
