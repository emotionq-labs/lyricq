# Changelog

**English** · [한국어](CHANGELOG.ko.md)

All notable changes are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/) and the
project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.3.0] - 2027-01-03

### Changed
- More precise line and word times: both presets now also align the lyrics directly to the separated vocals with a new
  model, `omniasr-ctc` (Apache-2.0). Over 11 songs, lines starting within 0.3 s went from 78 to 85 %, and lines more than
  0.5 s off were halved (10 to 5 %). It is one more download (367 MB) and about 10 s more per song; without the model the
  CLI prints a note and goes on as before.

### Added
- `lyricq-gui`: drag in the overview above the waveform to move through the song. Playback pauses while dragging and
  goes on from the new position.

### Fixed
- `lyricq-gui` (macOS): quitting, or restarting for an update, after an alignment no longer ends in a crash report.

## [0.2.0] - 2027-01-01

### Changed
- `lyricq-gui`: new design built around the lyric sheet. Lines fill in as they are sung and lines to check are highlighted,
  above a blue timeline that stays in view; words are edited in place. Opening and aligning have their own start view,
  and export, the command line tool and updates moved into panels.
- Line starts and ends are more precise: both presets now place them on the separated vocals (median error of line starts
  over 10 songs 0.17 → 0.12 s). `fast` therefore also uses the `mdx-vocals` model (30 MB) and takes a few seconds more per
  song; `--no-separate` skips it, and without the model the CLI prints a note and goes on.
- A line now lasts until the next one when the pause between them is 2 s or shorter.

### Added
- `lyricq-gui`: a button that jumps to the next line to check, and buttons for *starts now* / *ends now*.
- `lyricq-gui`: ⌘/Ctrl + ← / → moves the end of the selected line or word by 50 ms (Shift: 10 ms).
- `lyricq-gui`: a line edge dragged close to the line before or after it snaps to it, without a gap or overlap. While
  paused, line and word edges also snap to the playhead.

### Fixed
- `lyricq-gui`: the playhead ran up to 0.35 s ahead of the sound after pressing play, then paused; taps in that time were off.

## [0.1.0] - 2026-12-22

### Added
- `lyricq-gui`: desktop editor (Tauri). Open a song (its lyrics are found by name) or a timeline JSON, align with
  *Fast*/*Accurate* (models download on first use), then fix lines on a waveform with tap-sync, edge drag, nudge keys
  and undo; a word mode applies the same keys and dragging to single words; save the JSON and export any format, CSV frame columns included.
- `lyricq-gui`: install, update and remove the `lyricq` command from the app. `scripts/bundle_gui.py` builds the app with
  the command inside.
- `lyricq-gui`: in-app updates from signed GitHub releases, installed only when you ask; the check at start can be
  turned off. `scripts/update_manifest.py` writes the `latest.json` a release needs.
- LyricQ logo and app icon.
- Prebuilt CLI archives and app installers for macOS (universal app), Windows and Linux, built by the release workflow.
- `lyricq-core`: lyrics-to-audio alignment engine — audio decoding (WAV/FLAC/MP3/M4A/OGG), Whisper (whisper.cpp)
  recognizer with DTW token timestamps, semi-global character alignment of the transcript against the lyrics,
  outlier rejection, a second recognition pass for unmatched lines, hallucination (collapsed timestamp) filtering,
  energy VAD and interpolation.
- Lyrics input: `.txt`, `.lrc` (re-sync) and `.md`; section headers and repeat markers are ignored; optional singer
  and backing-vocal handling (`--parts`).
- Output: JSON (canonical), LRC, Enhanced LRC, SRT, WebVTT and CSV (`start_time,end_time,lyrics`, optional
  `start_frame,end_frame` as `MM:SS.FF` with `--frames`/`--fps`, default 30 fps).
- Alignment levels `line`, `word`, `syllable` (Korean syllables, Japanese morae).
- CLI `lyricq`: `align`, `batch`, `convert`, `models list|download|remove|path`; presets `fast` (`small`) and
  `accurate` (`large-v3-turbo`); SHA-256-verified model downloads; exit codes for scripting and CI.
- Runs on the CPU by default; `--gpu` opts into the GPU (Metal) in builds with `--features metal`.
- Vocal separation before recognition: KUIELab MDX-Net vocals model (`mdx-vocals`, MIT, 30 MB) run in pure Rust by
  tract on all cores. On with `--preset accurate`, off with `fast`; `--separate` / `--no-separate` override it. On the vocal stem, line starts snap to voice onsets.
- Recognition skips leading silence in each window, and the second pass keeps the confidence-weighted best result.
- Performance notes in parentheses (`(Duet)`, `(soft piano)`, `[Chorus] (Duet)`) are no longer aligned as lyrics; the
  CLI (`skipped_notes` in `--json`) and the GUI list what was left out.
- Line, word and syllable times start on the voice instead of the breath before it (+200 ms; `--offset -200` restores
  the earlier lead-in).
- Gap pass: long stretches without recognized words (whisper skipping repeated phrases) are recognized again; with
  vocal separation, instrumental breaks are skipped.
- Fixed: `lyricq` could abort (exit 134) inside whisper.cpp on some songs; short windows are now decoded as one segment.
- `scripts/bench.py`: line-start accuracy over a set of reference songs; `eval_lines.py` pairs lines by text.
