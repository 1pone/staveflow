#!/bin/bash
# Packs the device build as an .ipa and two .deb files, all signed ad hoc, into ios/build.
# Usage: ios/package.sh <version>   (after `ios/build.sh device`)
set -euo pipefail
cd "$(dirname "$0")"
version=$1
app=build/products/Release-iphoneos/Staveflow.app
id=io.github.1pone.staveflow.app
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
export COPYFILE_DISABLE=1

fill() { # destination folder, codesign arguments
  local to=$1/Staveflow.app
  shift
  mkdir -p "$(dirname "$to")"
  cp -R "$app" "$to"
  cp ../LICENSE "$to/LICENSE.txt"
  cp ../assets/font/OFL.txt "$to/Bravura-OFL.txt"
  cp ../assets/font/Edwin-OFL.txt "$to/Edwin-OFL.txt"
  xattr -cr "$to"
  chmod 755 "$to/Staveflow"
  strip -Sx "$to/Staveflow" # debug information, which also names folders of this Mac
  # Not ldid: old versions only write SHA-1 signatures, which current iOS rejects
  codesign -f -s - -i $id "$@" "$to"
}

# TrollStore, or any tool that signs again: a normal sandboxed app
fill "$work/ipa/Payload"
rm -f "build/Staveflow_$version.ipa"
(cd "$work/ipa" && zip -qry - Payload) > "build/Staveflow_$version.ipa"

deb() { # name, dpkg architecture, install prefix, shell
  local root=$work/$1
  fill "$root$3/Applications" --generate-entitlement-der --entitlements entitlements-jailbreak.plist
  mkdir -p "$root/DEBIAN"
  cat > "$root/DEBIAN/control" <<C
Package: $id
Name: Staveflow for iOS
Version: $version
Architecture: $2
Maintainer: 1pone
Section: Multimedia
Depends: firmware (>= 15.0), uikittools
Homepage: https://github.com/1pone/staveflow
Description: A piano score player: scrolling staff, waterfall and piano
C
  # Puts the icon on the home screen, and takes it away again
  printf '#!%s\nuicache -p %s/Applications/Staveflow.app || true\nexit 0\n' "$4" "$3" > "$root/DEBIAN/postinst"
  printf '#!%s\n[ "$1" = upgrade ] || uicache -u %s/Applications/Staveflow.app || true\nexit 0\n' "$4" "$3" > "$root/DEBIAN/prerm"
  chmod 755 "$root/DEBIAN/postinst" "$root/DEBIAN/prerm"
  dpkg-deb --root-owner-group -Zgzip -b "$root" "build/staveflow-app_${version}_$1.deb"
}

deb rootless iphoneos-arm64 /var/jb /var/jb/bin/sh
deb roothide iphoneos-arm64e "" /bin/sh
ls -lh build/*.ipa build/*.deb
