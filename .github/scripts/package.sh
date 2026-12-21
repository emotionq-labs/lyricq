#!/usr/bin/env bash
# Collect what scripts/bundle_gui.py built into ./dist with release names: the CLI archives
# (lyricq-<tag>-<target>), the installers (lyricq-gui-<tag>-<target>) and a .sha256 for each. Update
# signatures (.sig) are taken along when the build made them; latest-json.sh uses them.
#
# usage: package.sh <tag> <macos|windows|linux>
set -euo pipefail

tag="$1"
out="$PWD/dist"
mkdir -p "$out"

# cli <target>
cli() {
  local name="lyricq-$tag-$1" exe=lyricq
  case "$1" in *windows*) exe=lyricq.exe ;; esac
  if [ "$1" = x86_64-apple-darwin ] && ! arch -x86_64 /usr/bin/true 2> /dev/null; then
    echo "::warning::no Rosetta on this machine: the Intel program was not started"
  else
    "target/$1/release/$exe" --version
  fi
  mkdir "$name"
  cp "target/$1/release/$exe" LICENSE-MIT LICENSE-APACHE MODELS.md README.md "$name/"
  case "$1" in
    *windows*) 7z a "$out/$name.zip" "$name" > /dev/null ;;
    *) tar czf "$out/$name.tar.gz" "$name" ;;
  esac
  rm -r "$name"
}

# gui <pattern matching exactly one file> <asset suffix>
gui() {
  local found
  found=$(compgen -G "$1" || true)
  if [ "$(printf '%s\n' "$found" | grep -c .)" -ne 1 ]; then
    echo "expected exactly one file for '$1', found: ${found:-none}" >&2
    return 1
  fi
  cp "$found" "$out/lyricq-gui-$tag-$2"
  if [ -f "$found.sig" ]; then cp "$found.sig" "$out/lyricq-gui-$tag-$2.sig"; fi
}

case "$2" in
  macos)
    cli aarch64-apple-darwin
    cli x86_64-apple-darwin
    bundle=target/universal-apple-darwin/release/bundle
    gui "$bundle/dmg/*.dmg" universal-apple-darwin.dmg
    # An update replaces the .app itself, so it needs this archive instead of the dmg.
    if compgen -G "$bundle/macos/*.app.tar.gz" > /dev/null; then
      gui "$bundle/macos/*.app.tar.gz" universal-apple-darwin.app.tar.gz
    fi
    ;;
  windows)
    cli x86_64-pc-windows-msvc
    # The runtimes must be inside the programs (see release.yml).
    if grep -aqiE 'msvcp140|vcruntime140' target/x86_64-pc-windows-msvc/release/lyricq{,-gui}.exe; then
      echo "a program needs the Visual C++ redistributable" >&2
      exit 1
    fi
    bundle=target/x86_64-pc-windows-msvc/release/bundle
    gui "$bundle/nsis/*-setup.exe" x86_64-pc-windows-msvc-setup.exe
    # MSI rejects pre-release versions, so it is only built for stable ones.
    if compgen -G "$bundle/msi/*.msi" > /dev/null; then gui "$bundle/msi/*.msi" x86_64-pc-windows-msvc.msi; fi
    ;;
  linux)
    cli x86_64-unknown-linux-gnu
    bundle=target/x86_64-unknown-linux-gnu/release/bundle
    gui "$bundle/appimage/*.AppImage" x86_64-unknown-linux-gnu.AppImage
    gui "$bundle/deb/*.deb" x86_64-unknown-linux-gnu.deb
    ;;
  *)
    echo "unknown kind: $2" >&2
    exit 2
    ;;
esac

cd "$out"
for f in lyricq-*; do
  case "$f" in *.sha256 | *.sig) continue ;; esac
  if command -v sha256sum > /dev/null; then sha256sum "$f" > "$f.sha256"; else shasum -a 256 "$f" > "$f.sha256"; fi
done
ls -l
