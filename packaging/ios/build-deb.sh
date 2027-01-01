#!/bin/bash
# Builds .deb packages for jailbroken iPhones and iPads into target/ios-deb.
# Needs Xcode, dpkg-deb and `rustup target add aarch64-apple-ios`.
# Usage: packaging/ios/build-deb.sh [version]
set -euo pipefail
cd "$(dirname "$0")/../.."
version=${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
# Keep the folders of this Mac out of the programs that are given to others
cargo_home=${CARGO_HOME:-$HOME/.cargo}
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$PWD=/staveflow"
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$cargo_home=/cargo -ffile-prefix-map=$PWD=/staveflow"
IPHONEOS_DEPLOYMENT_TARGET=14.0 cargo build --release --locked --bin staveflow \
  --target aarch64-apple-ios --target-dir target/ios
out=target/ios-deb
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
mkdir -p "$out"

package() { # name, dpkg architecture, install prefix
  local root=$work/$1 deb=$out/staveflow_${version}_$1.deb
  mkdir -p "$root/DEBIAN" "$root$3/bin" "$root$3/share/doc/staveflow"
  cp target/ios/aarch64-apple-ios/release/staveflow "$root$3/bin/"
  # Not ldid: old versions only write SHA-1 signatures, which current iOS rejects
  codesign -f -s - -i io.github.1pone.staveflow --generate-entitlement-der \
    --entitlements packaging/ios/entitlements.plist "$root$3/bin/staveflow"
  chmod 755 "$root$3/bin/staveflow"
  cp LICENSE README.md assets/font/OFL.txt assets/font/Edwin-OFL.txt "$root$3/share/doc/staveflow/"
  cat > "$root/DEBIAN/control" <<EOF
Package: io.github.1pone.staveflow
Name: Staveflow
Version: $version
Architecture: $2
Maintainer: 1pone
Section: Multimedia
Depends: firmware (>= 15.0)
Homepage: https://github.com/1pone/staveflow
Description: A piano score player for the terminal
EOF
  dpkg-deb --root-owner-group -Zgzip -b "$root" "$deb"
}

package rootless iphoneos-arm64 /var/jb/usr
package roothide iphoneos-arm64e /usr
