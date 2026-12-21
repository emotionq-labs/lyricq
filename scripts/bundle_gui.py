#!/usr/bin/env python3
"""Build the desktop app with the command line tool inside (needs `cargo install tauri-cli`).

The app offers to install the `lyricq` CLI it ships, so the CLI is built first and handed to Tauri
as an external binary. That lives in tauri.bundle.conf.json, not tauri.conf.json: Tauri refuses to
build without the file, which would break a plain `cargo build` or `cargo test`.

With TAURI_SIGNING_PRIVATE_KEY set (the key or the path of its file), it also makes the signed packages for in-app updates;
scripts/update_manifest.py lists them for the app.

Usage: bundle_gui.py [--metal] [-- tauri build options, e.g. --bundles app]
"""
import json, os, shutil, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GUI = os.path.join(ROOT, "crates", "lyricq-gui")


def main():
    argv = sys.argv[1:]
    extra = argv[argv.index("--") + 1:] if "--" in argv else []
    own = argv[:argv.index("--")] if "--" in argv else argv
    if set(own) - {"--metal"}:
        sys.exit(__doc__)
    features = ["--features", "metal"] if "--metal" in own else []
    info = subprocess.run(["rustc", "-vV"], check=True, capture_output=True, text=True).stdout
    host = next(l.split()[1] for l in info.splitlines() if l.startswith("host:"))
    exe = ".exe" if "windows" in host else ""

    subprocess.run(["cargo", "build", "--release", "-p", "lyricq-cli"] + features, cwd=ROOT, check=True)
    target = os.environ.get("CARGO_TARGET_DIR", os.path.join(ROOT, "target"))
    dest = os.path.join(GUI, "binaries")
    os.makedirs(dest, exist_ok=True)
    shutil.copyfile(os.path.join(target, "release", "lyricq" + exe), os.path.join(dest, f"lyricq-{host}{exe}"))
    os.chmod(os.path.join(dest, f"lyricq-{host}{exe}"), 0o755)
    signed = []
    if os.environ.get("TAURI_SIGNING_PRIVATE_KEY"):
        signed = ["--config", json.dumps({"bundle": {"createUpdaterArtifacts": True}})]
    subprocess.run(["cargo", "tauri", "build", "--config", "tauri.bundle.conf.json"] + signed + features + extra,
                   cwd=GUI, check=True)


if __name__ == "__main__":
    main()
