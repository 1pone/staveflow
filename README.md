<img src="assets/icon.svg" width="112" alt="Staveflow logo">

# Staveflow

English | [简体中文](README.zh-CN.md)

A piano score player for the terminal, iOS and the browser: a scrolling staff on top, a waterfall in the middle, and an 88-key piano below, all in sync with the sound.

![Staveflow playing measure 48 of Chopin's Nocturne in C minor, Op. 48 No. 1](docs/screenshot.png)

*Chopin, Nocturne in C minor, Op. 48 No. 1, measure 48, in iTerm2.*

- **Score playback**: 5 built-in pieces, plus your own MIDI and MusicXML files.
- **Full-screen score**: fill the screen with the staff and read it by the page or as a scroll. With a MIDI keyboard it follows your playing and turns the pages.
- **Official library**: search a growing collection of free scores and download the ones you want.
- **Your own library**: search it, sort pieces into folders, and change titles, composers and levels.
- **Free play**: play on a MIDI or computer keyboard and see every note as you play it.
- **Choice of piano sounds**: an upright piano is included; download a Yamaha C5 or Steinway B grand, or import your own soundfont.
- **Single binary**: a piano sound, the music font and the built-in pieces are all included.

The interface is in English by default. Press `l` in the library to switch between English and Chinese; your choice is remembered. Use `--lang en` or `--lang zh` to choose for a single run.

## Three ways to use it

| | For | Get it |
|---|---|---|
| **Terminal** | Mac, in a terminal window | [Install](#install-and-run) |
| **iOS app** | Jailbroken or sideloaded iPhones and iPads, with touch and MIDI keyboards | [Guide](ios/README.md) |
| **Web app** | Any computer, tablet or phone with a modern browser | [Open it](https://1pone.github.io/staveflow/) · [Guide](web/README.md) |

All three use the same engine and have the same features. The rest of this page is about the terminal version.

| iOS app | Web app |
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
staveflow import *.mxl     # import files into the library (also .sf2 sounds)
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
| f | [Read the score full screen](#full-screen-score) |
| Esc | Back to the library |

You can play along on a MIDI keyboard during playback. The keys you press are shown in green.

### Full-screen score

Press `f` on the playback screen to fill the window with the staff, broken into lines like printed music. There are two ways to read; `v` switches between them, and the choice is remembered.

- **Pages**: the cursor goes through the page line by line, then the page turns.
- **Scrolling**: the line that is played stays at the same height, and the music moves up by one line at its end.

| Key | Action |
|---|---|
| Space | Play / pause |
| ← → or PgUp / PgDn | Turn the page, or scroll by a screen |
| ↑ ↓ | Turn the page, or scroll by a line |
| Enter | Back to the cursor |
| v | Switch between pages and scrolling |
| k | Follow my playing, on / off |
| [ ] | Smaller / larger staff |
| , . | Previous / next measure |
| < > | Slower / faster |
| f or Esc | Leave the full screen |

Home, `1`, `2`, `l`, `m`, `-` and `=` work as before. If you look elsewhere while the piece plays, the score stays where you put it until you press Enter. With the mouse, click a note to go there, click the left or right edge to turn the page, and drag or use the wheel to scroll.

**Following your playing.** Connect a MIDI keyboard and press `k`. Play on from the cursor, or click the note where you start; the cursor then stays with you, and the page turns as you play its last note, so your hands stay on the keys. A yellow band shows the next note to play, also when it is on the page that has just been turned to. A wrong note appears in red at the pitch you played, next to the right one, and stays until you play that place again; switching it off with `k` removes all of them. It listens while the piece itself is paused. Either hand alone is enough. Wrong notes, missed notes and repeated measures are fine: when you go back or start somewhere else, it finds you again after a few notes. Before it turns to another page it waits for several notes that fit, and a page you turned yourself stays. Where the score has the same music in several places, it takes the nearest one; click a note to correct it.

This needs a terminal that shows images; see [Terminal support](#terminal-support).

### Free play

Nothing plays automatically; you see what you play. MIDI keyboards are detected automatically, with support for velocity, the sustain pedal and hot-plugging.

You can also use the computer keyboard: the `Z`–`M` row is the lower octave and the `Q`–`]` row is the upper one, with black keys on the row above each. Use ← → to change octave, Space for sustain and Tab for the metronome.

### Library

The library lists your folders first, then the pieces that are in none.

| Key | Action |
|---|---|
| Enter | Open the piece or folder |
| / | Search titles, composers and folder names |
| e | Edit a piece: title, composer, level (1–5, 0 for none) and folder; or rename a folder |
| o | [Official library](#official-library) |
| n | New folder |
| d | Delete the piece or folder |
| b | Restore the built-in pieces you deleted |
| Esc | Leave the search or the folder |

Editing never changes the score file. Deleting a folder keeps its pieces. Folders and edits are stored in `library.tsv`, next to `scores`.

### Official library

Press `o` in the library to browse the [official collection](https://github.com/1pone/staveflow-scores): scores that anyone may use and share, sorted by composer. Type to search titles, composers, collections and nicknames in English or Chinese; case and accents do not matter, and numbers can be written any way, so `op9 no2` and `9 2` both find Op. 9 No. 2.

↑ ↓ select a piece and Enter downloads it. It goes to a folder with the name of the composer, and Enter then opens it. Leaving the page stops a download. The licence and the author of the selected score are at the bottom.

The last list is kept in `official.tsv`, next to `scores`, so you can also browse it without a network. Downloading needs `curl`, which is part of macOS.

### Importing

Press `i` and type a path, or drag a file into the window. While a folder is open, the new piece goes there. Staveflow keeps its own copy of each imported file. On macOS these are stored in `~/Library/Application Support/staveflow/scores/`; set `STAVEFLOW_HOME` to use another location.

Supported formats: `.mid`, `.midi`, `.musicxml`, `.xml` and `.mxl`. MuseScore and most other notation software can export them.

### Piano sounds

Press `s` in the library to choose a sound. After a change you hear a few notes, and the choice is remembered.

| Sound | |
|---|---|
| Upright piano | Built in |
| Yamaha C5 grand | 86 MB, downloaded when you first choose it. If the download stops, choose it again to continue. |
| Steinway B grand | 68 MB, downloaded the same way |
| Your own | Any `.sf2` soundfont up to 512 MB: press `i`, or drag the file into the window. Compressed `.sf3` files do not work. |

All sounds are brought to the same loudness. Downloaded and imported sounds are stored in `sounds`, next to `scores`; press `d` in the list to delete one. Use `--soundfont file.sf2` to try a file for a single run. Downloading needs `curl`, which is part of macOS.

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
- Slurs, fingerings, ornaments, arpeggios, articulations and fermatas in MusicXML files are drawn. Trills, mordents, turns, arpeggios, staccato and accents are also heard; in Bach, Handel, Scarlatti, Couperin, Rameau, Purcell, Haydn and Mozart trills start on the upper note, elsewhere on the written one. Fermatas do not stop the music.
- Dynamics, hairpins and words such as *cresc.* and *dim.* in MusicXML files are drawn, and the loudness follows them. Where no goal is written, a crescendo or diminuendo changes it by about one step.
- Pedal marks and words such as *rit.*, *dolce* or *Lento* in MusicXML files are drawn. Pedalling is heard; *rit.* and *accel.* do not change the speed unless the file also says by how much. Words in scripts other than Latin are left out.
- In free play, notes are placed on the staff by time only; rhythm is not inferred.

## Development

| File | Contents |
|---|---|
| `src/score.rs` | Score model, repeats, accidentals, tempo map |
| `src/import_xml.rs` `src/import_midi.rs` | Importers |
| `src/engrave.rs` | Staff layout and drawing |
| `src/sheet.rs` `src/reader.rs` | Full-screen score: line breaks; pages, scrolling and the cursor |
| `src/follow.rs` | Finds the place in the score from the notes you play |
| `src/keys.rs` | Keyboard layout, waterfall, piano keys |
| `src/audio.rs` | Synthesizer and sequencer (clocked by the audio callback) |
| `src/library.rs` `src/shelf.rs` | Library: scores, folders, edits and search |
| `src/official.rs` `src/fetch.rs` | Official library: list and search; downloads of the terminal version |
| `src/sounds.rs` `assets/sounds.tsv` | Piano sounds: storage and the list of downloads |
| `src/midi_in.rs` | MIDI keyboard input |
| `src/gfx.rs` | Terminal image output |
| `src/app.rs` | Interface and interaction |
| `src/lang.rs` | Interface language (English and Chinese) |

```bash
cargo test --release
cargo run --release --example snapshot -- 4 /tmp/nocturne 3 231   # export staff PNGs and a WAV without a terminal
```

The iOS app is in [`ios/`](ios/README.md#build) and the web app in [`web/`](web/README.md#build). They use the same Rust code, so changes in `src/` affect all three.

### Releasing

Update `version` in `Cargo.toml`, run `cargo update -p staveflow --offline` in `ios/core` and `web/core` as well, commit, then push a matching tag such as `v0.1.1`. GitHub Actions runs the tests on both Mac architectures, builds the Mac binaries and publishes the release. The iOS packages are built by hand with `ios/build.sh` and `packaging/ios/build-deb.sh`. The web app is published after every push to `main` that changes it.

The sounds to download are files of the release `sounds-1`. The web app's workflow copies them to `https://1pone.github.io/staveflow/sounds/`, where all three versions fetch them. To add one, upload it to that release and add a line to `assets/sounds.tsv`; use a new file name for a new version. `tools/make-sounds.py` makes both files from the original recordings. Set `STAVEFLOW_SOUNDS_URL` to download from another address.

The official library is the repository [staveflow-scores](https://github.com/1pone/staveflow-scores), published at `https://1pone.github.io/staveflow-scores/`. New scores appear there without a new version of Staveflow. Set `STAVEFLOW_SCORES_URL` to use another address; the web app takes it when it is built.

## Credits

- Piano sound: FreePats [Upright Piano KW](https://freepats.zenvoid.org/Piano/acoustic-grand-piano.html), CC0.
- Yamaha C5 (download): [Salamander Grand Piano](https://freepats.zenvoid.org/Piano/acoustic-grand-piano.html) by Alexander Holm, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/). Changed with `tools/make-sounds.py`: 5 of the 16 velocity layers, shorter looped samples, layers matched in loudness.
- Steinway B (download): *Grand Piano, Steinway B* from the [Versilian Community Sample Library](https://github.com/sgossner/VCSL) by Versilian Studios, [CC0 1.0](https://github.com/sgossner/VCSL/blob/master/LICENSE). Changed with the same script: shorter looped samples, low rumble removed, keys and layers matched in loudness.
- Music font: [Bravura](https://github.com/steinbergmedia/bravura), SIL OFL 1.1. Words in the score: [Edwin](https://github.com/MuseScoreFonts/Edwin), SIL OFL 1.1.
- Scores:
  - *Twinkle, Twinkle, Little Star* and *Ode to Joy* were written for this project.
  - *Nocturne in C minor, Op. 48 No. 1* comes from the [Chopin first editions library](https://github.com/pl-wnifc/humdrum-chopin-first-editions), © The Fryderyk Chopin Institute, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Converted and corrected in [staveflow-scores](https://github.com/1pone/staveflow-scores/blob/main/scores/chopin/nocturnes/op-48-no-1.toml), which lists every change; the tempo values are approximations.
  - *Minuet in G major* and *The Entertainer* come from [musetrainer/library](https://github.com/musetrainer/library); both files are marked public domain.

## License

The code is released under the [MIT License](LICENSE). The bundled sound, font and scores keep their own licences, listed under [Credits](#credits).
