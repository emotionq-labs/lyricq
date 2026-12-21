# Contributing to LyricQ

**English** · [한국어](CONTRIBUTING.ko.md)

LyricQ follows **Git flow** and **Semantic Versioning**.

## Branches

| Branch | Purpose | Branches from | Merges into |
|---|---|---|---|
| `main` | Released code only. Every commit on `main` is a tagged release (`vX.Y.Z`). | — | — |
| `develop` | Integration branch for the next release. **Open pull requests against this branch.** | `main` | — |
| `feature/<name>` | New features and non-urgent fixes. | `develop` | `develop` |
| `release/<X.Y.Z>` | Release stabilization: version bump, changelog, final fixes only. | `develop` | `main` and `develop` |
| `hotfix/<X.Y.Z>` | Urgent fix for a released version. | `main` | `main` and `develop` |

## Workflow

1. `git checkout develop && git pull`, then `git checkout -b feature/<name>`.
2. Open a pull request into `develop`. CI (`fmt`, `clippy -D warnings`, `test` on Linux/macOS/Windows) must pass.
3. Every pull request is merged with a **merge commit**; squash and rebase merging are disabled.
4. A branch that is behind its base must be updated (*Update branch*) and pass CI again before it can be merged.
5. `main` and `develop` reject direct pushes, also from administrators. The `branch-policy` check enforces which
   branches may target them: `develop` takes `feature/*`, `bugfix/*`, `release/*`, `hotfix/*` and
   `chore/backmerge-*`; `main` takes only `release/*` and `hotfix/*` from this repository.

## Releasing

1. Start: `git checkout -b release/X.Y.Z develop` and push it.
2. On the release branch: bump `version` in the workspace `Cargo.toml`, update `CHANGELOG.md`, fix release-blocking bugs only.
3. Finish: merge `release/X.Y.Z` into `main` (merge commit), tag `vX.Y.Z` on `main`, merge `main` back into `develop`, delete the release branch.
4. The tag starts `.github/workflows/release.yml`: it builds the CLI archives and the app installers, signs the update
   packages and publishes the GitHub Release with the changelog entries of both languages. The tag must match `version`.
5. Check that `latest.json` is attached. Installed apps find the new version through it.

Update packages are signed with the key matching `plugins.updater.pubkey` in `tauri.conf.json` (repository secrets
`TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`). Installed apps accept only this key: never replace it,
and keep a backup outside GitHub, which does not show secrets again. A pull request that changes the packaging runs the
same builds without publishing.

## Hotfixes

`git checkout -b hotfix/X.Y.Z main` → fix → merge into `main` + tag → merge into `develop`.

## Versioning

SemVer: `MAJOR` for breaking CLI or JSON timeline format changes, `MINOR` for backwards-compatible features, `PATCH` for fixes.

## Commits

Clear, imperative summaries. Korean or English is fine. Keep unrelated changes in separate commits.

## Documentation language

All documentation is written in **both English and Korean**: `README.md`/`README.ko.md`,
`CONTRIBUTING.md`/`CONTRIBUTING.ko.md`, `CHANGELOG.md`/`CHANGELOG.ko.md`. GitHub Release notes contain
the English section followed by the Korean section (the release workflow assembles them from the two
changelogs). Update both files in the same pull request, and write PR descriptions in both languages.

## Before you push

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Working on alignment

Alignment logic lives in `lyricq-core` (`align/`, `pipeline.rs`); the CLI only parses arguments and writes files.
Building needs CMake and a C/C++ toolchain (whisper.cpp). Any change that can affect timing must be measured before
and after with `scripts/bench.py` (or `examples/m0.rs` + `scripts/eval_lines.py` for one song) on songs you have the
rights to, and the numbers go into
the pull request and `docs/HISTORY.md`. Do not commit audio you do not own.

The GUI (`crates/lyricq-gui`, Tauri 2, plain HTML/JS/CSS frontend like MasterQ) keeps its logic in `src/ops.rs`
(tested without Tauri); `src/lib.rs` only wires commands. On Linux, building the workspace needs WebKitGTK
(`libwebkit2gtk-4.1-dev`, see `.github/workflows/ci.yml`).

By contributing you agree that your contributions are dual licensed under MIT OR Apache-2.0.
