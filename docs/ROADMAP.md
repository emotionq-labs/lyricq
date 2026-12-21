# Roadmap — what to do next

**English** · [한국어](ROADMAP.ko.md)

State as of **2026-12-19** (unreleased `0.1.0`: M0 + M1 CLI MVP + vocal separation). Read [HISTORY.md](HISTORY.md) first for what exists
and why. Within each group, higher items come first; no item promises a version. Finishing an item means moving it
into `HISTORY.md` and deleting it here, in the same pull request.

## 1. Accuracy (M2)

### R1. Line starts inside continuous singing
- **Why:** on the 8-song benchmark line starts are within 0.3 s for 81 % (`fast`) / 83 % (`accurate`) of lines,
  within 1 s for ~95 % (target ≥95 % within 0.3 s). What is left: line starts 0.3–0.8 s late, and a few lines seconds
  off in highly repetitive sections.
- **2026-12-21:** every time moved +200 ms so lines start on the voice (*Don't Skip Me*: median error 0.21 → 0.06 s). The
  figures above predate it; the older references start lines before the voice and need re-timing to the same rule.
- **Tried and dropped** (numbers in `HISTORY.md`): energy-rise snapping, spectral-flux snapping,
  whisper segment / `t0` timestamps for line starts, gap re-recognition with a prompt or extra context, per-line local
  re-alignment in a short window.
- **Status:** plateau with the whisper backend (analysis in `HISTORY.md`: misses are spread just outside ±0.3 s and
  mostly high-confidence). Paused until the CTC backend exists.
- **Remaining ideas:** voice onset on the vocal stem combined with recognizer confidence; a CTC aligner (Later) whose
  frame-level emissions give onsets without DTW lag; a stronger separation model if its license is confirmed.
- **Done when:** ≥95 % within 0.3 s on the benchmark with the default preset, numbers in `HISTORY.md`.

### R2. Word and syllable precision
- Acoustic syllable split (energy/pitch change points) instead of character-weight split; better last-word-of-line ends.
- Japanese morphological analysis (`lindera`, MIT) for word level; pinyin normalization for Chinese.
- **Done when:** a word-level reference exists for at least one song and word MAE is reported.

### R3. Benchmark set and harness
- Exists: `scripts/bench.py` + 8 reference songs (owner's, outside the repo). Still to do: Japanese songs, a reference
  for *Don't Skip Me*, JamendoLyrics MultiLang once its license is confirmed, results in `docs/BENCHMARK.md`
  (+ `.ko.md`), re-check the separation default on the benchmark; make the gap pass cheaper (it re-recognizes
  instrumental breaks: +40 % time with `fast`; packing gaps into one buffer loses accuracy; skipping unvoiced gaps
  works only on the vocal stem — the full mix needs a vocal-presence detector that ignores the band).
- Short CC-licensed regression clips in CI (needs a tiny model download in CI or a cached model).

## 2. GUI (M3)

### R4. Tauri editor
- First version exists (see `HISTORY.md`): load → align with progress → waveform editor (karaoke line, edge drag,
  tap-sync, nudge, word mode, low-confidence marks, undo, save JSON) → export with CSV frame columns.
- Still to do: drive the real window on the owner's songs and fix what feels slow;
  try the CLI install on Windows and Linux (only macOS was run); a release bundle once R5 exists.
- **Done when:** one song is finished in under 5 minutes with auto-align + correction (owner's test).

## 3. Release and distribution (M4)

### R5. Repository and release
- Create `emotionq-labs/lyricq` (owner's decision), protect `main`/`develop`, enable the three CI checks and
  `branch-policy`.
- Release workflow based on MasterQ's: CLI binaries (macOS arm64/x64 with Metal, Windows, Linux) and Tauri installers,
  release notes from both changelogs. Local (ad-hoc) signing first.
- Switch in-app updates on (built, off while `plugins.updater.pubkey` in `tauri.conf.json` is empty): create the key pair
  (`cargo tauri signer generate`), commit only the public key, keep a backup of the private one, and give the workflow
  `TAURI_SIGNING_PRIVATE_KEY` and its password as secrets. Build with `scripts/bundle_gui.py`, upload the packages and
  `latest.json` (`scripts/update_manifest.py`). Then try an update on Windows and Linux; only macOS was run.
- Homebrew tap (formula + cask), crates.io (`lyricq-core`, `lyricq-cli`), later winget/Scoop.

### R6. Developer ID signing and notarization, Windows code signing
- Deferred by decision; needs the owner's Apple Developer / signing certificates.

## 4. Later
- `ctc` backend (wav2vec2-family CTC + Viterbi forced alignment, permissive models only).
- GPU builds for Windows/Linux (CUDA/Vulkan features).
- Overlapping duet parts (per-singer separation and alignment).
- More formats (TTML).
