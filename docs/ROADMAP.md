# Roadmap — what to do next

**English** · [한국어](ROADMAP.ko.md)

State as of **2026-12-19** (unreleased `0.1.0`: M0 + M1 CLI MVP). Read [HISTORY.md](HISTORY.md) first for what exists
and why. Within each group, higher items come first; no item promises a version. Finishing an item means moving it
into `HISTORY.md` and deleting it here, in the same pull request.

## 1. Accuracy (M2)

### R1. Vocal separation
- **Why:** the accompaniment is the main remaining error source; M0 line accuracy without it is 75 % within 0.3 s
  (target ≥95 %). VAD-based interpolation and word-end trimming also only work on vocals.
- **How:** UVR MDX-Net vocal model (ONNX) through `ort`, on by default, `--no-separate` to disable. Confirm the license in
  `TRvlvr/model_repo` before adding it to `models.rs` and `MODELS.md`; compare 2–3 MDX vocal models; verify `ort`
  linking on macOS, Windows and Linux. Run the recognizer and the VAD on the vocal stem.
- **Done when:** the M0 song improves at ≤0.3 s, total time stays under the performance target, numbers in `HISTORY.md`.

### R2. Word and syllable precision
- Acoustic syllable split (energy/pitch change points) instead of character-weight split; better last-word-of-line ends.
- Japanese morphological analysis (`lindera`, MIT) for word level; pinyin normalization for Chinese.
- **Done when:** a word-level reference exists for at least one song and word MAE is reported.

### R3. Benchmark set and harness
- More reference songs (Korean, Japanese, English; rights confirmed), a `lyricq-bench` harness replacing
  `examples/m0.rs` + `scripts/eval_lines.py`, JamendoLyrics MultiLang once its license is confirmed, results in
  `docs/BENCHMARK.md` (+ `.ko.md`). Re-check the −400 ms DTW correction on the larger set.
- Short CC-licensed regression clips in CI (needs a tiny model download in CI or a cached model).

## 2. GUI (M3)

### R4. Tauri editor
- `crates/lyricq-gui` (Tauri 2, plain HTML/JS/CSS like MasterQ, reuse its `theme.js`): load → align with progress →
  editor (waveform, karaoke highlight, drag boundaries, tap-sync, low-confidence highlight, undo, save JSON) → export
  (CSV *Add frame columns* + fps). *Fast*/*Accurate* buttons; install the CLI from the GUI.
- **Done when:** one song is finished in under 5 minutes with auto-align + correction.

## 3. Release and distribution (M4)

### R5. Repository and release
- Create `emotionq-labs/lyricq` (owner's decision), protect `main`/`develop`, enable the three CI checks and
  `branch-policy`.
- Release workflow based on MasterQ's: CLI binaries (macOS arm64/x64 with Metal, Windows, Linux) and Tauri installers,
  release notes from both changelogs. Local (ad-hoc) signing first.
- Homebrew tap (formula + cask), crates.io (`lyricq-core`, `lyricq-cli`), later winget/Scoop.

### R6. Developer ID signing and notarization, Windows code signing
- Deferred by decision; needs the owner's Apple Developer / signing certificates.

## 4. Later
- `ctc` backend (wav2vec2-family CTC + Viterbi forced alignment, permissive models only).
- GPU builds for Windows/Linux (CUDA/Vulkan features).
- Overlapping duet parts (per-singer separation and alignment).
- More formats (TTML).
