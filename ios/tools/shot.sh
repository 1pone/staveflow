#!/bin/bash
# Starts the simulator app with options and takes a screenshot after a delay:
#   ios/tools/shot.sh <simulator id> <out.png> <seconds> [options, see LaunchOptions in App.swift]
set -euo pipefail
id=$1 out=$2 wait=$3
shift 3
xcrun simctl terminate "$id" io.github.1pone.staveflow.app 2>/dev/null || true
xcrun simctl launch "$id" io.github.1pone.staveflow.app "$@" >/dev/null
sleep "$wait"
xcrun simctl io "$id" screenshot "$out" 2>/dev/null
