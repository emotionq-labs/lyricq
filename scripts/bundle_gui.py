#!/usr/bin/env python3
"""Build the desktop app with the command line tool inside (needs `cargo install tauri-cli`).

The app offers to install the `lyricq` CLI it ships, so the CLI is built first and handed to Tauri
as an external binary. That lives in tauri.bundle.conf.json, not tauri.conf.json: Tauri refuses to
build without the file, which would break a plain `cargo build` or `cargo test`.

With TAURI_SIGNING_PRIVATE_KEY set (the key or the path of its file), it also makes the signed
packages for in-app updates; scripts/update_manifest.py lists them for the app.

Usage: bundle_gui.py [--metal] [--target TRIPLE] [-- tauri build options, e.g. --bundles app]
  TRIPLE  as for cargo, or universal-apple-darwin (Apple silicon and Intel in one app)
"""
import argparse, json, os, shutil, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GUI = os.path.join(ROOT, "crates", "lyricq-gui")
UNIVERSAL = "universal-apple-darwin"


def host():
    info = subprocess.run(["rustc", "-vV"], check=True, capture_output=True, text=True).stdout
    return next(l.split()[1] for l in info.splitlines() if l.startswith("host:"))


def main():
    argv = sys.argv[1:]
    cut = argv.index("--") if "--" in argv else len(argv)
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--metal", action="store_true")
    ap.add_argument("--target")
    args, extra = ap.parse_args(argv[:cut]), argv[cut + 1:]
    features = ["--features", "metal"] if args.metal else []
    target_dir = os.environ.get("CARGO_TARGET_DIR", os.path.join(ROOT, "target"))
    dest = os.path.join(GUI, "binaries")
    os.makedirs(dest, exist_ok=True)

    built = []
    triples = ["aarch64-apple-darwin", "x86_64-apple-darwin"] if args.target == UNIVERSAL else [args.target]
    for triple in triples:
        flag = ["--target", triple] if triple else []
        subprocess.run(["cargo", "build", "--release", "--locked", "-p", "lyricq-cli"] + flag + features,
                       cwd=ROOT, check=True)
        name = triple or host()
        exe = ".exe" if "windows" in name else ""
        built.append(os.path.join(dest, f"lyricq-{name}{exe}"))
        shutil.copyfile(os.path.join(target_dir, triple or "", "release", "lyricq" + exe), built[-1])
        os.chmod(built[-1], 0o755)
    if args.target == UNIVERSAL:
        subprocess.run(["lipo", "-create", *built, "-output", os.path.join(dest, f"lyricq-{UNIVERSAL}")], check=True)

    signed = []
    if os.environ.get("TAURI_SIGNING_PRIVATE_KEY"):
        signed = ["--config", json.dumps({"bundle": {"createUpdaterArtifacts": True}})]
    flag = ["--target", args.target] if args.target else []
    subprocess.run(["cargo", "tauri", "build", "--config", "tauri.bundle.conf.json"] + flag + signed + features + extra,
                   cwd=GUI, check=True)


if __name__ == "__main__":
    main()
