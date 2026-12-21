#!/usr/bin/env python3
"""Compare line start times of a lyricq JSON timeline with a reference CSV.

Reference CSV: header row, then start time, end time, lyrics (times as mm:ss.mmm or hh:mm:ss.mmm).
Rows whose lyrics are wrapped in parentheses, e.g. "(intro)", are skipped. Reference rows are
paired with timeline lines by text (monotonic alignment on normalized text), so a reference that
splits or merges lines differently from the lyrics file still compares the right starts: a
timeline line is compared with the first reference row it begins with.

Usage: eval_lines.py <timeline.json> <reference.csv> [--offset-ms=N] [--verbose]
"""
import csv, difflib, json, statistics, sys, unicodedata


def parse_time(s):
    sec = 0.0
    for p in s.strip().split(":"):
        sec = sec * 60 + float(p)
    return int(round(sec * 1000))


def norm(text):
    t = unicodedata.normalize("NFKC", text).lower()
    return "".join(c for c in t if c.isalnum())


def read_reference(path):
    with open(path, encoding="utf-8-sig") as f:
        rows = list(csv.reader(f))[1:]
    out = []
    for r in rows:
        if len(r) < 3:
            continue
        text = r[2].strip()
        if not text or (text.startswith("(") and text.endswith(")")):
            continue
        out.append((parse_time(r[0]), text))
    return out


def similarity(a, b):
    """How well the shorter of two normalized texts matches the start of the longer one."""
    k = min(len(a), len(b))
    if k < 2:
        return 1.0 if a and a == b else 0.0
    return difflib.SequenceMatcher(None, a[:k], b[:k], autojunk=False).ratio()


def pair(ref, hyp, min_sim=0.6):
    """Monotonic pairing of reference rows and timeline lines maximizing total similarity."""
    rn = [norm(t) for _, t in ref]
    hn = [norm(t) for _, t in hyp]
    n, m = len(rn), len(hn)
    best = [[0.0] * (m + 1) for _ in range(n + 1)]
    move = [[0] * (m + 1) for _ in range(n + 1)]
    for i in range(n - 1, -1, -1):
        for j in range(m - 1, -1, -1):
            options = [(best[i + 1][j], 1), (best[i][j + 1], 2)]
            s = similarity(rn[i], hn[j])
            if s >= min_sim:
                options.append((best[i + 1][j + 1] + s, 3))
            best[i][j], move[i][j] = max(options)
    pairs, i, j = [], 0, 0
    while i < n and j < m:
        if move[i][j] == 3:
            pairs.append((i, j))
            i, j = i + 1, j + 1
        elif move[i][j] == 1:
            i += 1
        else:
            j += 1
    return pairs


def evaluate(timeline_path, reference_path, offset_ms=0):
    """List of (reference ms, timeline ms, reference text) for every paired line."""
    tl = json.load(open(timeline_path, encoding="utf-8"))
    ref = read_reference(reference_path)
    hyp = [(l["start_ms"] + offset_ms, l["text"]) for l in tl["lines"]]
    return [(ref[i][0], hyp[j][0], ref[i][1]) for i, j in pair(ref, hyp)], len(ref), len(hyp)


def summary(errs):
    a = [abs(e) for e in errs]
    # References differ in how far they start a line before the voice; c02 ignores that habit.
    mid = statistics.median(errs)
    within = lambda t: sum(1 for x in a if x <= t) / len(a) * 100
    return {
        "lines": len(a),
        "mae": statistics.mean(a) / 1000,
        "median": statistics.median(a) / 1000,
        "signed": statistics.mean(errs) / 1000,
        "w03": within(300),
        "w05": within(500),
        "w10": within(1000),
        "c02": sum(1 for e in errs if abs(e - mid) <= 200) / len(errs) * 100,
    }


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    verbose = "--verbose" in sys.argv
    offset = 0
    for a in sys.argv[1:]:
        if a.startswith("--offset-ms="):
            offset = int(a.split("=", 1)[1])
    pairs, nref, nhyp = evaluate(args[0], args[1], offset)
    if len(pairs) < max(nref, nhyp):
        print(f"note: paired {len(pairs)} of {nref} reference rows / {nhyp} timeline lines")
    errs = []
    for rt, ht, text in pairs:
        e = ht - rt
        errs.append(e)
        if verbose:
            flag = "" if abs(e) <= 300 else ("  <-- " if abs(e) <= 1000 else "  <== ")
            print(f"{rt/1000:8.2f} {ht/1000:8.2f} {e/1000:+7.2f}{flag} {text}")
    s = summary(errs)
    print(f"lines {s['lines']}  MAE {s['mae']:.3f}s  median {s['median']:.3f}s  mean signed {s['signed']:+.3f}s")
    print(f"within 0.3s {s['w03']:.1f}%  0.5s {s['w05']:.1f}%  1.0s {s['w10']:.1f}%")
    print(f"within 0.2s of the song's median error {s['c02']:.1f}%")


if __name__ == "__main__":
    main()
