#!/usr/bin/env python3
"""Compare line start times of a lyricq JSON timeline with a reference CSV.

Reference CSV columns: start time, end time, lyrics (header row; times as mm:ss.mmm or
hh:mm:ss.mmm). Rows whose lyrics are wrapped in parentheses, e.g. "(intro)", are skipped.
Usage: eval_lines.py <timeline.json> <reference.csv> [--offset-ms N] [--verbose]
"""
import csv, json, sys, statistics


def parse_time(s):
    parts = [float(p) for p in s.strip().split(":")]
    sec = 0.0
    for p in parts:
        sec = sec * 60 + p
    return int(round(sec * 1000))


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    verbose = "--verbose" in sys.argv
    offset = 0
    for a in sys.argv[1:]:
        if a.startswith("--offset-ms="):
            offset = int(a.split("=", 1)[1])
    tl = json.load(open(args[0], encoding="utf-8"))
    with open(args[1], encoding="utf-8-sig") as f:
        rows = list(csv.reader(f))[1:]
    ref = [(parse_time(r[0]), r[2].strip()) for r in rows
           if len(r) >= 3 and r[2].strip() and not (r[2].strip().startswith("(") and r[2].strip().endswith(")"))]
    hyp = [(l["start_ms"] + offset, l["text"]) for l in tl["lines"]]
    if len(ref) != len(hyp):
        print(f"warning: {len(ref)} reference lines vs {len(hyp)} timeline lines; comparing in order")
    errs = []
    for (rt, rtext), (ht, htext) in zip(ref, hyp):
        e = ht - rt
        errs.append(e)
        if verbose:
            flag = "" if abs(e) <= 300 else ("  <-- " if abs(e) <= 1000 else "  <== ")
            print(f"{rt/1000:8.2f} {ht/1000:8.2f} {e/1000:+7.2f}{flag} {rtext}")
    a = [abs(e) for e in errs]
    within = lambda t: sum(1 for x in a if x <= t) / len(a) * 100
    print(f"lines {len(a)}  MAE {statistics.mean(a)/1000:.3f}s  median {statistics.median(a)/1000:.3f}s  "
          f"mean signed {statistics.mean(errs)/1000:+.3f}s")
    print(f"within 0.3s {within(300):.1f}%  0.5s {within(500):.1f}%  1.0s {within(1000):.1f}%")


if __name__ == "__main__":
    main()
