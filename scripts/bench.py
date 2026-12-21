#!/usr/bin/env python3
"""Run lyricq on a set of reference songs and report line-start accuracy per song and overall.

The manifest is a JSON list kept outside the repository (reference songs are usually private):
  [{"name": "song", "audio": "/path/song.wav", "lyrics": "/path/song.txt", "reference": "/path/song.csv"}]

Usage: bench.py <manifest.json> <out-dir> [--lyricq=PATH] [--reuse] -- [lyricq align options...]
Timelines are written to <out-dir>/<name>.json; --reuse skips songs whose JSON already exists.
c≤0.2 is the share of lines within 0.2 s after removing each song's median error: reference files
differ in how long before the voice they start a line, so use it to compare builds across songs.
"""
import json, os, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from eval_lines import evaluate, summary  # noqa: E402


def main():
    argv = sys.argv[1:]
    extra = []
    if "--" in argv:
        k = argv.index("--")
        argv, extra = argv[:k], argv[k + 1:]
    pos = [a for a in argv if not a.startswith("--")]
    lyricq = next((a.split("=", 1)[1] for a in argv if a.startswith("--lyricq=")), "lyricq")
    reuse = "--reuse" in argv
    songs = json.load(open(pos[0], encoding="utf-8"))
    out = pos[1]
    os.makedirs(out, exist_ok=True)
    all_errs, total_time, centred = [], 0.0, 0.0
    print(f"{'song':<28} {'lines':>5} {'MAE':>6} {'med':>6} {'sign':>6} {'≤0.3':>6} {'≤0.5':>6} {'≤1':>6} {'c≤0.2':>6} {'time':>6}")
    for s in songs:
        dest = os.path.join(out, s["name"] + ".json")
        elapsed = 0.0
        if not (reuse and os.path.exists(dest)):
            tmp = os.path.join(out, "_run")
            os.makedirs(tmp, exist_ok=True)
            t = time.time()
            cmd = [lyricq, "align", s["audio"], "-l", s["lyrics"], "-f", "json", "-o", tmp,
                   "--overwrite", "-q"] + extra
            r = subprocess.run(cmd, capture_output=True, text=True)
            elapsed = time.time() - t
            if r.returncode not in (0, 5):
                print(f"{s['name']:<28} failed: {r.stderr.strip()[:100]}")
                continue
            stem = os.path.splitext(os.path.basename(s["audio"]))[0]
            os.replace(os.path.join(tmp, stem + ".json"), dest)
        total_time += elapsed
        pairs, nref, _ = evaluate(dest, s["reference"])
        errs = [h - r for r, h, _ in pairs]
        all_errs += errs
        m = summary(errs)
        centred += m["c02"] * m["lines"]
        note = "" if len(pairs) == nref else f"  (paired {len(pairs)}/{nref})"
        print(f"{s['name']:<28} {m['lines']:>5} {m['mae']:>6.3f} {m['median']:>6.3f} {m['signed']:>+6.2f} "
              f"{m['w03']:>5.1f}% {m['w05']:>5.1f}% {m['w10']:>5.1f}% {m['c02']:>5.1f}% {elapsed:>5.1f}s{note}")
    m = summary(all_errs)
    print(f"{'ALL':<28} {m['lines']:>5} {m['mae']:>6.3f} {m['median']:>6.3f} {m['signed']:>+6.2f} "
          f"{m['w03']:>5.1f}% {m['w05']:>5.1f}% {m['w10']:>5.1f}% {centred / m['lines']:>5.1f}% {total_time:>5.1f}s")


if __name__ == "__main__":
    main()
