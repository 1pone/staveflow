# Staveflow for the web

English | [简体中文](README.zh-CN.md)

[Staveflow](../README.md) in a browser: the scrolling staff, waterfall and 88-key piano of the [iOS app](../ios/README.md), on a computer, tablet or phone. Nothing to install, and scores you import stay on your device.

**Open it: <https://1pone.github.io/staveflow/>**

![Chopin's Nocturne in C minor in the web app](../docs/web.png)

## Browsers

| Browser | Works | MIDI keyboard |
|---|---|---|
| Chrome, Edge 94 or newer | Yes; tested in Chrome on a Mac | Yes |
| Safari 15.4 or newer | Yes; tested only in the iOS 17.5 simulator | No, Safari does not support it |
| Firefox 100 or newer | Should work, not tested | Not tested |

No browser on an iPad or iPhone can use a MIDI keyboard; use the [iOS app](../ios/README.md) for that.

## Use

The first visit downloads the piano sound (about 7 MB compressed). After that the app also works offline.

**Library.** Click a piece to open it. Import `.mid`, `.midi`, `.musicxml`, `.xml` and `.mxl` files with *Import*, or drag them into the window. *中文* / *English* switches the language.

**Search, folders and editing.** The search field looks at titles, composers and folder names. Use *New folder* to make a folder; a score imported while a folder is open goes there. Click the pencil next to a piece to edit its title, composer, level and folder, or to delete it. The pencil next to a folder renames or deletes it; its pieces stay in the library. Built-in pieces you deleted can be restored at the end of the list.

**Official library.** Click *Official library* (the books) to browse and search a growing collection of free scores. Click a piece to download it, and again to open it; it is put in a folder with the name of the composer. The search accepts English and Chinese, nicknames, and numbers such as `op9 no2`. The licence and the author stand under each title. [More](../README.md#official-library)

**Piano sounds.** Click *Sound* (♫) in the library. The upright piano is part of the app; the Yamaha C5 (86 MB) and Steinway B (68 MB) grands are downloaded when you choose them, and you can import your own `.sf2` soundfont. Sounds and the choice are kept in this browser.

**Playing a score**

| To | Do this |
|---|---|
| Play or pause | Click the staff or the waterfall, or ▶ |
| Move through the piece | Drag the staff, the waterfall or the progress bar; click the measure number to go to a measure |
| See more or less of the waterfall | Pinch it, or hold Ctrl and turn the mouse wheel |
| Practise one hand | Click *Left* or *Right* to mute that hand and play it yourself |
| Loop a passage | Click the loop button at the start, again at the end, and a third time to clear it |
| Reset the speed | Click the percentage |

**Reading the score full screen.** Click the arrows at the top right of a score to fill the screen with the staff, broken into lines like printed music. There are two ways to read; the button in the strip at the top switches between them, and the choice is remembered.

- **Pages** (book). The cursor goes through the page line by line, then the page turns. Click the left or right edge, swipe, or turn the mouse wheel to turn it yourself.
- **Scrolling** (scroll). The line that is played stays at the same height, and the music moves up by one line at its end. Drag or turn the mouse wheel to look elsewhere.

If you look elsewhere while the piece plays, the score stays where you put it; *Back to the cursor* follows the music again. Click a note to go there. Pinch, or hold Ctrl and turn the mouse wheel, to change the size. Speed, volume and metronome are under *More*. With a mouse the browser goes full screen as well, and Esc leaves it. Bluetooth pedals that send arrow or page keys turn the pages.

**Following your playing.** Click the button with the piano keys and allow access to the MIDI keyboard. Play on from the cursor, or click the note where you start; the cursor then stays with you, and the page turns as you play its last note, so your hands stay on the keys. A yellow band shows the next note to play, also when it is on the page that has just been turned to. A wrong note appears in red at the pitch you played, next to the right one, and stays until you play that place again; switching the button off removes all of them. It listens while the piece itself is paused. Either hand alone is enough. Wrong notes and repeated measures are fine: when you go back or start somewhere else, it finds you again after a few notes. Before it turns to another page it waits for several notes that fit, and a page you turned yourself stays. Where the score has the same music in several places, it takes the nearest one; click a note to correct it.

**Free play.** Play with the mouse, your fingers, or a computer or MIDI keyboard. For MIDI, click *Connect MIDI keyboard* and allow access; velocity and the sustain pedal work.

**Keys** are the [same as in the terminal version](../README.md#usage), except `g` and `b`. In free play, ↑ ↓ change the volume, PgUp / PgDn the tempo, and Backspace clears the notes.

## Good to know

- Playback pauses when you switch to another tab or lock the screen.
- Imported scores, folders and edits are kept in this browser only. Safari may delete them if you do not open the site for a week; adding it to the home screen avoids that.
- With Bluetooth headphones the picture may run ahead of the sound, because not every browser reports the delay.
- `.mxl` files must use the usual compression (deflate or none).

## Build

```bash
rustup target add wasm32-unknown-unknown
cd web
npm install
npm run dev        # development, reloads when TypeScript changes
npm run build      # production build into web/dist
npm run preview    # serves web/dist at http://127.0.0.1:4173
```

Needs Rust 1.89 and Node 20 or newer. After changes to Rust code run `npm run core`.

`dist` is a plain static folder. It works on any web server, in any folder and without special
headers, but not from `file://`. Away from `localhost` it needs https, which browsers require for
AudioWorklet, MIDI and offline use. Let the server compress `.js`, `.css` and `.wasm`.

## Tests

```bash
cd web/core && cargo test    # commands and clock between the two engine instances, import, glyphs
npm test                     # the production build in the installed Google Chrome
npm run perf                 # frame rate, time per frame, share of time used by sound, sizes
node test/shots.mjs          # screenshots into test/out/shots
node test/safari.mjs <id of a booted iOS simulator>    # needs "Allow Remote Automation" in Safari
```

`?open=<n>&seek=<seconds>&read=page|scroll`, `?free` and `?lang=en|zh` go straight to a screen; `?debug` gives the
tests access to the app as `window.staveflow`. Set `STAVEFLOW_SCORES_URL` while building to take the
official library from another address; that server has to allow requests from other sites (CORS).

## How it works

Parsing, engraving, sequencing, synthesis and the playback state are the Rust code in `../src` and `../ios/core`, compiled to WebAssembly. TypeScript only draws, handles input and stores files. Drawing needs WebGL 2, sound needs AudioWorklet.

| Path | Contents |
|---|---|
| `core/src/lib.rs` | What the browser needs on top of the C interface of the iOS app: files from memory, flat arrays |
| `core/src/packet.rs` | Commands as bytes, from the page to the audio engine |
| `core/build.rs` | Takes the outlines of the glyphs in use from Bravura and Edwin, so that the fonts themselves are not downloaded |
| `scripts/core.mjs` | Compiles the engine, drops what TypeScript does not call, optimises |
| `src/engine/worklet.js` | The audio engine in its own WebAssembly instance; its callback is the clock |
| `src/engine/audio.ts` | AudioContext, soundfont, and the relation between the audio clock and the screen |
| `src/sounds.ts` | Piano sounds: list, download, storage |
| `src/download.ts` | Downloads of sounds and official scores |
| `src/model.ts` | Connects engine, sound, MIDI, storage and interface; keyboard shortcuts |
| `src/render` | WebGL 2, ported from the Metal renderer: static buffers per piece, colours chosen in the shader |
| `src/ui` | React: buttons, lists and panels. The stage is one canvas that React only gives a place |
| `sw.js` | Offline use after the first visit |

The same `.wasm` is loaded twice, because a page and an AudioWorklet can only share memory on
servers that send special headers. The page sends commands; the worklet answers about a hundred
times a second which part of the piece is audible when. The picture follows that, minus the output
latency the browser reports.
