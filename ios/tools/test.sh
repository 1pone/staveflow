#!/bin/bash
# Swift tests on a simulator: ios/build.sh test <simulator id> [arguments for xcodebuild]
# Runs from a hand-written .xctestrun because `xcodebuild test` needs the platform download of
# the newest SDK. Rendered frames and screenshots go to build/shots, or to RENDER_OUT.
set -euo pipefail
export RENDER_OUT=${RENDER_OUT-$(cd "$(dirname "$0")/.." && pwd)/build/shots}
[ -z "$RENDER_OUT" ] || mkdir -p "$RENDER_OUT"
cd "$(dirname "$0")/.."
id=$1
shift
log=build/test-$id.log
products=$PWD/build/products
run=$products/Staveflow-$id.xctestrun
lib=__PLATFORMS__/iPhoneSimulator.platform/Developer
env="<key>RENDER_OUT</key><string>${RENDER_OUT:-}</string>"
[ -n "${RENDER_OUT:-}" ] || env=
paths="<key>DYLD_FRAMEWORK_PATH</key><string>$lib/Library/Frameworks:$lib/Library/PrivateFrameworks</string><key>DYLD_LIBRARY_PATH</key><string>$lib/usr/lib</string>"
cat > "$run" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>__xctestrun_metadata__</key><dict><key>FormatVersion</key><integer>1</integer></dict>
<key>StaveflowTests</key><dict>
<key>BlueprintName</key><string>StaveflowTests</string>
<key>ProductModuleName</key><string>StaveflowTests</string>
<key>IsAppHostedTestBundle</key><true/>
<key>TestHostBundleIdentifier</key><string>io.github.1pone.staveflow.app</string>
<key>TestHostPath</key><string>__TESTROOT__/Debug-iphonesimulator/Staveflow.app</string>
<key>TestBundlePath</key><string>__TESTHOST__/PlugIns/StaveflowTests.xctest</string>
<key>EnvironmentVariables</key><dict>$env</dict>
<key>TestingEnvironmentVariables</key><dict>
<key>DYLD_INSERT_LIBRARIES</key><string>$lib/usr/lib/libXCTestBundleInject.dylib</string>
<key>XCInjectBundleInto</key><string>unused</string>$paths</dict>
</dict>
<key>StaveflowUITests</key><dict>
<key>BlueprintName</key><string>StaveflowUITests</string>
<key>ProductModuleName</key><string>StaveflowUITests</string>
<key>IsUITestBundle</key><true/>
<key>IsXCTRunnerHostedTestBundle</key><true/>
<key>TestHostBundleIdentifier</key><string>io.github.1pone.staveflow.uitests.xctrunner</string>
<key>TestHostPath</key><string>__TESTROOT__/Debug-iphonesimulator/StaveflowUITests-Runner.app</string>
<key>UITargetAppPath</key><string>__TESTROOT__/Debug-iphonesimulator/Staveflow.app</string>
<key>TestBundlePath</key><string>__TESTHOST__/PlugIns/StaveflowUITests.xctest</string>
<key>EnvironmentVariables</key><dict>$env</dict>
<key>TestingEnvironmentVariables</key><dict>$paths</dict>
</dict>
</dict></plist>
P
# UI tests start whatever copy is installed, so install this one
xcrun simctl install "$id" "$products/Debug-iphonesimulator/Staveflow.app"
xcodebuild test-without-building -xctestrun "$run" -destination "id=$id" \
  -derivedDataPath "$PWD/build/DerivedData" "$@" > "$log" 2>&1 && ok=0 || ok=$?
grep -E "Test Case .*(passed|failed)|error:|Executed" "$log" || tail -20 "$log"
exit $ok
