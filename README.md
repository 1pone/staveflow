# Staveflow

English | [简体中文](README.zh-CN.md)

A piano score player for the terminal, the iPad and the browser: a scrolling staff on top, a waterfall in the middle, and an 88-key piano below, all in sync with the sound.

![Staveflow playing measure 48 of Chopin's Nocturne in C minor, Op. 48 No. 1](docs/screenshot.png)

*Chopin, Nocturne in C minor, Op. 48 No. 1, measure 48, in iTerm2.*

- **Score playback**: 5 built-in pieces, plus your own MIDI and MusicXML files.
- **Free play**: play on a MIDI or computer keyboard and see every note as you play it.
- **Single binary**: the piano sound, music font and built-in pieces are all included.

The interface is in English by default. Press `l` in the library to switch between English and Chinese; your choice is remembered. Use `--lang en` or `--lang zh` to choose for a single run.

## Three ways to use it

| | For | Get it |
|---|---|---|
| **Terminal** | Mac, in a terminal window | [Install](#install-and-run) |
| **iPad app** | Jailbroken or sideloaded iPads and iPhones, with touch and MIDI keyboards | [Guide](ios/README.md) |
| **Web app** | Any computer, tablet or phone with a modern browser | [Open it](https://1pone.github.io/staveflow/) · [Guide](web/README.md) |

All three use the same engine and have the same features. The rest of this page is about the terminal version.

| iPad app | Web app |
|---|---|
| [![Staveflow on an iPad](docs/ipad.png)](ios/README.md) | [![Staveflow in a browser](docs/web.png)](web/README.md) |

## Install and run

On macOS 11 or later, with Apple silicon or Intel:

```bash
curl -LsSf https://github.com/1pone/staveflow/releases/latest/download/staveflow-installer.sh | sh
```

This downloads a ready-made binary to `~/.local/bin`; Rust is not needed. Run it again to update. You can also download the binaries from [Releases](https://github.com/1pone/staveflow/releases).

To build from source instead, you need [Rust](https://rustup.rs) 1.89 or later. Linux and Windows are untested.

```bash
cargo install --git https://github.com/1pone/staveflow --locked
```

Then:

```bash
staveflow                  # open the library
staveflow song.mid         # play a file directly
staveflow free             # go straight to free play
staveflow import *.mxl     # import files into the library
```

## Usage

### Score playback

The right hand is blue and the left hand is orange.

| Key | Action |
|---|---|
| Space | Play / pause |
| ← → | Previous / next measure (PgUp / PgDn jump 8 measures, Home returns to the start) |
| ↑ ↓ | Speed, 20%–200%, without changing pitch |
| 1 / 2 | Mute the right / left hand so you can play it yourself |
| l | Loop: press once to set the start, again to set the end, a third time to clear |
| m | Metronome |
| [ ] | Show more / less time in the waterfall |
| - = | Volume |
| g | Switch between image and text rendering (staff and waterfall) |
| Esc | Back to the library |

You can play along on a MIDI keyboard during playback. The keys you press are shown in green.

### Free play

Nothing plays automatically; you see what you play. MIDI keyboards are detected automatically, with support for velocity, the sustain pedal and hot-plugging.

You can also use the computer keyboard: the `Z`–`M` row is the lower octave and the `Q`–`]` row is the upper one, with black keys on the row above each. Use ← → to change octave, Space for sustain and Tab for the metronome.

### Library and importing

Press `i` and type a path, or drag a file into the window. Staveflow keeps its own copy of each imported file. On macOS these are stored in `~/Library/Application Support/staveflow/scores/`; set `STAVEFLOW_HOME` to use another location.

Supported formats: `.mid`, `.midi`, `.musicxml`, `.xml` and `.mxl`. MuseScore and most other notation software can export them.

## Terminal support

- **Image rendering** (staff and waterfall) needs the Kitty graphics protocol: iTerm2 3.6+, Kitty, Ghostty or WezTerm. Support is detected at startup. Without it, including inside tmux, Staveflow draws with text characters instead.
- All 88 keys fit in 104 columns or more. The minimum size is 60×20.
- Switch to an English input method before playing on the computer keyboard.

### "This terminal cannot show images"

Staveflow still works, but draws the score with text characters. To find the cause, run this in the same window:

```bash
echo "$TERM_PROGRAM $TERM_PROGRAM_VERSION | tmux=$TMUX | ssh=$SSH_CONNECTION"
```

| Output | Cause | Fix |
|---|---|---|
| `Apple_Terminal` | The built-in macOS Terminal does not support these images | Use one of the terminals above, e.g. `brew install --cask iterm2` |
| `iTerm.app` with a version below 3.6 | iTerm2 is too old | Update iTerm2 |
| `vscode` | Running in an editor's built-in terminal | Use a separate terminal window |
| Something after `tmux=` | tmux blocks the images | Run Staveflow outside tmux |
| Something after `ssh=` | The connection may be too slow for detection, which waits 0.6 seconds | Run it locally, or force images as below |

If your terminal does support images but was not detected, run `staveflow --graphics image`. If the staff is then missing, press `g` to go back to text.

## Known limitations

- MIDI files contain only performance data, so the staff is inferred: each hand is written as one voice, and single-track files are split between hands by pitch. Use MusicXML for accurate notation.
- Slurs, dynamic markings, fingerings and ornament signs are not drawn. Dynamics and pedalling are still heard.
- In free play, notes are placed on the staff by time only; rhythm is not inferred.

## Development

| File | Contents |
|---|---|
| `src/score.rs` | Score model, repeats, accidentals, tempo map |
| `src/import_xml.rs` `src/import_midi.rs` | Importers |
| `src/engrave.rs` | Staff layout and drawing |
| `src/keys.rs` | Keyboard layout, waterfall, piano keys |
| `src/audio.rs` | Synthesizer and sequencer (clocked by the audio callback) |
| `src/midi_in.rs` | MIDI keyboard input |
| `src/gfx.rs` | Terminal image output |
| `src/app.rs` | Interface and interaction |
| `src/lang.rs` | Interface language (English and Chinese) |

```bash
cargo test --release
cargo run --release --example snapshot -- 4 /tmp/nocturne 3 231   # export staff PNGs and a WAV without a terminal
```

The iPad app is in [`ios/`](ios/README.md#build) and the web app in [`web/`](web/README.md#build). They use the same Rust code, so changes in `src/` affect all three.

### Releasing

Update `version` in `Cargo.toml`, run `cargo update -p staveflow --offline` in `ios/core` and `web/core` as well, commit, then push a matching tag such as `v0.1.1`. GitHub Actions runs the tests on both Mac architectures, builds the Mac binaries and publishes the release. The iPad packages are built by hand with `ios/build.sh` and `packaging/ios/build-deb.sh`. The web app is published after every push to `main` that changes it.

## Credits

- Piano sound: FreePats [Upright Piano KW](https://freepats.zenvoid.org/Piano/acoustic-grand-piano.html), CC0.
- Music font: [Bravura](https://github.com/steinbergmedia/bravura), SIL OFL 1.1.
- Scores:
  - *Twinkle, Twinkle, Little Star* and *Ode to Joy* were written for this project.
  - *Nocturne in C minor, Op. 48 No. 1* comes from the [Chopin first editions library](https://github.com/pl-wnifc/humdrum-chopin-first-editions), © The Fryderyk Chopin Institute, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). It was converted and corrected with `tools/krn2mxl.py`; the tempo values are approximations.
  - *Minuet in G major* and *The Entertainer* come from [musetrainer/library](https://github.com/musetrainer/library); both files are marked public domain.

## License

The code is released under the [MIT License](LICENSE). The bundled sound, font and scores keep their own licences, listed under [Credits](#credits).
