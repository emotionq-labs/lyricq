# LyricQ — project guidelines

Open-source lyrics timeline extractor (Rust core · CLI · Tauri GUI editor). Sibling project of MasterQ; hosted at
`emotionq-labs/lyricq`.

## Project documents in `docs/` — read before starting work

- `docs/PLAN.md` — the confirmed plan (scope, decisions, milestones).
- `docs/ROADMAP.md` — what to do next. Pick items from it unless the owner asks for something else.
- `docs/HISTORY.md` — what exists, why, M0 measurements and pitfalls. Read it before touching alignment.
- Keep them current in the same PR: a finished roadmap item moves into `HISTORY.md` and is deleted from `ROADMAP.md`.
- `docs/` is documentation only, excluded from releases (`.gitattributes` `export-ignore`); never put build inputs there.

## Documentation must be bilingual (English + Korean)

Every user-facing and development document exists as `<name>.md` + `<name>.ko.md`, cross-linked at the top, changed
together in the same PR. CLI `--help`, runtime messages and code comments stay English. PR descriptions in both languages.

## Workflow

- Git flow + SemVer (`CONTRIBUTING.md`), the same branch rules as MasterQ. Work on `feature/*`; PRs target `develop`;
  `main` and `develop` are protected (PR + 3 CI checks + `branch-policy`), so never commit to them directly.
- Before pushing: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
  Building needs CMake (whisper.cpp).
- Changes that can affect timing: measure before/after on the whole benchmark with `scripts/bench.py` (the owner's
  manifest lives outside the repo; ask for it) and record the numbers in `docs/HISTORY.md`. Never tune a constant on
  one song: it has misled before (see HISTORY "No line-start offset").
- Licensing: `MIT OR Apache-2.0`. Default dependencies and default models must allow commercial use; anything else is
  opt-in and listed in `MODELS.md`.
- Never modify user audio or lyrics; outputs go to `lyrics/` (or `-o`). When testing on the owner's songs, write to a
  scratch directory, never into their music folders.
