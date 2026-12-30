#!/bin/bash
# Builds the iOS app. Everything ends up in ios/build, which git ignores.
#
#   ios/build.sh            engine, simulator app, device app and the packages
#   ios/build.sh core       only the engine (XCFramework) and the Xcode project
#   ios/build.sh sim        app for the simulator
#   ios/build.sh device     app for iPhones and iPads, unsigned
#   ios/build.sh package    .ipa and both .deb files (after `device`)
#   ios/build.sh test <simulator id>     Swift tests
#
# Needs Xcode, xcodegen, dpkg-deb and
#   rustup target add aarch64-apple-ios aarch64-apple-ios-sim
set -euo pipefail
cd "$(dirname "$0")"
export IPHONEOS_DEPLOYMENT_TARGET=15.0
jobs=${JOBS:-4}
out=build
version=$(sed -n 's/^version = "\(.*\)"/\1/p' ../Cargo.toml | head -1)
mkdir -p $out

core() {
  local target=$out/cargo-ios name=libstaveflow_core.a
  # Keep the folders of this Mac out of the programs that are given to others
  local home=${CARGO_HOME:-$HOME/.cargo} root
  root=$(cd .. && pwd)
  export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$home=/cargo --remap-path-prefix=$root=/staveflow"
  export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$home=/cargo -ffile-prefix-map=$root=/staveflow"
  CARGO_TARGET_DIR=$target cargo build --release --locked -j "$jobs" --manifest-path core/Cargo.toml \
    --target aarch64-apple-ios --target aarch64-apple-ios-sim
  rm -rf $out/StaveflowCore.xcframework
  xcodebuild -create-xcframework \
    -library $target/aarch64-apple-ios/release/$name -headers core/include \
    -library $target/aarch64-apple-ios-sim/release/$name -headers core/include \
    -output $out/StaveflowCore.xcframework
  xcodegen generate --quiet
}

# Builds a target rather than a scheme: schemes insist on the platform download that belongs to
# the newest SDK, although nothing here uses it.
xcode() { # log name, arguments for xcodebuild; prints the log only if it fails
  local log=$out/xcodebuild-$1.log
  shift
  if ! xcodebuild -project Staveflow.xcodeproj -jobs "$jobs" SYMROOT="$PWD/$out/products" \
    OBJROOT="$PWD/$out/obj" MARKETING_VERSION="$version" COMPILER_INDEX_STORE_ENABLE=NO \
    "$@" > "$log" 2>&1; then
    grep -E "error:|failed|FAILED" "$log" | sort -u | head -40 >&2
    echo "Full log: ios/$log" >&2
    return 1
  fi
}

sim() {
  xcode sim build -target Staveflow -sdk iphonesimulator -configuration Release
  echo "ios/$out/products/Release-iphonesimulator/Staveflow.app"
}

device() {
  xcode device build -target Staveflow -sdk iphoneos -configuration Release CODE_SIGNING_ALLOWED=NO
  echo "ios/$out/products/Release-iphoneos/Staveflow.app"
}

run_tests() {
  xcode test build -target StaveflowTests -target StaveflowUITests -sdk iphonesimulator -configuration Debug
  # The tests make a virtual MIDI keyboard, which iOS only allows with this background mode
  local app=$out/products/Debug-iphonesimulator/Staveflow.app
  plutil -replace UIBackgroundModes -json '["audio"]' "$app/Info.plist"
  codesign -f -s - --preserve-metadata=entitlements "$app" 2> /dev/null
  tools/test.sh "$@"
}

case ${1:-all} in
  core) core ;;
  sim) sim ;;
  device) device ;;
  package) ./package.sh "$version" ;;
  test) run_tests "${@:2}" ;;
  all) core && sim && device && ./package.sh "$version" ;;
  *) sed -n '2,14s/^# \{0,1\}//p' "$0" && exit 1 ;;
esac
