# LyricQ Plan — Lyrics Timeline Extractor

**English** · [한국어](PLAN.ko.md)

Written **2026-12-19** · Status: draft (key decisions confirmed, §13)

> An open-source tool that takes an audio file and its lyrics text, finds the start/end time of every line, word and
> syllable, and exports LRC, SRT, VTT, JSON and CSV. It ships both a CLI and a GUI, and follows the same structure
> (Rust core · CLI · Tauri GUI) and conventions as its sibling project [MasterQ](https://github.com/emotionq-labs/masterq).

---

## 1. Overview

### Problem
- Syncing lyrics (LRC etc.) for streaming services, karaoke or video subtitles **by hand takes more than 30 minutes per
  song**, and word-level karaoke sync takes several times longer.
- Existing automatic aligners are mostly Python research code (hard to install, GPU-dependent) or paid cloud services.
  **Free tools that run offline, install easily and handle Korean and Japanese** are rare.
- More distribution platforms ask for synced-lyrics metadata, adding repetitive work for independent musicians.

### Goals
1. From lyrics text + audio alone, produce a timeline that is **usable as-is at line level**, and that needs only a few
   fixes in the GUI at word/syllable level.
2. Run **offline** on macOS · Windows · Linux from a single binary / single installer.
3. The CLI (automation, batch) and the GUI (review, correction) share **the same core**.

### Target users
| User | Mainly uses |
|---|---|
| Independent musicians · labels | Album batch → LRC for distributors |
| Karaoke · lyric-video makers | Word/syllable Enhanced LRC, SRT/VTT |
| Video editors · subtitlers | SRT / VTT |
| Developers · researchers | JSON / CSV, the `lyricq-core` library |

## 2. Scope

### In scope
- **Forced alignment** of user-provided lyrics to the audio
- Alignment levels: line · word · syllable (Korean, Japanese)
- Vocal separation to improve accuracy (can be turned off)
- Album-folder batch processing
- Manual correction and tap-sync over a waveform in the GUI
- Output: LRC, Enhanced LRC, SRT, VTT, JSON, CSV, and conversion between them

### Non-goals
- Lyrics transcription — the user always provides the lyrics
- Lyrics search · download · scraping
- Cloud service · accounts · remote upload
- Lyric-video rendering (use the exported SRT/VTT in another tool)
- Modifying the audio (source files are never changed)

## 3. Usage scenarios

**① One song → LRC (CLI)**
```bash
lyricq align song.wav --lyrics song.txt -f lrc
# → lyrics/song.lrc
```

**② Album batch (CLI)**
```bash
lyricq batch ./album -f lrc,srt,json --level word
# pairs files with the same name minus extension, e.g. 01-intro.wav ↔ 01-intro.txt
# → ./album/lyrics/01-intro.lrc ... + per-song confidence summary table
```

**③ GUI correction**
1. Drag and drop the audio and lyrics file (or paste the lyrics)
2. *Auto-align* → progress bar (separation → alignment)
3. Play back in the editor to check the highlight, and drag the boundaries of low-confidence lines on the waveform
4. *Export* → choose formats

## 4. Functional requirements

### 4.1 Input
- Audio: WAV · FLAC · MP3 · M4A (AAC/ALAC) · OGG (Vorbis/Opus). Decoding with `symphonia` (pure Rust, MPL-2.0 —
  compatibility to verify)
- Lyrics: UTF-8 `.txt` (UTF-8 BOM and UTF-16 auto-detected)
  - one line = one lyric line, blank line = stanza break
  - section/repeat markers like `[Verse]`, `[Chorus]`, `(x2)` are excluded from alignment and kept only as output metadata
  - an `.lrc` that already has timestamps can be input: only its text is used and it is re-aligned (resync)
- Lyrics: Markdown `.md` — supported for lyrics kept in notes or wikis
  - `#`–`######` headings are section tags (treated like `[Verse]`), blank lines are stanza breaks
  - list markers (`-`, `*`, `1.`), emphasis (`**`, `_`) and inline-code marks are stripped, keeping only the text
  - YAML front matter (`title`, `artist`, `album`), if present, becomes the LRC `[ti:] [ar:] [al:]` tags
  - code blocks, tables, HTML and link target URLs are not treated as lyrics (links keep only their display text)
- Language: `--lang auto` (default; script of the lyrics text + model language detection) or `ko` · `en` · `ja` · `zh` ·
  `es` · `fr` · `de` etc. Mixed languages within a song (Korean + English chorus) are handled by detecting the script per line

### 4.2 Alignment levels
| Level | Unit | Notes |
|---|---|---|
| `line` | one lyric line | default |
| `word` | whitespace-separated word (morphological unit for Japanese/Chinese) | |
| `syllable` | Korean syllable (character), Japanese mora (kana) | word spans are subdivided using acoustic features; same as `word` for other languages |

### 4.3 Output
- **JSON is the canonical format**; all others are converted from it (re-convert any time with `lyricq convert`).

| Format | Extension | Contents |
|---|---|---|
| `json` | `.json` | line → word → syllable hierarchy, start/end (ms), confidence (0–1), metadata (language, model, version) |
| `lrc` | `.lrc` | `[mm:ss.xx]` line timestamps, `[ti:] [ar:] [al:] [length:]` tags |
| `elrc` | `.lrc` | Enhanced LRC (A2) — `<mm:ss.xx>` word tags inside lines |
| `srt` | `.srt` | line-level subtitles |
| `vtt` | `.vtt` | WebVTT, with `<00:00:01.000>` word timing tags at `word` level and above |
| `csv` | `.csv` | `start_time,end_time,lyrics` by default, frame columns as an option (see below) |

JSON example:
```json
{
  "version": 1,
  "audio": { "file": "song.wav", "duration_ms": 213400 },
  "language": "ko",
  "engine": { "backend": "whisper", "model": "small", "separation": true, "lyricq": "0.1.0" },
  "lines": [
    { "text": "너를 처음 만난 날", "start_ms": 12340, "end_ms": 15020, "confidence": 0.91,
      "words": [ { "text": "너를", "start_ms": 12340, "end_ms": 12880, "confidence": 0.94,
                   "syllables": [ { "text": "너", "start_ms": 12340, "end_ms": 12600 } ] } ] }
  ]
}
```

CSV output:
- **The default columns are `start_time,end_time,lyrics`** — the minimum needed to paste straight into a spreadsheet or
  video editor
  - Time format is `HH:MM:SS.mmm` (e.g. `00:00:12.340`)
  - One row per unit of `--level`: one row per line for `line`, one per word/syllable for `word`/`syllable`
  - UTF-8 (with BOM, so Excel does not garble Korean), RFC 4180 quoting (lyrics containing commas or quotes)
- The **`--frames` option** adds `start_frame,end_frame` columns after `end_time`
  - The frame rate is **30 fps** by default and can be changed with `--fps <N>` (e.g. `24`, `25`, `60`)
  - Calculation: `start_frame = floor(start_time × fps)`, `end_frame = floor(end_time × fps)`, frame 0 = 0 s.
    Drop-frame timecode (29.97) is not supported in v1
- With `--parts`, a `singer` column is appended at the end (§4.4)
- Use JSON when analysis values such as confidence or line index are needed

```csv
start_time,end_time,lyrics
00:00:12.340,00:00:15.020,너를 처음 만난 날
```
```csv
start_time,end_time,start_frame,end_frame,lyrics
00:00:12.340,00:00:15.020,370,450,너를 처음 만난 날
```

### 4.4 Duet · chorus labels (optional)
- **By default only the lyrics are output.** Bracketed singer labels such as `[F]`, `[M]`, `[D]` at the start of a line
  are not sung, so they are left out of alignment and output; chorus/backing vocals inside parentheses `( … )` stay in
  the line's lyrics exactly as written
- With the **`--parts` option** (in the GUI, the *Singer & chorus labels* checkbox):
  - **Singer labels:** `[F]`, `[M]`, `[D]` (together) and a `Name:` prefix are recognized and kept in the JSON `singer`
    field, and output as a prefix like `F: ` in LRC/ELRC, a `<v F>` voice tag in VTT and a `singer` column in CSV
    (the `Name:` prefix is recognized only with this option, since it can be confused with colons inside lyrics)
  - **Backing vocals:** lyrics inside parentheses are marked `backing`, left out of word alignment, inherit the time
    range of the preceding line and are attached to that line (so the lead-vocal alignment stays stable)
- **Aligning two overlapping lines at once** (different singers singing simultaneously) is not done in v1 regardless of
  the option. The line that starts first wins, and the GUI is used to fix it. Per-singer separated alignment is a
  post-v1 ROADMAP item
- Why: most consumers (LRC players, distributor submissions) want only the lyrics text and show one line at a time.
  Overlap alignment requires separating vocals again per singer, which costs much for little gain

### 4.5 Quality aids
- A **confidence score** per line; lines below the threshold (default 0.6) are highlighted in the CLI summary and the GUI
- Post-processing: enforce monotonically increasing times, minimum length (80 ms per word), remove overlaps, end a line
  at the next line's start or at the start of silence
- Global offset `--offset <ms>` (to compensate for player latency)

## 5. Technical design

### 5.1 Structure (Cargo workspace, same as MasterQ)
```
lyricq/
├─ crates/
│  ├─ lyricq-core/   # audio loading, vocal separation, VAD, alignment, post-processing, format I/O, model management
│  ├─ lyricq-cli/    # clap-based CLI
│  └─ lyricq-gui/    # Tauri 2, vanilla HTML/CSS/JS front end like MasterQ (ui/)
├─ assets/              # shared images used by the app and READMEs
├─ docs/                # development documents (plan, roadmap, history) — excluded from releases
├─ .gitattributes       # docs/ export-ignore
└─ .github/workflows/
```
- `lyricq-core` is also published on crates.io as a library (so other apps can use just the alignment engine)
- The core reports progress through a callback (`ProgressSink`); the CLI shows a progress bar, the GUI receives Tauri events

### 5.2 Processing pipeline
```
decode (symphonia) → resample to 16 kHz mono (rubato)
   → [vocal separation] ONNX (ort) — on by default, off with --no-separate
   → VAD — find regions without singing (intro, interlude, outro)
   → lyrics normalization · tokenization (per language)
   → alignment backend (Aligner trait)
   → post-processing · confidence
   → JSON → requested formats
```
- **Vocal separation:** accompaniment is the largest source of alignment errors, so it is on by default. **The recommended
  default is a UVR MDX-Net vocal model (ONNX)** — it is already distributed as ONNX and runs directly through `ort`, a
  model is only tens of MB, and it is fast even on CPU. Alignment only needs "audible vocals", so differences in
  separation quality translate little into alignment accuracy. HTDemucs is cleaner but heavy and its ONNX conversion
  (STFT ops) is tricky, so it is deferred past v1 as a `--separator htdemucs` option. M0 compares 2–3 MDX vocal models
  to pick one, and confirming the upstream license is a condition for making it the default.
- **VAD:** energy-based on the separated vocals vs. model-based (Silero VAD ONNX, MIT — to verify), chosen in M0. Narrowing
  the search to singing regions reduces repeated choruses snapping to the wrong place.

### 5.3 Alignment backends
Abstracted behind an `Aligner` trait so backends are swappable.

**v1 `whisper` (default)** — recognition + text alignment
1. Recognize the vocal track with `whisper-rs` (whisper.cpp bindings, MIT) and obtain DTW token timestamps (`t_dtw`).
   Pass the user's lyrics as the initial prompt to steer recognition toward them
2. Convert recognized text and the user's lyrics into a **normalized representation** and pair them with
   Needleman–Wunsch (global alignment)
   - Korean: decompose into Hangul jamo (robust to misrecognized final consonants that sound alike)
   - Japanese: convert to readings (kana) with `lindera` (MIT, morphological analysis)
   - Chinese: convert to pinyin (crate chosen in M2)
   - Others: lowercase, strip punctuation, Unicode normalization (NFKC)
3. Paired words take the recognized times; unpaired words are interpolated between neighboring anchors in proportion
   to character count
4. Korean/Japanese `syllable` splits a word span at energy/pitch change points (falls back to even division)

> whisper.cpp marks DTW token timestamps as an **experimental feature** upstream. M0 measures their accuracy on real
> singing; if they fall short, v2 moves up.

**v2 `ctc` (precise mode)** — true forced alignment
- Run per-language wav2vec2-family CTC acoustic models through ONNX and Viterbi-align them against the lyrics token sequence
- Unaffected by recognition errors, giving more accurate word and syllable boundaries
- Model licensing is the key issue: Meta's MMS alignment model is **CC-BY-NC 4.0, so it is excluded from the defaults**;
  only per-language models released under Apache-2.0/MIT go on the default list

### 5.4 Model management
- Models are not bundled in the binary; they are **downloaded on first use** (`lyricq models download <name>`)
- The model list (`models.toml`) records URL · size · SHA-256 · license; the hash is verified after download
- Cache: OS-standard path (`dirs` crate), overridable with `LYRICQ_MODEL_DIR`. `lyricq models list` shows paths, sizes and licenses
- Whisper sizes `tiny / base / small / medium / large-v3(-turbo)`. Simplified into two presets:
  - **`fast` (default) = `small`** (about 200 MB quantized) — the lyrics are given as ground truth and text alignment
    absorbs recognition errors, so a large model is not essential. A small first download makes a good first experience
  - **`accurate` = `large-v3-turbo`** (about 600 MB–1 GB quantized) — for languages where small models are weak, such
    as Korean and Japanese, and for retrying low-confidence songs. It is faster and more accurate than `medium`, so
    `medium` is not a preset
  - Both models have whisper.cpp DTW alignment-head presets (`WHISPER_AHEADS_SMALL`, `WHISPER_AHEADS_LARGE_V3_TURBO`),
    so word timestamps work out of the box
  - When many lines fall below the confidence threshold, the CLI and GUI suggest re-running with `accurate`. The default
    is re-checked against M0 measurements
- Offline environments: document the file-name rules so model files can be copied in manually

### 5.5 Acceleration
- CPU (multi-threaded) by default. whisper.cpp's Metal (macOS), CUDA/Vulkan and ONNX Runtime's CoreML/CUDA execution
  providers are offered as **Cargo features**
- Release binaries: Metal on for macOS; CPU by default for Windows/Linux, GPU builds considered after M4

### 5.6 Licensing principles
- Code: `MIT OR Apache-2.0` (same as MasterQ)
- Dependencies of the default build must be compatible with that. Incompatible ones go behind an opt-in feature, like
  MasterQ's `mp3` feature
- **Model weights in the defaults must also allow commercial use.** Non-commercial models require the user to choose them
  explicitly and acknowledge the license
- Status of default candidates ("to verify" must be settled against the license file in the original repository)

| Component | License | Status |
|---|---|---|
| whisper.cpp / `whisper-rs` | MIT | confirmed |
| Whisper model weights (OpenAI) | MIT | confirmed |
| UVR MDX-Net ONNX weights | MIT (per mirrors) | to verify — upstream `TRvlvr/model_repo` |
| HTDemucs | MIT | to verify |
| Meta MMS forced-alignment model | CC-BY-NC 4.0 | excluded from defaults |
| `symphonia` | MPL-2.0 | compatibility to verify |
| ONNX Runtime / `ort` | MIT / MIT OR Apache-2.0 | to verify |

## 6. CLI design

```
lyricq align <AUDIO> --lyrics <TXT|LRC|MD> [options]
lyricq batch <DIR> [options]            # process every audio/lyrics pair with the same name
lyricq convert <JSON> -f <FORMATS>      # convert a saved JSON to other formats
lyricq models list | download <NAME> | remove <NAME>
```

| Option | Default | Description |
|---|---|---|
| `--lang <auto\|ko\|en\|ja…>` | `auto` | lyrics language |
| `--level <line\|word\|syllable>` | `line` | alignment level |
| `-f, --format <list>` | `lrc` | comma-separated from `lrc,elrc,srt,vtt,json,csv` |
| `-o, --out <DIR>` | `<input folder>/lyrics/` | output folder |
| `--backend <whisper\|ctc>` | `whisper` | alignment backend |
| `--preset <fast\|accurate>` | `fast` | `small` / `large-v3-turbo` preset |
| `--model <NAME>` | — | pick a whisper model directly (overrides the preset) |
| `--no-separate` | — | disable vocal separation (for vocal-only tracks) |
| `--frames` | — | add `start_frame,end_frame` columns to CSV |
| `--fps <N>` | `30` | frame rate for `--frames` |
| `--parts` | — | include singer and backing-vocal labels in output (lyrics only by default, §4.4) |
| `--offset <ms>` | `0` | global offset |
| `--overwrite` | — | overwrite output files with the same name |
| `--json` | — | print the result summary as JSON on stdout (for scripts) |
| `-q / -v` | — | quieter / more verbose |

- Source audio and lyrics are never modified. Output goes to a `lyrics/` folder by default (MasterQ's `mastered/` convention)
- `--help` and runtime messages are in English
- Exit codes: `0` success · `1` general error · `2` invalid arguments · `3` model missing (with download hint) ·
  `4` some songs failed (batch) · `5` below confidence threshold (with `--fail-under <0–1>`, for CI)

## 7. GUI design

A Tauri 2 desktop app built around a single workflow.

1. **Load** — drag and drop audio and lyrics, type/paste lyrics, choose language · level · model
2. **Align** — step-by-step progress (separation → VAD → alignment), cancellable. On first run, a model download prompt with progress
3. **Editor**
   - Top: waveform (switch separated vocals / original) + line and word span blocks
   - Bottom: lyrics list. Karaoke highlight of the current line/word during playback; click to seek
   - Drag span boundaries, nudge a line back/forward (keys `[` `]`), global offset slider
   - **Tap-sync mode**: press the space bar during playback to mark line starts by hand (fallback for songs where the automatic result is poor)
   - Low-confidence lines highlighted in yellow, *jump to next suspect line* button
   - Playback speed 0.5×–1.0×, undo/redo, save a work file (JSON) and resume editing later
4. **Export** — select multiple formats, preview, save location. Choosing CSV shows an *Add frame columns* checkbox and an fps field (default 30)
- Also: light/dark theme (reuse MasterQ's `theme.js`), English/Korean UI, install the CLI from the GUI (same approach as MasterQ R13)
- Quality is exposed only as two buttons, *Fast* (`fast`) / *Accurate* (`accurate`); model names live in advanced settings
- **Shipped as a separate app from MasterQ.** Sharing happens at the level of conventions (docs, CI, release structure)
  and UI assets (`theme.js`), not code copies; neither depends on the other's crates

## 8. Quality targets and evaluation

### Metrics
- **Mean absolute error (MAE) of word onsets** and **share within tolerance (±0.3 s)** — at line and word level
- Processing time (multiple of real time)

### Datasets
- **JamendoLyrics MultiLang** — 80 songs in English, French, German and Spanish, an alignment benchmark with word-level
  ground truth. The license of the dataset itself and of each song is **to verify** (the derivative Jam-ALT is CC BY 4.0)
- **Own Korean and Japanese test sets** — songs whose rights are secured (own productions, CC-licensed songs), with
  hand-made ground-truth timelines, at least 10 songs each. Only what the rights allow goes into the repository; the
  rest is for local evaluation only
- CI regression test: a few short (10–20 s) CC clips to check that alignment does not get worse than before

### Targets (v1.0, separation on, `small` model — adjusted after M0)
| Level | Target |
|---|---|
| Line | ≥ 95% within ±0.3 s |
| Word | MAE ≤ 0.2 s, ≥ 85% within ±0.3 s |
| Korean syllable | ≥ 75% within ±0.3 s (assuming GUI correction) |

- An evaluation harness (`cargo run -p lyricq-bench`) in the workspace, with results published in `docs/BENCHMARK.md` (+`.ko.md`)

## 9. Performance targets
- Apple Silicon (M1 or later) CPU, 3-minute song, separation included, `small` model: **under 60 seconds**
- Under 30 seconds with Metal
- Peak memory under 2 GB (`small`)
- Batch runs process songs sequentially but load the models only once

## 10. Open-source operations
- Repository: `emotionq-labs/lyricq` (as of 2026-12-19 the GitHub repository name and both `lyricq` and `syncq` on crates.io are available)
- All documents in English + Korean. User-facing documents (`README`, `CONTRIBUTING`, `CHANGELOG`, `MODELS`) live in the repo root
- **Development documents live in `docs/` at the repo root** — this plan (`PLAN`), `ROADMAP`, `HISTORY`, `BENCHMARK` etc.
  - `docs/` is documentation only and **never part of a release**: `docs/ export-ignore` in `.gitattributes` keeps it out
    of GitHub's auto-generated source archives and `git archive`, and binaries · installers · crates are built from
    `crates/` only, so it never gets in
  - Therefore files the app needs (icons, images, the model list) never go in `docs/`; they live in `assets/` or inside the relevant crate
  - Finishing a task means deleting it from `ROADMAP` and moving it into `HISTORY` in the same PR (MasterQ convention)
- Git flow + SemVer. `main` and `develop` protected, PR + 3 CI checks (`cargo fmt --check`, `clippy -D warnings`, `cargo test`)
- Releases: based on MasterQ's `.github/workflows/release.yml`, building CLI binaries and Tauri installers for macOS
  (arm64/x64) · Windows · Linux; release notes combine the English and Korean changelogs
- **Code signing: local (ad-hoc) signing first** — macOS is only ad-hoc signed via `bundle.macOS.signingIdentity: "-"`
  in `tauri.conf.json` (MasterQ's current approach), and Windows is unsigned. The README explains how to get past
  Gatekeeper (*Open Anyway* or `xattr -dr com.apple.quarantine`) and SmartScreen. Apple Developer ID signing and
  notarization and Windows code signing are deferred to the ROADMAP
- Distribution: GitHub Releases → Homebrew tap (formula + cask) → crates.io (`lyricq-core`, `lyricq-cli`) → winget/Scoop
- An issue template for "misaligned song" reports (language, genre, confidence, wrong line times) — audio attached only when the reporter holds the rights
- Code of conduct, security policy (SECURITY.md), model license notice file (`MODELS.md`)

## 11. Milestones

| Phase | Duration (est.) | Contents | Done when |
|---|---|---|---|
| **M0 Feasibility** | 1–2 weeks | Measure singing alignment with whisper-rs DTW timestamps, measure ONNX separation speed, 3 songs each in Korean, English, Japanese | Measured line-level ±0.3 s rate; backend, separation model and default whisper size decided; results recorded in `HISTORY` |
| **M1 CLI MVP** | 3–4 weeks | `align`, line level, LRC/SRT/JSON, model download | One song from fresh install to LRC in two commands |
| **M2 Precision · batch** | 4 weeks | Word and syllable levels, ELRC/VTT/CSV, `batch`, `convert`, vocal separation, confidence, benchmark harness | Close to the §8 word targets, JamendoLyrics results published |
| **M3 GUI** | 4–6 weeks | Editor, tap-sync, export, CLI install | One song finished within 5 minutes with auto-align + correction |
| **M4 v1.0** | 2 weeks | Packaging (ad-hoc signing), docs, benchmark document, Homebrew | Installers for 3 OSes, complete bilingual docs including install instructions |
| Later | — | `ctc` backend, HTDemucs separation, GPU builds, overlapping duet-part alignment, Developer ID signing and notarization, format extensions (TTML) | Tracked in `ROADMAP` |

## 12. Risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| Recognition of singing is far less accurate than speech (vibrato, held vowels, accompaniment) | Alignment quality | Separation on by default, lyrics-driven global alignment absorbs recognition errors, confidence display + GUI correction, v2 CTC backend |
| whisper.cpp DTW timestamps are experimental | Word precision | Measure in M0; bring the CTC backend forward if insufficient |
| A repeated chorus snaps to another repetition | Wrong line order | Monotonic alignment constraint, VAD region constraint, neighboring-line context |
| Model weight licenses | Distribution · commercial use | Only permissive licenses as defaults, notice in `MODELS.md`, nothing on the default list before its upstream license is confirmed |
| Binary · model size | Install experience | Separate model download, small default model, progress and size shown |
| Shipping ONNX Runtime native libraries | Build · packaging | Verify static/dynamic linking with `ort` on all 3 OSes in M0 |
| Copyright (audio · lyrics) | Legal | The tool only processes the user's own files locally and sends nothing out; test sets use only songs whose rights are confirmed |
| Single-maintainer load | Sustainability | Share CI, release and doc structure with MasterQ; ROADMAP/HISTORY make hand-over easy |

## 13. Decisions (confirmed 2026-12-19)

| Item | Decision |
|---|---|
| Project name | **`lyricq`** (app display name `LyricQ`, repository `emotionq-labs/lyricq`) |
| Lyrics input formats | `.txt` · `.lrc` · `.md` (§4.1) |
| Duets · chorus | **Lyrics only by default**; singer and backing-vocal labels via the `--parts` option. Overlap alignment after v1 (§4.4) |
| Default model | `fast` = `small` (default), `accurate` = `large-v3-turbo` (§5.4) |
| Vocal separation | UVR MDX-Net vocal ONNX by default; HTDemucs as an option after v1 (§5.2) |
| Relationship with MasterQ | Separate app — shares only conventions and UI assets, no crate dependency (§7) |
| macOS signing | Local (ad-hoc) signing first; proper signing and notarization in the ROADMAP (§10) |

Name review record (2026-12-19): `lyricq` (free on crates.io, 2 same-named GitHub repos), `lyncq` (0, hard to read),
`syncq` (5, does not reveal a lyrics tool), `cueq` (2, mistaken for a subtitle tool), `lyriq` (30, common name).

### To check in M0
- Accuracy of whisper.cpp DTW word timestamps on singing → re-confirm the default model (`small`)
- Compare 2–3 MDX-Net vocal models and confirm the upstream (`TRvlvr/model_repo`) license
- Licenses of the JamendoLyrics dataset and its songs; license compatibility of `symphonia` (MPL-2.0) and `ort`
- Verify `ort` (ONNX Runtime) linking on all 3 OSes

---

### References
- whisper.cpp `whisper.h` — `dtw_token_timestamps`, `t_dtw` (experimental): <https://github.com/ggml-org/whisper.cpp/blob/master/whisper.h>
- `whisper-rs` `DtwParameters`: <https://docs.rs/whisper-rs/>
- JamendoLyrics MultiLang (Durand et al., ICASSP 2023), Jam-ALT (CC BY 4.0): <https://arxiv.org/abs/2311.13987>, <https://huggingface.co/datasets/audioshake/jam-alt>
- UVR model upstream repository: <https://github.com/TRvlvr/model_repo>
