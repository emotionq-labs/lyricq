#!/usr/bin/env bash
# Write <dir>/latest.json from the signed packages in <dir>, then remove the .sig files (the manifest
# holds their content). Every platform must be there, except MSI, which pre-releases do not have.
#
# usage: latest-json.sh <tag> <dir>
set -euo pipefail

tag="$1" dir="$2"
gui="$dir/lyricq-gui-$tag"
targets=(
  "darwin-aarch64=$gui-universal-apple-darwin.app.tar.gz"
  "darwin-x86_64=$gui-universal-apple-darwin.app.tar.gz"
  "windows-x86_64-nsis=$gui-x86_64-pc-windows-msvc-setup.exe"
  "linux-x86_64-appimage=$gui-x86_64-unknown-linux-gnu.AppImage"
  "linux-x86_64-deb=$gui-x86_64-unknown-linux-gnu.deb"
)
msi="$gui-x86_64-pc-windows-msvc.msi"
if [ -f "$msi" ]; then targets+=("windows-x86_64-msi=$msi"); fi
python3 "$(dirname "$0")/../../scripts/update_manifest.py" "$tag" \
  "https://github.com/emotionq-labs/lyricq/releases/download/$tag" "${targets[@]}" > "$dir/latest.json"
rm "$dir"/*.sig
