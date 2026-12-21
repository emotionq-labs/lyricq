#!/usr/bin/env python3
"""Write latest.json, the file the desktop app reads to find an update.

Upload it to the GitHub release together with the packages it names. The packages and their .sig
files come from `scripts/bundle_gui.py` with TAURI_SIGNING_PRIVATE_KEY set.

Usage: update_manifest.py VERSION BASE_URL TARGET=FILE... > latest.json
  BASE_URL  folder the packages are served from,
            e.g. https://github.com/emotionq-labs/lyricq/releases/download/v0.2.0
  TARGET    darwin-aarch64, darwin-x86_64 (LyricQ.app.tar.gz; a universal build serves both),
            linux-x86_64-appimage, linux-x86_64-deb, windows-x86_64-nsis, windows-x86_64-msi
"""
import base64, datetime, json, os, re, sys
from urllib.parse import quote

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def notes(version):
    """This version's section of CHANGELOG.md, shown in the app."""
    text = open(os.path.join(ROOT, "CHANGELOG.md"), encoding="utf-8").read()
    m = re.search(rf"^## \[{re.escape(version)}\][^\n]*\n(.*?)(?=^## \[|\Z)", text, re.M | re.S)
    if not m or not m.group(1).strip():
        sys.exit(f"no section for {version} in CHANGELOG.md")
    return m.group(1).strip()


def main():
    if len(sys.argv) < 4 or not all("=" in a for a in sys.argv[3:]):
        sys.exit(__doc__)
    version, base = sys.argv[1].lstrip("v"), sys.argv[2].rstrip("/")
    platforms = {}
    for arg in sys.argv[3:]:
        target, path = arg.split("=", 1)
        if not os.path.isfile(path):
            sys.exit(f"{path} does not exist")
        sig = open(path + ".sig", encoding="utf-8").read().strip()
        # The app rejects a package signed for another version, so find that out now.
        if not re.search(rf"\bversion:v?{re.escape(version)}(\s|$)", base64.b64decode(sig).decode()):
            sys.exit(f"{path} was not signed for version {version}")
        platforms[target] = {"signature": sig, "url": f"{base}/{quote(os.path.basename(path))}"}
    now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    json.dump({"version": version, "notes": notes(version), "pub_date": now, "platforms": platforms},
              sys.stdout, indent=2, ensure_ascii=False)
    print()


if __name__ == "__main__":
    main()
