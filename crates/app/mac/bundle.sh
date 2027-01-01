#!/bin/bash
# puts taqueria.app together: bundle.sh <icon folder> <binary>... (one per cpu, they get merged)
# the icon folder holds Assets.car n taqueria.icns from the mac workflow. ends up in target/mac
set -euo pipefail
cd "$(dirname "$0")/../../.."
icon=$1
shift
app=target/mac/taqueria.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create "$@" -output "$app/Contents/MacOS/taqueria"
strip -x "$app/Contents/MacOS/taqueria"
cp "$icon/Assets.car" "$icon/taqueria.icns" "$app/Contents/Resources/"
nice swift crates/app/mac/icon.swift "$app/Contents/Resources/taqueria.icns" assets/brand/logo.png
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
sed "s/@VERSION@/$version/" crates/app/mac/Info.plist > "$app/Contents/Info.plist"
# the dmg window's background lives in here, so the disk needs no hidden folder
cp assets/brand/dmg/background.tiff "$app/Contents/Resources/"
codesign --force --sign - "$app"
echo "$app"
