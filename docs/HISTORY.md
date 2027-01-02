# History — what was built and why

**English** · [한국어](HISTORY.ko.md)

What exists, the decisions behind it, and measurements that are easy to lose. The plan is in [PLAN.md](PLAN.md), the
next steps in [ROADMAP.md](ROADMAP.md). `docs/` is documentation only and never part of a release
(`.gitattributes` `export-ignore`; builds use `crates/` only).

## Timeline

| Date | Version | What |
|---|---|---|
| 2026-12-19 | — | Plan written and confirmed (`docs/PLAN*.md`) |
| 2026-12-19 | 0.1.0 | M0 feasibility + M1 CLI MVP: `lyricq-core`, `lyricq` CLI |
| 2026-12-19 | 0.1.0 | Vocal separation (ROADMAP R1): KUIELab MDX-Net via tract, preset `accurate`; onset snapping |
| 2026-12-19 | 0.1.0 | 8-song benchmark (`scripts/bench.py`), gap re-recognition, whisper.cpp DTW abort workaround |
| 2026-12-19 | 0.1.0 | GUI editor, first version (ROADMAP R4): align, waveform, tap-sync, drag, undo, save, export |
| 2026-12-21 | 0.1.0 | Voice start calibration (+200 ms) from the owner's *Don't Skip Me* reference |
| 2026-12-22 | 0.1.0 | First release: CLI and app for macOS, Windows and Linux, in-app CLI install and updates |
| 2027-01-01 | 0.2.0 | GUI redesign (the lyric sheet), playback on the audio clock, end nudge keys, edge snapping |
| 2027-01-01 | 0.2.0 | Line starts and ends placed on the vocal stem, in both presets |
| 2027-01-02 | 0.3.0 | Forced alignment of the lyrics on the vocal stem (CTC), in both presets |
| 2027-01-02 | 0.3.0 | Dragging in the overview; no more crash when quitting after an alignment (macOS) |

## Architecture

```
crates/lyricq-core   audio.rs     decode (symphonia) → channels / mono → resample (rubato)
                     separate.rs  vocal separation: STFT → MDX-Net ONNX (tract) → iSTFT, parallel chunks
                     lyrics.rs    .txt / .lrc / .md → Lyrics (sections, stanzas, --parts singer/backing)
                     text.rs      word/syllable split, normalization (NFKC, jamo, kana folding), language guess
                     align/       Recognizer trait, whisper.rs (whisper-rs + DTW), match_words, outlier rejection,
                                  collapsed-timestamp filter, fill_gaps, tidy, vad.rs, voice.rs (line starts/ends on the stem),
                                  ctc.rs (forced alignment: ONNX via tract + Viterbi)
                     pipeline.rs  two-pass alignment → Timeline
                     timeline.rs  canonical JSON model (schema version 1)
                     formats.rs   JSON, LRC, Enhanced LRC, SRT, VTT, CSV
                     models.rs    registry with pinned size + SHA-256, download, cache
crates/lyricq-cli    main.rs      align, batch, convert, models
crates/lyricq-gui    src/ops.rs   GUI operations without Tauri types (models + download, cached Engine, peaks,
                                  load/save JSON, export); src/lib.rs wires them as Tauri commands
                     ui/          plain HTML/JS/CSS editor (theme.js from MasterQ); player.js plays
                                  the decoded song (`pcm` command) with Web Audio
examples/m0.rs           one configuration on one song (debug env: LYRICQ_DEBUG_TOKENS, LYRICQ_DEBUG_RAW,
                         LYRICQ_WHISPER_LOG)
scripts/eval_lines.py    line-start accuracy of one timeline against a reference CSV (pairs lines by text)
scripts/bench.py         runs `lyricq align` over a manifest of reference songs and reports per song + overall
```

### Alignment pipeline (v1 `whisper` backend)

1. Decode, resample to 44.1 kHz stereo and separate the vocals (below; not with `--no-separate`). `accurate` and
   `--separate` recognize the stem, `fast` the full mix. Mix down to mono and resample to 16 kHz.
   Every recognition window starts at its first voiced frame minus 1 s (energy VAD).
2. Whisper (greedy, temperature 0) with DTW token timestamps; the opening lyrics (≤100 CJK / 350 Latin characters) are
   the initial prompt. Token onset = `t_dtw` − 400 ms (see measurements).
3. Drop runs of ≥4 tokens sharing one onset (hallucination, see pitfalls).
   Gap pass: every interior gap of ≥4 s between tokens is recognized again without a prompt and its tokens are merged
   (whisper skips repeated phrases, see pitfalls). On a vocal stem, gaps voiced <30 % (VAD) are instrumental breaks
   and skipped.
4. Normalize both texts to characters (NFKC, lowercase, no punctuation, Hangul → jamo, katakana → hiragana) and run a
   semi-global Needleman–Wunsch alignment (lyrics fully aligned, free leading/trailing gaps in the transcript).
   Match +2, mismatch −1, gap −1.
5. Per word keep the largest cluster of matched characters (onsets ≤1 s apart); drop words of ≥3 characters with <40 %
   matched; drop a line's outermost matched word when it is far from the rest of the line.
6. Second pass: for runs of lines with confidence <0.5, re-recognize only the audio between the surrounding anchors,
   first with those lines as prompt, then without a prompt if needed; keep a result when its confidence-weighted
   coverage (Σ confidence × characters) is higher. Retry and gap windows longer than 30 s are cut into equal parts;
   every window of ≤30 s is decoded as a single segment (whisper.cpp abort, see pitfalls).
7. Interpolate unmatched words between anchors by character weight inside voiced frames (energy VAD); a run in a long gap
   hugs the next line if it starts a line, else trails the previous one.
8. Make times monotonic, cut word ends at silences ≥300 ms, minimum 80 ms, close gaps ≤1 s inside a line (legato).
9. When the stem was recognized: a line's first word moves to the latest voice onset (unvoiced → voiced frame) within −1 s / +0.2 s
   of its recognized start.
10. With a stem and the `omniasr-ctc` model (`align/ctc.rs`): the whole lyrics are aligned to the stem (20 ms frames, 20 s
    windows, one Viterbi path). A line takes these times unless they are more than 1 s from the recognizer's or the
    letters of its first word lie ≥600 ms apart, and the recognizer heard the line well (confidence ≥0.5). From a word on
    that lies >3 s after the one before it and >1 s from the recognizer, the line keeps the recognizer's times.
11. With a stem (`align/voice.rs`): each line start moves to the dip in the voice level before the rise into a syllable,
    weighing dip depth against distance from the expected start, never past the neighbouring words. A line ends at the
    first pause of ≥500 ms after its last word.
12. Add 170 ms (`VOICE_START_SHIFT_MS`) plus `--offset` to every time, so lines start on the voice, not the breath.
13. A pause of ≤2 s before the next line is closed; before a longer one, without a stem, the line gets a 300 ms tail.

### Vocal separation

Reimplements the MDX part of the reference inference in `kuielab/mdx-net-submission` (`predict_blend.py`, branch
`leaderboard_B`) without Python: 44.1 kHz stereo, chunks of 261 120 samples advancing by 254 976 (3 072 trimmed per
edge), STFT with a periodic Hann window, n_fft 6 144, hop 1 024, `center=True` reflect padding, 256 frames, lowest
2 048 bins as input `[1, 4, 2048, 256]` (L re, L im, R re, R im). The output spectrogram is zero-padded to 3 073 bins
and inverted with window-square normalization. Chunks run on all cores (one tract plan shared by scoped threads):
4:19 song in ~6 s on an M5 Pro. The demucs blend of the original submission is not used.

## Decisions

- **JSON is canonical**, every other format is rendered from it; `convert` re-renders without re-aligning.
- **Enhanced LRC is written as `<stem>.enhanced.lrc`** so `-f lrc,elrc` never collides.
- **CSV** default columns `start_time,end_time,lyrics` (`HH:MM:SS.mmm`), `--frames` adds `start_frame,end_frame` as
  `MM:SS.FF` (frame inside the second = `floor(ms × fps / 1000)`, default 30 fps; owner's request, replacing plain frame
  numbers), UTF-8 with BOM for Excel, CRLF rows. Analysis values (confidence) are JSON-only.
- **Singer labels**: bracket labels are always removed from the sung text; `Name:` prefixes are only recognized with
  `--parts` (too easy to confuse with a colon in lyrics).
- **Japanese/Chinese words** are one character each (small kana stay with the previous mora) until a morphological
  analyzer is added (ROADMAP).
- **Syllables** split a word's span by character weight. Acoustic splitting is on the ROADMAP.
- **Models**: quantized whisper.cpp ggml files from `ggerganov/whisper.cpp` (MIT), pinned size + SHA-256, stored in the
  OS data directory. `fast` = `small` (q5_1, 190 MB), `accurate` = `large-v3-turbo` (q5_0, 574 MB).
- **TLS for downloads uses rustls + ring**, not aws-lc: keeps the default build free of a second C/CMake dependency.
  `ring::default_provider` is deprecated in rustls 0.23.48 only for lacking post-quantum key exchange, which model
  downloads do not need.
- **CPU by default, GPU opt-in** (owner's decision, 2026-12-19): `--gpu` uses Metal only in builds with
  `--features metal`; without GPU support it warns and stays on the CPU. CPU is fast enough for the performance target
  (11 s for a 4:19 song) and behaves the same on every machine.
- **Vocal separation model: KUIELab MDX-Net vocals** (`kuielab/mdx-net-submission`, MIT; the weights live in that
  repository). The UVR community models are stronger, but `TRvlvr/model_repo` has no license and UVR states that every
  model keeps its own license, so none of them can be a default (MODELS.md).
- **tract instead of onnxruntime (`ort`)**: pure Rust, no native library to ship or link per platform, CPU only.
  Speed is acceptable once chunks run in parallel. Revisit if a heavier model needs a GPU.
- **Both presets separate the vocals** (2027-01-01): `fast` still recognizes the full mix, and uses the stem only to place
  lines ("Line timing on the vocal stem"). It costs 6-15 s per song. Without the model the CLI says so and goes on.
- **What is recognized follows the preset** (owner's decision, 2026-12-19, replacing the plan's "on by default"): `accurate`
  recognizes the separated vocals, `fast` does not; `--separate` / `--no-separate` override. With `small` on CPU separation did not help on the
  reference song (one line worse at ±0.5 s and ±1 s) and costs ~6 s per 4-minute song; with `large-v3-turbo` it was
  both the most accurate result and the fix for the CPU repetition loop (table below).
- **Onset snapping only on the vocal stem** (`AlignOptions::vocals_only`): on a full mix, instrument onsets would be
  mistaken for the voice.
- **Lines start on the voice** (owner's reference, 2026-12-21): +200 ms on every time, see "Voice start calibration"
  (170 ms since 2027-01-01).
  This replaces the next decision, which was measured against references that start lines before the voice.
- **No line-start offset** (superseded). Over 8 songs an extra shift of line starts makes ≤0.3 s worse (0 ms 83.7 %, −50 ms 83.4 %,
  −100 ms 78.3 %, `fast`); per-song median errors range from −0.12 s to +0.12 s, so there is no common bias left to
  remove. On the first song alone −100 ms looked like +11 points: one song is not enough to tune anything.
- **Gap pass without prompt and without extra context**: both variants measured worse (table below).
- **`no_context` is on** for Whisper windows (no measurable change on the test song; reduces carry-over of
  hallucinated text in principle).

- **Performance notes in parentheses are skipped by vocabulary** (2026-12-21): the owner's lyrics mix notes (`(Duet)`,
  `(soft piano)`) with sung parentheses (`(oh shine on, my boy)`), so dropping them all is wrong. Only lines that open
  with a section/singer label or contain a production term go; ambiguous words (`beat`, `voice`) keep the line, because
  losing a sung line is worse than keeping a note, and skipped lines are shown. `[Header] (…)` is always a header.
  Over 9 songs accuracy is unchanged (≤0.3 s: `fast` 70.4 → 69.9 %, `accurate` 73.9 → 73.6 %); *Works On My Machine*
  lost 3-4 lines, its recognizer prompt having changed, and *맨발* gained. The point is clean output, not accuracy.

### GUI design (2027-01-01)

- **Deliberately unlike MasterQ** (owner's request). MasterQ is an instrument panel: navy and mint, three panes of meters
  and settings. LyricQ is a lyric sheet being proofread: large words on plain paper, and one blue dock (the logo's color, in
  both themes) for everything about time.
- **Yellow means "check this" in the editor**, in the sheet, the overview and the waveform; it goes away once the line is
  edited. Do not use it for other states there. The start view also uses it, for progress.
- **The sheet is the karaoke view, the line table and the word list in one.** Line spans are built once per render and only
  a CSS variable changes during playback, so words stay clickable while the song runs.
- **Two views** (start, sheet) instead of one long page, so the dock never scrolls away; rare settings are in panels.
- Figtree (OFL, Latin only, 19 KB) is bundled; Korean and Japanese use the system font to keep the app small.

### GUI editor decisions

- **Playback uses Web Audio, not `<audio>`** (2027-01-01). Measured in macOS WebKit: after `play()` the element's
  `currentTime` ran ahead to 353 ms, stalled for about 230 ms until the sound caught up, and went on; a tap in that time was
  up to 0.35 s off. The position now comes from the audio clock minus the output latency: no stall, first movement after
  30 ms (90 ms when the device was closed). Do not go back to the element's clock.
  - Rust decodes the song (`pcm`), so playback, waveform and aligner share one decoder and one time axis. It costs about
    12 MB of memory per minute of 16-bit stereo while loading and twice that as float afterwards.
  - Web Audio has no pitch-preserving speed, so 0.5× and 0.75× use a small WSOLA stretcher; clicks in a test signal landed
    within 20 ms of their place, without drift.
  - Binary IPC needs `connect-src ipc:` in the CSP. The asset protocol, which could read any file, is no longer enabled.
- **Logic in `ops.rs`, Tauri only in `lib.rs`**, as in MasterQ, so the operations are unit-tested without a window.
- **Models stay loaded** in an `Engine` between runs (recognizer reloaded only when model or GPU changes); a missing
  model is downloaded with progress instead of failing, since a GUI user cannot pass `--download`.
- **Edits keep the aligner's confidence.** A line edited by hand is marked (✓) and leaves the review list for the
  session, but the saved `confidence` stays what the aligner measured. An earlier draft set it to 1.0, which made the
  aligner's own 1.0 lines look hand-checked.
- **Words and syllables are remapped linearly** into the new line span when a line moves, so word-level exports stay
  consistent without re-aligning.
- **Word mode reuses the line keys** (2026-12-21) instead of adding a second set: one toggle decides whether they act on
  the line or the selected word. A word in the way is pushed, a previous word that touched the moved start keeps
  touching it, and the line's span follows its first and last word (its tail is kept). Dragging never pushes. Checked
  with 4,000 random edits on a real syllable timeline: order, containment and line spans always held.
- **Tapping a line cuts only the tail of the previous one** when its last word already ended; it used to re-scale all of
  that line's words, which would undo word edits. Undo also restores the ✓ marks.
- **Lines stay in order.** A line moved past a neighbour pushes the neighbours (keeping their length, without marking
  them as edited); a start typed past the end moves the whole line.
- **CLI install from the app** (2026-12-21, the design of MasterQ R13): the app carries the CLI (Tauri `externalBin`), so
  it works offline and versions cannot drift. It is copied, not linked, since an AppImage's mount path changes. A
  receipt with the copy's SHA-256 tells the app's own file from anyone else's; others are never removed. `PATH` is only
  read (from the login shell, because an app started from the Dock does not inherit it) and never edited.
  - `externalBin` is in `tauri.bundle.conf.json`: in the main config, a missing binary breaks every `cargo build`.
  - Tested with a quarantined copy of the real `.app`: running the bundled CLI is blocked there, so the app uses its own
    version number instead of asking the file, and copies bytes only (`fs::copy` can carry the quarantine mark along).
- **In-app updates** (2026-12-21, `tauri-plugin-updater`): `latest.json` on the GitHub release, checked at start,
  installed only on request, since a restart would lose unsaved edits (asked again after the download).
  - `requireSignedVersion` is on: `latest.json` itself is not signed, so without it an old, validly signed package could be
    offered as a new version.
  - Off outside an installed app (and without a public key): under `cargo run` the updater would replace `target/release`.
  - `tauri build` reads `TAURI_SIGNING_PRIVATE_KEY` (key or file path), not the `_PATH` variable that `signer sign` takes.
  - Run on macOS with two real builds and a local server: 0.1.0 became 0.1.1 and restarted; an altered package and an
    old one announced as new were refused and left the app intact.
  - **Losing the private key ends updates** for every installed copy: they accept only that key.
- **Release workflow** (2026-12-22, `release.yml`, based on MasterQ's): one job per OS builds the CLI archives and, with
  `scripts/bundle_gui.py`, the installers. Unlike MasterQ's, a failed installer stops the release.
  - whisper.cpp tunes itself for the build machine's CPU by default, so a release could crash elsewhere; cross-compiled for
    Intel Macs it drops all vector code instead. The workflow fixes the baseline through `GGML_*` variables: AVX2, Apple M1.
  - Windows links the C/C++ runtimes statically: whisper.cpp would need the Visual C++ redistributable. `package.sh` checks.
  - A universal app needs a universal CLI inside (`lipo`), named after all three targets for Tauri.
  - The signing key is the owner's `~/.tauri/lyricq.key`, its password is in the macOS Keychain (`lyricq-updater-key`).
- **Repository and branch rules** (2026-12-22): public at `emotionq-labs/lyricq`, with MasterQ's settings copied through the
  GitHub API: default branch `develop`, merge commits only, `main` and `develop` need a PR with the three CI checks and
  `branch-policy`, administrators included. `main` starts at the first commit, like MasterQ's. The organization is on
  the free plan, where only public repositories can have branch protection.
- **Export never overwrites by default** and checks every target before writing any.
- Tested with a mocked `window.__TAURI__` in Chromium (Playwright): tap, nudge, undo/redo, edge drag (100 px →
  expected ms exactly), table edits, export arguments, save, light/dark screenshots. The real window has only been
  launched, not driven: WKWebView cannot be automated here.

## M0 measurements (2026-12-19)

Test song: *당신이라는 기적 (You Are Our Miracle)* (EmotionQ, owner's own production), 4:19, Korean + English, full mix
(no vocal separation). Reference: the owner's hand-made line timeline (52 lines). Metric: line start error.
Apple M5 Pro.

| Configuration | MAE | Median | ≤0.3 s | ≤0.5 s | ≤1 s | Time |
|---|---|---|---|---|---|---|
| `small`, DTW onsets, first version | 0.98 s | 0.48 s | 17.3 % | 51.9 % | 86.5 % | 3.2 s |
| `small`, whisper `t0` onsets | 1.36 s | 0.48 s | 38.5 % | 50.0 % | 67.3 % | 3.1 s |
| `small` + DTW −400 ms, outlier rejection, second pass | 0.27 s | 0.15 s | 71.2 % | 92.3 % | 96.2 % | 3.5 s |
| **`small`, final (confidence-based retry)** | **0.19 s** | **0.15 s** | **75.0 %** | **96.2 %** | **100 %** | **3.6 s (Metal) / 11 s (CPU)** |
| `large-v3-turbo`, before collapse filter | 21.8 s | 3.37 s | 34.6 % | 40.4 % | 44.2 % | 18 s |
| `large-v3-turbo`, final | 0.32 s | 0.16 s | 78.8 % | 88.5 % | 94.2 % | 16 s |

Conclusions:
- Line-level target (≥95 % within 0.3 s) is not met yet without vocal separation (75 %); ±0.5 s is 96 %. Most remaining
  errors are a small positive lag (+0.3–0.6 s); vocal separation and more songs are the next steps (ROADMAP R1, R3).
- `small` stays the default: on this song it was more accurate than `large-v3-turbo` and 4.5× faster.
- Performance target met: 4:19 song in 3.6 s with Metal, 11 s on CPU (target: 3 min song < 60 s on CPU).
- DTW onsets lag sung onsets consistently (~+0.45 s); t0 onsets are unbiased but noisy. The −400 ms correction is
  deliberately conservative and is based on one song — re-check it when more reference songs exist.

## Vocal separation measurements (2026-12-19)

Same song and reference. Line start ≤0.3 s / ≤0.5 s / ≤1 s; time for the whole run.

| Model | Device | Full mix | Separated + onset snapping |
|---|---|---|---|
| `small` | CPU | 75.0 / 94.2 / 100 %, MAE 0.19 s, 11 s | 75.0 / 92.3 / 98.1 %, MAE 0.23 s, 16 s |
| `small` | GPU (Metal) | 75.0 / 96.2 / 100 %, 3.7 s | 82.7 / 94.2 / 98.1 %, MAE 0.21 s, 9.6 s |
| `large-v3-turbo` | CPU | 50.0 / 55.8 / 63.5 % (repetition loop), 58 s | **88.5 / 98.1 / 98.1 %, MAE 0.19 s**, 46 s |
| `large-v3-turbo` | GPU (Metal) | 78.8 / 88.5 / 94.2 %, 17 s | 82.7 / 96.2 / 98.1 %, MAE 0.17 s, 20 s |

Steps on the way (`small`, CPU, separated): no fixes 75.0 / 90.4 / 96.2 % (two lines 3–6 s off) → leading-silence
skip + score-based retry 65.4 / 90.4 / 98.1 % → + onset snapping 75.0 / 92.3 / 98.1 %.

Conclusions:
- Separation helps most where the mix confuses the recognizer; with `small` on this song it is neutral overall.
- The remaining ±1 s miss with `small` is a DTW failure: after the long held "이야" at 190 s, the token " You" gets an
  onset 3 s early, inside the reverb tail, so the VAD cannot catch it.
- Onset snapping fixed 10 lines that follow a pause (errors +0.3–0.6 s → ≤0.14 s). Lines inside continuous singing
  keep the systematic +0.3–0.4 s lag.
- Line-level target (≥95 % within 0.3 s) is still not met; best is 88.5 %.

## Benchmark (2026-12-19)

Eight songs by the owner with hand-made line timelines (488 lines; Korean, English and mixed; ballad, trot, pop, a
repetitive novelty song): *당신이라는 기적*, *너를 좋아하던 나에게*, *마지막 사진*, *그날의 신호 (트로트 버전)*,
*The Last Song Tonight*, *맨발*, *행성의 자격*, *Works On My Machine*. The manifest and the songs stay outside the
repository. `fast` on CPU, `accurate` on Metal. Line start ≤0.3 s / ≤0.5 s / ≤1 s over all lines.

| Build | `fast` | `accurate` | *Works On My Machine*, `fast` |
|---|---|---|---|
| before (vocal separation commit) | 78.3 / 87.7 / 92.0 % | 83.6 / 91.6 / 94.9 % | 50.0 / 53.8 / 57.7 % |
| + gap pass | 81.1 / 90.6 / 95.5 % | 84.0 / 92.2 / 95.9 % | 66.7 / 70.5 / 79.5 % |
| gap pass, only where lyrics seem missing | 79.7 / 89.1 / 93.9 % | — | 59.0 / 62.8 / 69.2 % |
| gap pass with a lyrics prompt | 79.9 / 89.1 / 94.3 % | 83.0 / 91.0 / 95.5 % | 61.5 / 65.4 / 73.1 % |
| gap pass with 1.5 s context | 79.9 / 89.8 / 94.3 % | — | 60.3 / 65.4 / 71.8 % |
| **final: gap pass + single-segment windows** | **80.9 / 90.4 / 94.9 %** | **83.0 / 91.4 / 95.5 %** | 65.4 / 69.2 / 75.6 % |

Later experiments on the same benchmark, both dropped:

| Experiment | `fast` | `accurate` | Time (`fast`) |
|---|---|---|---|
| per-line local re-alignment: 4 s window around each line start, line as prompt, onset taken from it | 78.9 / 89.8 / 95.1 % | — | 439 s |
| same, average of both onsets | 80.1 / 90.8 / 95.1 % | — | 431 s |
| gap pass packed into ≤30 s buffers joined by 1 s silence | 78.3 / 87.9 / 92.0 % | 82.4 / 91.0 / 94.1 % | 152 s |

A short window does not make whisper's DTW onset sharper; it only costs 2.6× time. Packed gaps lose the context
whisper needs: *Works On My Machine* fell back to the pre-gap-pass level (±1 s 57.7 %) and *마지막 사진* `accurate`
dropped from 96.4 % to 85.7 % within 1 s, for a 10 % time saving.

**Skipping unvoiced gaps (kept).** On the full mix every gap measures ~100 % voiced (the energy VAD hears the band),
so nothing can be skipped with `fast`. On the vocal stem, the 6 of 33 gaps voiced <30 % all returned only
hallucinations ("Thank you.", "You're welcome.", "아"). Skipping them with `accurate`: same accuracy (83.0 / 91.4 /
95.5 %), 197.5 → 190–195 s; that is within run-to-run noise (unchanged `fast` runs vary 157–167 s), so the gain is
fewer hallucinated tokens, not speed. A 50 % threshold drops a sung gap in *Works On My Machine* (95.1 % within 1 s), hence 30 %.

**Where the remaining misses are** (`accurate`, 83 of 488 lines beyond 0.3 s): 48 late, 35 early, mostly 0.3–0.5 s,
i.e. just outside the threshold on both sides. ~70 % of them have confidence ≥0.85, so gating a correction on low
confidence can win ~3 points at most (lines <0.7: 45 lines, ~14 misses). The gap before a line barely matters
(16 % misses after <100 ms, 19–23 % after longer pauses). With `fast`, 74 % of lines with confidence <0.5 miss, but the
full mix gives no usable voice onset. R1 is at a plateau with the whisper backend; the CTC backend (frame-level
emissions) is the next real lever.

Per song (final, `fast`, ≤0.3 s): 75.0, 75.0, 78.6, 89.5, 90.5, 86.0, 91.8, 65.4 %. Total time for the 8 songs: 167 s
`fast` (was 118 s: the gap pass re-recognizes instrumental breaks too), 198 s `accurate`.

Conclusions:
- The ≥95 % within 0.3 s target is far away (81–83 %); ±1 s is ~95 %. Most remaining misses are +0.3–0.8 s late line
  starts and a few lines several seconds off in repetitive sections.
- Single-segment decoding costs a little accuracy against the plain gap pass (`accurate` 95.9 → 95.5 % within 1 s) but
  prevents a crash; correctness first.
- *Don't Skip Me* (English, no reference): `fast` and `accurate` agree within 0.3 s on 48 of 53 lines; it crashed
  `accurate` before the whisper.cpp workaround.

### Voice start calibration (2026-12-21)

The owner re-timed *Don't Skip Me* by ear (CapCut, 30 fps, 53 lines). Against it lyricq was early on every line but
one (0 ms), median 0.21-0.23 s. The audio files have no offset between them. On the vocal stem the extra time is the
singer's breath: the energy onset and the corrected DTW onset both sit on the inhale, and the reference sits on the
first voiced sound after it.

First voiced (periodic, ≥60 ms) sound near each line start, medians over the lines that have one:

| | *Don't Skip Me* | 8 older references |
|---|---|---|
| voiced sound − lyricq start | +0.29 s | +0.19 to +0.27 s |
| reference − voiced sound | −0.06 s | −0.11 to −0.42 s |

So lyricq started before the voice in **all 9 songs**; the older references simply place lines earlier too, each by a
different amount, and the −400 ms DTW correction had been fitted to one of them. The fix is one constant,
`VOICE_START_SHIFT_MS = 200`, added to every time after snapping. `--offset -200` gives the old lead-in back.

Within 0.1 / 0.3 / 0.5 / 1 s on *Don't Skip Me*, and within 0.3 / 0.5 / 1 s against the 8 older references:

| Build | *Don't Skip Me* `accurate` | 8 songs `fast` | 8 songs `accurate` |
|---|---|---|---|
| before | 7.5 / 84.9 / 90.6 / 96.2 % | 83.8 / 92.4 / 96.5 % | 83.0 / 91.4 / 95.5 % |
| +200 ms | 75.5 / 88.7 / 94.3 / 96.2 % | 68.4 / 85.5 / 96.3 % | 72.3 / 86.5 / 95.3 % |

The drop on the older references is the change of convention, not worse alignment: a constant shift leaves the spread
of errors within a song unchanged. `bench.py` now also prints `c≤0.2` (within 0.2 s after removing the song's median
error) to compare builds across references with different habits.

Tried and dropped: snapping to energy rises after the start (leave-one-song-out 59.5 / 81.0 % within 0.2 / 0.3 s against
64.5 / 83.2 % unchanged); snapping to the voiced onset (8 songs centred, ≤0.2 s: 70 → 75 % at best, but no better than
the constant on *Don't Skip Me*), worth another look together with a CTC backend.

Reference rows 12 (start after its end) and 31 (`01:53.23`, voice at 1:52.7) look like typos; they stay in the numbers.

### Line timing on the vocal stem (2027-01-01)

The owner corrected the `fast` result of *기억을 세탁하는 밤* (51 lines) in the GUI: 38 starts moved, nearly all earlier, by
up to 0.5 s, and most line ends moved to the next line's start. On the vocal stem the corrected starts sit in the short
dip of the voice level just before a syllable, also inside continuous singing, where there is no silence for the VAD.

Ten songs (575 lines): this one, *Don't Skip Me* (the CapCut SRT) and the 8 older references. Line starts, before → after:

| | `fast` GPU | `fast` CPU | `accurate` GPU |
|---|---|---|---|
| all songs, median error | 168 → 124 ms | 177 → 136 ms | 164 → 123 ms |
| all songs, ≤0.1 s | 33 → 45 % | 31 → 44 % | 35 → 46 % |
| all songs, ≤0.3 s | 72 → 77 % | 69 → 75 % | 75 → 78 % |
| all songs, ≤1 s | 97 → 97 % | 95 → 96 % | 96 → 97 % |
| 8 older, centred per song, ≤0.1 s | 45 → 50 % | 44 → 50 % | 47 → 49 % |
| 8 older, centred per song, ≤0.2 s | 73 → 72 % | 72 → 70 % | 70 → 73 % |
| *기억을 세탁하는 밤*, median error | 110 → 40 ms | 156 → 59 ms | 121 → 50 ms |
| *Don't Skip Me*, median error | 47 → 27 ms | 60 → 24 ms | 54 → 30 ms |
| line ends, all songs, ≤0.3 s | 63 → 70 % | 60 → 68 % | 61 → 70 % |

- The constants were chosen on these same ten songs, so new songs may do slightly worse. Lines the owner left untouched
  in the first song count as exact although some may just not have been checked; that favours the old numbers.
- Closing pauses: 0 / 0.5 / 1 / 2 / 3 s gave 67 / 66 / 67 / 70 / 73 % of ends within 0.3 s (`fast`). 2 s was kept: the
  owner leaves longer pauses empty. *Don't Skip Me* loses (its reference ends lines with the voice): `accurate` 79 → 62 %.
- `--no-separate` (no stem) only gets the new constant and the pause rule: median error 168 → 144 ms.
- **Not fixed:** lines that the recognizer puts seconds away. In *기억을 세탁하는 밤* that is four lines around 2:00 with
  `accurate` (up to 2.1 s) and the first lines with `fast` on the CPU (up to 7.8 s). The stem only refines a start that
  is already within about 0.35 s.

### Forced alignment (2027-01-02)

The owner corrected the `fast` result of *중력은 잠시 꺼둘게* (68 lines) in the GUI: 17 starts moved, 16 of them earlier, by up to
1.05 s. The recognizer had been 0.2-1 s late there, so the search on the stem found the dip between two syllables of the
first word instead of the one before it. The same late tail is in most benchmark songs (18-34 % of lines >150 ms late in 10 of 11).

What did not help, leave-one-song-out on 11 songs (643 lines): an asymmetric search range (small, uneven gain), a model on
spectral change around the start (worse). The sound around a wrong guess does not tell which syllable it is.

Aligning the known text does. Model: Meta Omnilingual ASR CTC 300M v2, int8 (Apache-2.0, 367 MB, MODELS.md), run by tract.
Final build on GPU, before → after; the 8 older references centred per song, the three timed by ear as they are:

| Line starts | `fast` | `accurate` |
|---|---|---|
| all songs, median error | 69 → 50 ms | 86 → 50 ms |
| all songs, ≤0.1 s | 57 → 65 % | 54 → 64 % |
| all songs, ≤0.2 s | 76 → 84 % | 74 → 84 % |
| all songs, ≤0.3 s | 86 → 93 % | 85 → 92 % |
| all songs, not centred, ≤0.3 s | 78 → 85 % | 78 → 85 % |
| *중력은 잠시 꺼둘게*, the 17 corrected lines, median error | 326 → 18 ms | 326 → 18 ms |
| *기억을 세탁하는 밤*, median error | 40 → 21 ms | 50 → 21 ms |
| *Don't Skip Me*, median error | 27 → 17 ms | 30 → 17 ms |

- The rule constants were chosen on these same songs. Alignment and search were also checked leaving one song out (≤0.2 s
  76 → 84 %); the 600 ms and confidence rules were not.
- Lines the owner left untouched count as exact, which favours the old build: 10 % of those 51 lines are now >0.2 s off.
- **Not fixed** in that song: *Look at me, I'm flying!* twice (+0.84, +0.48 s; no dip and no clear consonant) and, new,
  *Up, up, a little higher!* (−1.04 s). Trusting the aligner only up to 0.4-0.9 s would fix the latter but loses elsewhere.
- It also corrects lines the recognizer put seconds away, e.g. *기억을 세탁하는 밤* around 2:00 with `accurate`.
- Time for that song: 16 → 26 s (`fast`, GPU, M5 Pro); peak memory 5.3 → 6.0 GB.
- Measured on the GPU and on Korean and English songs. On the CPU only that song was run (`fast`): the same times, 33 s. Word times come from the aligner too but have no reference yet.
- The last word of a line can land behind an instrumental break, on the start of the next phrase (3 of 643 lines; *벌써
  웃음이 나* lasted 23 s too long). Hence the 3 s rule in step 10. Scores of line starts do not show this: compare ends too.
- The model's file declares shapes that contradict a fixed window; tract needs `with_ignore_value_info(true)`.

## Pitfalls

- **A loaded model at exit aborts the app (macOS, Metal).** whisper.cpp's Metal cleanup runs at exit and asserts that
  every model has been freed (`GGML_ASSERT([rsets->data count] == 0)`); the GUI keeps its models in managed state, which
  Tauri never drops. They are freed on `RunEvent::Exit`, and before an update restarts the app. During an alignment they
  cannot be freed, so the process ends with `_exit`.
- **Whisper repetition loops.** With the lyrics prompt, `large-v3-turbo` replayed "You're my hero, my only one who's in
  love" from ~96 s to the end of the song. Symptom: dozens of tokens with the *same* DTW onset (healthy output has ≤2).
  The collapsed-timestamp filter plus the prompt-less retry fixed it. Without the prompt there was no loop but lower
  accuracy for both models.
- **Characters of one word matched far apart.** The alignment can match one jamo in the intro and the rest of the word
  12 s later; the word then starts in the intro. Fixed by keeping the largest character cluster per word.
- **Word ends are less reliable than starts.** DTW gives onsets; ends come from the next onset or whisper `t1`.
  Legato gap closing helps inside a line; the last word of a line can be too short.
- **Whisper gives up on windows that open with long silence.** Separated vocals are silent for the first 15 s of the
  test song; whisper returned one token for the whole first 30 s window and nothing on retries. Recognition windows now
  start 1 s before the first voiced frame.
- **More matches is not better.** The prompt-less retry transcribed "Hero, hero" as "히로 히로" and matched more words
  elsewhere, replacing the correct prompt-based matches. The retry is now chosen by confidence-weighted coverage.
- **Local energy rises are not voice onsets.** Snapping line starts to the biggest energy rise within 0.6–1 s
  made every configuration worse (±0.3 s 65 % → 40–50 %): syllables of the previous words rise too. Only onsets after
  real silence (VAD) are used.
- **CPU and GPU runs differ.** Whisper results are deterministic per device but not across devices; `large-v3-turbo`
  on the full mix looped on CPU and not on Metal. Compare configurations on the same device.
- **whisper.cpp aborts on very short segments with DTW.** When a decode pass advances less than ~0.14 s, the DTW
  median filter (width 7) has fewer frames than its width and `WHISPER_ASSERT(filter_width < a->ne[2])` aborts the
  process (exit 134, no message: whisper logs go to the `log` crate). Seen on a prompted 30.08 s retry window of
  *Don't Skip Me* with `large-v3-turbo`. Windows of ≤30 s are now decoded as one segment and longer retry windows split.
  Find such crashes with `lldb --batch -o run -k "bt 30" -k quit -- target/release/examples/m0 ...`.
- **Whisper skips repeated phrases.** In a chorus that repeats one line four times, whisper wrote it once and moved on,
  leaving 4–8 s gaps without tokens; the few stray tokens then anchored the wrong repeats and the lines between collapsed
  onto one time. The gap pass fixes part of it (*Works On My Machine* ±1 s 58 → 76 %).
- **Reference CSVs are not always clean.** One had a time typed as `02:03:467`; references can split lines differently
  from the lyrics file. `eval_lines.py` pairs lines by text; fix typos in a scratch copy, never in the owner's files.
- **Local release builds** may print `stripping debug info with rust-objcopy failed` when the rustup toolchain is
  incomplete; harmless for the binary.
- **Never write into the user's music folders while testing**: point `-o` at a scratch directory (the default output
  is `lyrics/` next to the audio).
