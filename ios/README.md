# Staveflow for iOS

English | [简体中文](README.zh-CN.md)

The scrolling staff, waterfall and 88-key piano of [Staveflow](../README.md) as a native, touch-first app. It runs on iPhones and iPads with iOS 15 or later.

![The Entertainer in the iOS app on an iPad, with the left hand muted and a loop set](../docs/ipad.png)

## Install

The app is not in the App Store. Get the file for your device from [Releases](https://github.com/1pone/staveflow/releases), or [build it](#build).

| Your device | File | How |
|---|---|---|
| Rootless jailbreak, such as Dopamine | `staveflow-app_<version>_rootless.deb` | `sudo dpkg -i <file>` |
| roothide jailbreak, such as Relaxin | `staveflow-app_<version>_roothide.deb` | `sudo dpkg -i <file>` |
| TrollStore, or a sideloading tool that signs apps again | `Staveflow_<version>.ipa` | Open it in that tool |

If you are not sure which .deb you need, run `dpkg --print-architecture`: `iphoneos-arm64` is rootless, `iphoneos-arm64e` is roothide.

The automatic tests run in the iOS 17.5 simulator; on real devices the app has only been tried by hand.

## Use

**Library.** Tap a piece to open it. *Import* takes `.mid`, `.midi`, `.musicxml`, `.xml` and `.mxl` files; you can also send a file to Staveflow from another app. *中文* / *English* switches the language.

**Search, folders and editing.** The search field looks at titles, composers and folder names. Use *New folder* to make a folder; a score imported while a folder is open goes there. Swipe a piece to the left, or hold it, to delete it or to edit its title, composer, level and folder. Folders are renamed and deleted the same way; its pieces stay in the library. Built-in pieces you deleted can be restored at the end of the list.

**Official library.** Tap *Official library* (the books) to browse and search a growing collection of free scores. Tap a piece to download it, and again to open it; it is put in a folder with the name of the composer. The search accepts English and Chinese, nicknames, and numbers such as `op9 no2`. The licence and the author stand under each title. [More](../README.md#official-library)

**Piano sounds.** Tap *Sound* (♪) in the library. The upright piano is built in; the Yamaha C5 (86 MB) and Steinway B (68 MB) grands are downloaded when you choose them. You can also import your own `.sf2` soundfont. The choice is remembered, and the trash button frees the space again.

**Playing a score**

| To | Do this |
|---|---|
| Play or pause | Tap the staff or the waterfall, or ▶ |
| Move through the piece | Drag the staff, the waterfall or the progress bar; tap the measure number to go to a measure |
| See more or less of the waterfall | Pinch it |
| Practise one hand | Tap *Left* or *Right* to mute that hand and play it yourself |
| Loop a passage | Tap the loop button at the start, again at the end, and a third time to clear it |
| Reset the speed | Tap the percentage |
| Make more room for the staff | Tap the arrow next to the time to hide the controls. A play button stays over the waterfall, with an arrow to bring them back |

The piano keys can be played at any time. Notes you play are shown in green.

**Reading the score full screen.** Tap the arrows at the top right of a score to fill the screen with the staff, broken into lines like printed music. There are two ways to read; the button in the strip at the top switches between them, and the choice is remembered.

- **Pages** (book). The cursor goes through the page line by line, then the page turns. Tap the left or right edge or swipe to turn it yourself.
- **Scrolling** (scroll). The line that is played stays at the same height, and the music moves up by one line at its end. Drag to look elsewhere.

If you look elsewhere while the piece plays, the score stays where you put it; *Back to the cursor* follows the music again. Tap a note to go there. Pinch to change the size. Speed, volume and metronome are under *More*. The screen stays on. Bluetooth pedals that send arrow or page keys turn the pages.

**Following your playing.** With a MIDI keyboard connected, the strip has a button with piano keys. Tap it once; the choice is remembered. Play on from the cursor, or tap the note where you start; the cursor then stays with you, and the page turns as you play its last note, so your hands stay on the keys. A yellow band shows the next note to play, also when it is on the page that has just been turned to. A wrong note appears in red at the pitch you played, next to the right one, and stays until you play that place again; switching the button off removes all of them. It listens while the piece itself is paused. Either hand alone is enough. Wrong notes and repeated measures are fine: when you go back or start somewhere else, it finds you again after a few notes. Before it turns to another page it waits for several notes that fit, and a page you turned yourself stays. Where the score has the same music in several places, it takes the nearest one; tap a note to correct it.

**Free play.** Play on the screen with several fingers, or on a MIDI or computer keyboard. The staff and the waterfall show what you play.

![Free play, with the letters of a computer keyboard on the piano](../docs/ipad-free-play.png)

**In the background.** A piece plays on when you lock the screen or change to another app. The lock screen, Control Center and the Dynamic Island show what is playing, with play and pause, the position, and the previous and next piece of the same folder; the buttons of headphones work too. Playback pauses for a call and goes on afterwards, and pauses when headphones are unplugged. Going back to the library ends it. At the end of a piece it stops; the next one does not start by itself.

**MIDI keyboards** are found when you connect them, with velocity and the sustain pedal.

**Computer keyboards** use the [same keys as the terminal version](../README.md#usage), except `g` and `b`. While one is connected, the buttons of headphones work only when the app is not in front. In free play, ↑ ↓ change the volume, PgUp / PgDn the tempo, and Backspace clears the notes.

## Good to know

- Free play falls silent when you leave the app, and so does a piece you have not started.
- Installed from a .deb, the app shares its library with the command line version: a score deleted in one is gone from the other, and folders and edits are the same in both. Scores are in `~/Library/Application Support/staveflow`, inside the jailbreak root on roothide.
- Installed from the .ipa, scores are in the app's Documents folder, which the Files app shows.
- The [limits of the staff](../README.md#known-limitations) are those of the terminal version.

## Build

```bash
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
ios/build.sh        # also needs Xcode, xcodegen and dpkg-deb
```

This puts the three files above in `ios/build`, and the simulator app in `ios/build/products/Release-iphonesimulator/Staveflow.app` (`xcrun simctl install booted <path>`).

`ios/build.sh test <simulator id>` runs the Swift tests. Use an iPad simulator, because some look for buttons that phones keep under "More"; `cargo test` in `ios/core` tests the C interface.

## How it works

Parsing, engraving, sequencing and synthesis are the Rust code in `../src`. Swift only draws, handles input and plays the samples.

| Path | Contents |
|---|---|
| `core/include/staveflow_core.h` | The C interface, with its rules for threads and memory |
| `core/src` | Its implementation: playback state, and the clock that allows for output latency |
| `App/Render` | Metal: static buffers per piece, a glyph atlas, colours chosen in the shader |
| `App/AudioOutput.swift` | Audio session and the render callback, which is the clock |
| `App/AppModel.swift` | Connects the engine, sound, MIDI and the interface |
| `App/Storage.swift` | Finds the data folder |
| `App/Views` | SwiftUI controls |

Start the app with `-perf` to log the frame rate and the time per frame; `-open <n> -seek <seconds> -read page|scroll -play`, `-free`, `-folded yes|no` and `-lang en|zh` go straight to a screen (see `LaunchOptions` in `App/App.swift`).
