# <img src="assets/logo.png" alt="LyricQ" width="360" />

**English** · [한국어](README.ko.md)

Open-source lyrics timeline extractor. Give it a song and its lyrics; LyricQ finds when every line, word and
(Korean/Japanese) syllable is sung and writes **LRC, Enhanced LRC, SRT, WebVTT, JSON or CSV**. It runs offline on
macOS, Windows and Linux.

- **Forced alignment, not transcription**: you provide the lyrics, LyricQ only finds the times. Recognition errors
  cost local accuracy instead of producing wrong lyrics.
- **Multilingual**: Korean, English, Japanese, Chinese and the other languages Whisper knows, including songs that
  mix languages.
- **CLI and desktop editor**: the CLI for batches and scripts, the GUI editor to align and then fix lines by ear; both
  share `lyricq-core`.

> Status: `0.3.0`. Lines start where the voice does: over eleven songs,
> 85 % of line starts are within 0.3 s of the reference and 98 % within 1 s with `accurate` (more numbers in
> [docs/HISTORY.md](docs/HISTORY.md)). For subtitles that appear a little early, use `--offset -200`.

## Install

Download from the [latest release](https://github.com/emotionq-labs/lyricq/releases/latest). The app includes the `lyricq`
command and can install it for you.

| | App | Command only |
|---|---|---|
| macOS 11+ (Apple silicon, Intel) | `…-universal-apple-darwin.dmg` | `…-apple-darwin.tar.gz` |
| Windows (64-bit) | `…-setup.exe` or `.msi` | `…-windows-msvc.zip` |
| Linux (64-bit) | `.AppImage` or `.deb` | `…-linux-gnu.tar.gz` |

- The files are not signed with an Apple or Microsoft certificate yet. macOS: open the app once, then allow it under
  *System Settings → Privacy & Security → Open Anyway*. Windows: *More info → Run anyway*.
- Windows and Linux need a processor with AVX2 (most since 2013). On older ones, build from source.

### Build from source

Needs Rust stable, CMake and a C/C++ toolchain (for whisper.cpp):

```bash
cargo install --path crates/lyricq-cli                    # CPU only
cargo install --path crates/lyricq-cli --features metal   # macOS: adds Apple GPU support
```

LyricQ always runs on the CPU unless you pass `--gpu` (which needs a build with GPU support).

## Desktop editor (GUI)

<img src="assets/app-icon.png" alt="LyricQ app icon" width="96" align="right" />

```bash
cargo run --release -p lyricq-gui --features metal   # macOS with GPU; drop --features metal elsewhere
```

Drop a song (its lyrics file with the same name is picked up automatically) or a timeline `.json`, choose *Fast* or
*Accurate* and press *Align*; the first run downloads the model. Then fix the timeline while listening:

| Key / action | Effect |
|---|---|
| Space | Play / pause |
| Enter | Tap: the selected line starts at the playhead, the next line is selected |
| `]` | The selected line ends at the playhead |
| ← / → (Shift) | Move the selected line's start by 50 ms (10 ms); Alt moves the whole line |
| ⌘← / ⌘→ (Ctrl+← / Ctrl+→) | Move the selected line's end by 50 ms; with Shift 10 ms |
| ↑ / ↓ | Select the previous / next line |
| Click or drag in the overview (the strip above the waveform) | Move the playhead and the visible part of the waveform; playback goes on when you let go |
| Drag a line edge in the waveform | Move the start or end. Near the previous line’s end or next line’s start, the edge snaps to it; while paused it also snaps to the playhead, for words too. |
| W | Word mode on / off: Enter, `]`, the arrow keys and dragging act on the selected word instead of the line |
| `,` / `.` | Word mode: previous / next word |
| ⌘Z / ⇧⌘Z (Ctrl+Z / Ctrl+Y) | Undo / redo |
| ⌘S (Ctrl+S) | Save the timeline JSON |

Lines below confidence 0.6 are highlighted until you edit them, and the button next to the song title jumps to the next one. Words and syllables follow their line when it moves, so
fix lines first, then words. A line's start and end follow its first and last word. Lines stay
in order: a line moved past its neighbour pushes it along. *Export* writes any of the formats (CSV frame columns
included) to `lyrics/` next to the audio, and never overwrites a file unless you tick *Overwrite existing files*.

### Command line tool from the app

*Settings → Command line tool* installs the `lyricq` command it ships, without administrator
rights: to `~/.local/bin` on macOS and Linux, `%LOCALAPPDATA%\Programs\LyricQ\bin` on Windows. If that folder is not on
your `PATH`, the app shows what to add; it never edits your shell settings. After an app update the button becomes
*Update*; *Remove* deletes the command again. A `lyricq` from elsewhere (Homebrew, cargo) is never removed, and only
replaced if you confirm. Apps built with `scripts/bundle_gui.py` include the command; under `cargo run` it is there once
`cargo build --release -p lyricq-cli` has run.

### App updates

When it starts, the installed app asks GitHub whether a newer release exists, and shows it at the top. Nothing is downloaded
until you press *Update and restart*; the package is installed only if its signature is valid. Turn the check off, or
run it yourself, under *Settings → Updates*. This is separate from the `lyricq` command, which you update with its
own button.

## Quick start

```bash
lyricq models download small mdx-vocals omniasr-ctc  # once: 587 MB, SHA-256 verified
lyricq align song.wav --lyrics song.txt            # → lyrics/song.lrc
lyricq align song.wav -l song.txt --level word -f lrc,elrc,srt,json
lyricq batch ./album -f lrc,csv                    # 01-intro.wav ↔ 01-intro.txt, ...
lyricq convert lyrics/song.json -f vtt,csv --frames
```

Add `--download` to `align`/`batch` to fetch a missing model automatically. For the best accuracy use
`--preset accurate` (`large-v3-turbo`, 574 MB). Both presets use two more models for
precise times: `mdx-vocals` (30 MB) isolates the voice and `omniasr-ctc` (367 MB) finds the lyrics in it. Without them
`fast` still works, with less precise times.

## Commands

| Command | What it does |
|---|---|
| `align <AUDIO> -l <LYRICS>` | Align one song |
| `batch <DIR>` | Align every audio file in a folder with the lyrics file of the same name (`.txt` preferred, then `.md`, then `.lrc`) |
| `convert <JSON> -f <FORMATS>` | Re-render a saved JSON timeline (optionally `--level`, `--offset`) |
| `models list \| download \| remove \| path` | Manage recognition, separation and alignment models |

### Main options (`align`, `batch`)

| Option | Default | Description |
|---|---|---|
| `--lang` | `auto` | Lyrics language (`ko`, `en`, `ja`, …). `auto` guesses from the script of the lyrics, otherwise lets Whisper detect it |
| `--level` | `line` | `line`, `word` or `syllable` (Korean syllables, Japanese morae) |
| `-f, --format` | `lrc` | Comma-separated: `lrc,elrc,srt,vtt,json,csv` |
| `-o, --out` | `lyrics/` next to the audio | Output folder. Source files are never modified |
| `--preset` | `fast` | `fast` = `small` model listening to the full mix; `accurate` = `large-v3-turbo` listening to the separated vocals. Both place lines on the separated vocals |
| `--model` | — | Any recognition model from `lyricq models list` (overrides `--preset`) |
| `--separate` / `--no-separate` | by preset | `--separate`: recognize the separated vocals also with `fast`. `--no-separate`: never separate; faster, less precise times |
| `--parts` | off | Keep singer labels and backing vocals (see below) |
| `--frames` / `--fps` | off / `30` | Add `start_frame,end_frame` (`MM:SS.FF`) to CSV |
| `--offset` | `0` | Shift all times (ms, negative = earlier) |
| `--fail-under` | — | Exit with code 5 when mean confidence is below this (CI) |
| `--review-below` | `0.6` | Lines below this confidence are listed for review |
| `--gpu` | off | Use the GPU (Metal on macOS) in builds with GPU support; the default is the CPU |
| `--json` | off | Machine-readable summary on stdout |

## Lyrics input

- **`.txt`**: one lyric line per line, a blank line starts a new stanza. Section headers on their own line
  (`[Verse]`, `[Chorus]`) and trailing repeat markers (`(x2)`, `×3`) are not aligned. Neither are performance notes in parentheses on their
  own line (`(Duet)`, `(soft piano)`) or after a header (`[Chorus] (Duet)`) (the former are listed after the run). Sung
  parentheses such as `(ooh yeah)` stay, and so do notes lyricq does not recognize: delete those from the file.
- **`.lrc`**: existing timestamps and Enhanced LRC word tags are discarded and the text is re-aligned;
  `[ti:] [ar:] [al:]` are kept.
- **`.md`**: headings are section headers; list markers, emphasis and inline code are stripped; code blocks,
  tables, HTML and images are ignored; links keep their text; YAML front matter `title`/`artist`/`album` becomes
  LRC tags.
- UTF-8 (with or without BOM) and UTF-16 with BOM.

**Duets and chorus.** By default only the lyrics are output: bracket singer labels at the start of a line (`[F]`,
`[M]`, `[D]`) are removed, and text in parentheses stays in the line as written. With `--parts`, singer labels
(including `Name:` prefixes) are kept (`F: ` prefix in LRC, `<v F>` in VTT, a `singer` column in CSV) and backing
vocals in parentheses are kept separately and not word-aligned.

## Output formats

| Format | File | Notes |
|---|---|---|
| `json` | `<stem>.json` | Canonical: lines → words → syllables, ms times, confidence, metadata. `convert` reads it back |
| `lrc` | `<stem>.lrc` | `[mm:ss.xx]` per line |
| `elrc` | `<stem>.enhanced.lrc` | Enhanced LRC (A2) with `<mm:ss.xx>` word/syllable tags |
| `srt` | `<stem>.srt` | One cue per line |
| `vtt` | `<stem>.vtt` | WebVTT, with `<hh:mm:ss.mmm>` word timing at `word` level |
| `csv` | `<stem>.csv` | `start_time,end_time,lyrics` (`HH:MM:SS.mmm`); `--frames` adds `start_frame,end_frame` as `MM:SS.FF` (minutes, seconds, frame inside that second = `floor(ms × fps / 1000)`; frames padded to 2 digits, 3 above 100 fps); one row per unit of `--level`; UTF-8 with BOM |

```csv
start_time,end_time,start_frame,end_frame,lyrics
00:00:12.340,00:00:15.020,00:12.10,00:15.00,너를 처음 만난 날
```

## Models

Models are downloaded on first use, never bundled, and verified against their SHA-256. They live in the OS data
directory (`lyricq models path`; override with `LYRICQ_MODEL_DIR`). For offline machines, copy the model file into
that directory. Model licenses: [MODELS.md](MODELS.md).

## Exit codes

`0` success · `1` error · `2` invalid arguments · `3` model not installed · `4` some songs failed (`batch`) ·
`5` mean confidence below `--fail-under`

## How it works

Decode → vocal separation (KUIELab MDX-Net, ONNX, run in pure Rust by tract; `fast` still recognizes the full mix) → 16 kHz
mono → Whisper (whisper.cpp) transcription with DTW token timestamps, prompted with the lyrics →
semi-global character alignment of the normalized transcript against the normalized lyrics (Hangul decomposed into
jamo, katakana folded to hiragana) → outlier rejection and a second recognition pass over lines that found no match
→ interpolation inside voiced regions → forced alignment of the lyrics on the vocal stem (Omnilingual ASR CTC, ONNX, also run
by tract), line starts and ends moved to where the voice starts and stops on the vocal stem → JSON → other formats. Details and measurements: [docs/HISTORY.md](docs/HISTORY.md).

## Contributing and license

See [CONTRIBUTING.md](CONTRIBUTING.md). Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
LyricQ only processes files on your machine and sends nothing anywhere except model downloads.
