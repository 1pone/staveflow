# Staveflow for iPad

A native app around the same engine as the terminal version. Parsing, engraving, sequencing and
synthesis are the Rust code in `../src`; Swift only draws, handles input and plays the samples.
It needs iOS 15 and also runs on iPhones.

## Build

```bash
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
ios/build.sh        # also needs Xcode, xcodegen and dpkg-deb
```

This makes, in `ios/build`:

| File | For |
|---|---|
| `Staveflow_<version>.ipa` | TrollStore, or a sideloading tool that signs it again |
| `staveflow-app_<version>_rootless.deb` | Rootless jailbreaks (`iphoneos-arm64`) |
| `staveflow-app_<version>_roothide.deb` | roothide jailbreaks (`iphoneos-arm64e`) |
| `products/Release-iphonesimulator/Staveflow.app` | Simulator: `xcrun simctl install booted <path>` |

`ios/build.sh test <simulator id>` runs the Swift tests, on an iPad: some look for buttons that
phones keep under "More"; `cargo test` in `ios/core` tests the C interface.

Install a .deb with `dpkg -i <file>` as root; it runs `uicache` itself.

## Where scores are kept

Installed from the .ipa, in the app's Documents folder, which the Files app shows. Installed from a
.deb, in the folder of the command line version, `~/Library/Application Support/staveflow` (inside
the jailbreak root on roothide), so both share one library.

## Small screens

The arrow next to the time folds the controls under a score away. Their space goes to the staff, and
a play button floats over the waterfall. The app remembers the choice; at first they are shown.

## Parts

| Path | Contents |
|---|---|
| `core/include/staveflow_core.h` | The C interface, with its rules for threads and memory |
| `core/src` | Its implementation: playback state, and the clock that allows for output latency |
| `App/Render` | Metal: static buffers per piece, a glyph atlas, colours chosen in the shader |
| `App/AudioOutput.swift` | Audio session and the render callback, which is the clock |
| `App/AppModel.swift` | Connects the engine, sound, MIDI and the interface |
| `App/Storage.swift` | Finds the data folder |
| `App/Views` | SwiftUI controls |

Start the app with `-perf` to log the frame rate and the time per frame; `-open <n> -seek <seconds> -play`,
`-free`, `-folded yes|no` and `-lang en|zh` go straight to a screen (see `LaunchOptions` in `App/App.swift`).
