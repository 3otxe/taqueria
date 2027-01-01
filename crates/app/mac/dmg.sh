#!/bin/bash
# the drag to install window: dmg.sh <taqueria.app> <out.dmg>
# finder lays the window out n remembers it, so this needs a mac with someone logged in
set -euo pipefail
cd "$(dirname "$0")/../../.."
app=$1 out=$2
[ -e /Volumes/taqueria ] && { echo "eject the other taqueria disk first"; exit 1; }
tmp=$(mktemp -d)
trap 'hdiutil detach /Volumes/taqueria -quiet 2>/dev/null || true; rm -rf "$tmp"' EXIT
mkdir -p "$tmp/disk"
ditto "$app" "$tmp/disk/taqueria.app"
ln -s /Applications "$tmp/disk/Applications"
hdiutil create -quiet -volname taqueria -srcfolder "$tmp/disk" -fs HFS+ -format UDRW "$tmp/rw.dmg"
hdiutil attach "$tmp/rw.dmg" -noautoopen -quiet
osascript <<'A'
tell application "Finder"
  tell disk "taqueria"
    open
    set current view of container window to icon view
    set toolbar visible of container window to false
    set statusbar visible of container window to false
    set bounds of container window to {300, 200, 960, 652}
    set o to icon view options of container window
    set arrangement of o to not arranged
    set icon size of o to 128
    set text size of o to 13
    set background picture of o to (POSIX file "/Volumes/taqueria/taqueria.app/Contents/Resources/background.tiff" as alias)
    set position of item "taqueria.app" of container window to {152, 176}
    set position of item "Applications" of container window to {484, 176}
    set extension hidden of item "taqueria.app" to true
    update without registering applications
    delay 2
    close
  end tell
end tell
A
rm -rf /Volumes/taqueria/.fseventsd
sync
hdiutil detach /Volumes/taqueria -quiet
mkdir -p "$(dirname "$out")"
hdiutil convert "$tmp/rw.dmg" -quiet -ov -format ULFO -o "$out"
echo "$out"
