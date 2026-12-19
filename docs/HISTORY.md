# History — what was built and why

**English** · [한국어](HISTORY.ko.md)

What exists, the decisions behind it, and measurements that are easy to lose. The plan is in [PLAN.md](PLAN.md), the
next steps in [ROADMAP.md](ROADMAP.md). `docs/` is documentation only and never part of a release
(`.gitattributes` `export-ignore`; builds use `crates/` only).

## Timeline

| Date | Version | What |
|---|---|---|
| 2026-12-19 | — | Plan written and confirmed (`docs/PLAN*.md`) |
| 2026-12-19 | 0.1.0 (unreleased) | M0 feasibility + M1 CLI MVP: `lyricq-core`, `lyricq` CLI |
| 2026-12-19 | 0.1.0 (unreleased) | Vocal separation (ROADMAP R1): KUIELab MDX-Net via tract, preset `accurate`; onset snapping |

## Architecture

```
crates/lyricq-core   audio.rs     decode (symphonia) → channels / mono → resample (rubato)
                     separate.rs  vocal separation: STFT → MDX-Net ONNX (tract) → iSTFT, parallel chunks
                     lyrics.rs    .txt / .lrc / .md → Lyrics (sections, stanzas, --parts singer/backing)
                     text.rs      word/syllable split, normalization (NFKC, jamo, kana folding), language guess
                     align/       Recognizer trait, whisper.rs (whisper-rs + DTW), match_words, outlier rejection,
                                  collapsed-timestamp filter, fill_gaps, tidy, vad.rs
                     pipeline.rs  two-pass alignment → Timeline
                     timeline.rs  canonical JSON model (schema version 1)
                     formats.rs   JSON, LRC, Enhanced LRC, SRT, VTT, CSV
                     models.rs    registry with pinned size + SHA-256, download, cache
crates/lyricq-cli    main.rs      align, batch, convert, models
examples/m0.rs, scripts/eval_lines.py   measurement tools
```

### Alignment pipeline (v1 `whisper` backend)

1. Decode. With preset `accurate` or `--separate`: resample to 44.1 kHz stereo and separate the vocals (below). Mix down to mono and
   resample to 16 kHz.
   Every recognition window starts at its first voiced frame minus 1 s (energy VAD).
2. Whisper (greedy, temperature 0) with DTW token timestamps; the opening lyrics (≤100 CJK / 350 Latin characters) are
   the initial prompt. Token onset = `t_dtw` − 400 ms (see measurements).
3. Drop runs of ≥4 tokens sharing one onset (hallucination, see pitfalls).
4. Normalize both texts to characters (NFKC, lowercase, no punctuation, Hangul → jamo, katakana → hiragana) and run a
   semi-global Needleman–Wunsch alignment (lyrics fully aligned, free leading/trailing gaps in the transcript).
   Match +2, mismatch −1, gap −1.
5. Per word keep the largest cluster of matched characters (onsets ≤1 s apart); drop words of ≥3 characters with <40 %
   matched; drop a line's outermost matched word when it is far from the rest of the line.
6. Second pass: for runs of lines with confidence <0.5, re-recognize only the audio between the surrounding anchors,
   first with those lines as prompt, then without a prompt if needed; keep a result when its confidence-weighted
   coverage (Σ confidence × characters) is higher.
7. Interpolate unmatched words between anchors by character weight inside voiced frames (energy VAD); a run in a long gap
   hugs the next line if it starts a line, else trails the previous one.
8. Make times monotonic, cut word ends at silences ≥300 ms, minimum 80 ms, close gaps ≤1 s inside a line (legato), add
   a 300 ms tail to line ends.
9. Vocal stem only: a line's first word moves to the latest voice onset (unvoiced → voiced frame) within −1 s / +0.2 s
   of its recognized start.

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
- **CSV** default columns `start_time,end_time,lyrics` (`HH:MM:SS.mmm`), `--frames` adds `start_frame,end_frame` with
  `floor(seconds × fps)` (default 30 fps), UTF-8 with BOM for Excel, CRLF rows. Analysis values (confidence) are JSON-only.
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
- **Separation follows the preset** (owner's decision, 2026-12-19, replacing the plan's "on by default"): `accurate`
  separates, `fast` does not; `--separate` / `--no-separate` override. With `small` on CPU separation did not help on the
  reference song (one line worse at ±0.5 s and ±1 s) and costs ~6 s per 4-minute song; with `large-v3-turbo` it was
  both the most accurate result and the fix for the CPU repetition loop (table below).
- **Onset snapping only on the vocal stem** (`AlignOptions::vocals_only`): on a full mix, instrument onsets would be
  mistaken for the voice.
- **`no_context` is on** for Whisper windows (no measurable change on the test song; reduces carry-over of
  hallucinated text in principle).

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

## Pitfalls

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
- **Local release builds** may print `stripping debug info with rust-objcopy failed` when the rustup toolchain is
  incomplete; harmless for the binary.
- **Never write into the user's music folders while testing**: point `-o` at a scratch directory (the default output
  is `lyrics/` next to the audio).
