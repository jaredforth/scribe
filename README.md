<p align="center"><img src="assets/icon.png" width="128" alt="Scribe logo"></p>

<h1 align="center">Scribe</h1>

A desktop tool for transcribing music by ear. Load a recording, slow it down without changing pitch, loop the hard bits, and let Scribe show you the notes and chords.

Built in Rust with [egui](https://github.com/emilk/egui).

[![coverage](https://github.com/jaredforth/scribe/actions/workflows/ci.yml/badge.svg)](https://github.com/jaredforth/scribe/actions/workflows/ci.yml)

The badge is the CI run: green means 100% line and function coverage (see [Tests](#tests)). It updates on every push.

## Modes

Switch at the top right. Scribe starts in **Minimal**.

- **Minimal:** just the waveform, markers, notes, looping and speed.
- **Assisted:** adds the spectrogram, piano roll, chord and note readout, pitch shift and a live spectrum.

The **EQ** panel (5-band EQ, volume, vocal reduction, mono) works in either mode and is hidden until you turn it on under **More**. Its settings stay active while the panel is hidden.

## Features

- **Playback:** MP3, WAV, FLAC, OGG, M4A/AAC, AIFF and MP4 audio. Drag a file onto the window or use **Open**.
- **Practice tools:** speed from 25% to 200% with pitch preserved, pitch shift in semitones and cents, A–B looping, and loop-from-selection.
- **Markers and notes:** drop named markers, jump between them, loop a section, and keep free-text notes with timestamps. Everything is saved next to the audio file as `<file>.transcribe.json`.
- **Analysis:** waveform, spectrogram (or live spectrum), a piano roll of detected notes, and estimated chord changes. The spectrogram and piano roll are hidden by default: turn them on under **More**.
- **Bass focus (B):** plays a bass-only stem of the song, made with [Demucs](https://github.com/adefossez/demucs). The first time you turn it on for a file, Scribe runs `uvx demucs` (needs [uv](https://docs.astral.sh/uv/); the first run downloads Python packages and a model, so allow a few minutes) and saves the stem next to the audio as `<file>.bass.wav`. After that it loads instantly. Not available for the demo tune.
- **Sound shaping:** 5-band EQ, vocal reduction, mono, and a soft limiter to avoid clipping. Click a piano key to hear the pitch.

Chord and note detection are estimates, so check them against your ears.

## Shortcuts

Every action has a keyboard shortcut, and all of them are listed in the app: press **?** (or the **?** button). Hover any button to see its key. The main ones: Space play/pause, M marker, L loop, I/O loop start/end, [ ] jump between markers, ↑/↓ speed, Shift+↑/↓ pitch, A switch mode.

## Build and run

```sh
cargo run --release              # run
cargo run --release -- song.mp3  # open a file directly
```

On Linux you may need ALSA development headers (`libasound2-dev`).

## Tests

```sh
cargo test --release
cargo llvm-cov --release --ignore-filename-regex 'shell\.rs|ui_tests\.rs' --fail-under-lines 100 --fail-under-functions 100
```

The UI is tested headlessly: the whole egui frame runs against a stand-in for the OS, driven by synthetic clicks and key presses (`src/ui_tests.rs`). The one file excluded from coverage is `src/shell.rs`, the glue that opens the window, the audio device and the file dialog; it needs a display, a sound card and a person. It only wires up things that are tested through stand-ins. If `cargo` and `rustc` come from Homebrew, set `LLVM_COV` and `LLVM_PROFDATA` to Homebrew's `llvm-cov` and `llvm-profdata`.

## Package (macOS)

```sh
./package.sh
```

Produces `dist/Scribe.app` and `dist/Scribe.dmg`. The app is not code-signed or notarized, so other Macs will ask you to right-click ▸ Open on first launch.
