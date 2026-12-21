# LyricQ 기여 가이드

[English](CONTRIBUTING.md) · **한국어**

LyricQ는 **Git flow**와 **Semantic Versioning**을 따릅니다.

## 브랜치

| 브랜치 | 용도 | 분기 | 병합 대상 |
|---|---|---|---|
| `main` | 릴리스된 코드만. `main`의 모든 커밋은 태그된 릴리스(`vX.Y.Z`)입니다. | — | — |
| `develop` | 다음 릴리스를 위한 통합 브랜치. **Pull request는 이 브랜치로 엽니다.** | `main` | — |
| `feature/<name>` | 새 기능과 급하지 않은 수정. | `develop` | `develop` |
| `release/<X.Y.Z>` | 릴리스 안정화: 버전 올리기, changelog, 최종 수정만. | `develop` | `main`, `develop` |
| `hotfix/<X.Y.Z>` | 릴리스된 버전의 긴급 수정. | `main` | `main`, `develop` |

## 작업 흐름

1. `git checkout develop && git pull` 후 `git checkout -b feature/<name>`.
2. `develop`으로 pull request를 엽니다. CI(`fmt`, `clippy -D warnings`, Linux/macOS/Windows `test`)가 통과해야 합니다.
3. 모든 pull request는 **merge commit**으로 병합합니다. squash와 rebase merge는 꺼져 있습니다.
4. 대상 브랜치보다 뒤처진 브랜치는 최신 내용을 반영(*Update branch*)하고 CI를 다시 통과해야 병합할 수 있습니다.
5. `main`과 `develop`은 관리자를 포함해 직접 push할 수 없습니다. 대상에 따라 올릴 수 있는 브랜치는 `branch-policy` 체크가
   검사합니다. `develop`은 `feature/*`, `bugfix/*`, `release/*`, `hotfix/*`, `chore/backmerge-*`를 받고, `main`은 이 저장소의
   `release/*`와 `hotfix/*`만 받습니다.

## 릴리스

1. 시작: `git checkout -b release/X.Y.Z develop` 후 push.
2. 릴리스 브랜치에서: 워크스페이스 `Cargo.toml`의 `version` 올리기, `CHANGELOG.md`/`CHANGELOG.ko.md` 갱신, 릴리스를 막는 버그만 수정.
3. 종료: `release/X.Y.Z`를 `main`에 병합(merge commit) → `main`에 `vX.Y.Z` 태그 → `main`을 `develop`에 다시 병합 → 릴리스 브랜치 삭제.
4. 태그를 push하면 `.github/workflows/release.yml`이 CLI 압축 파일과 앱 설치 파일을 빌드하고, 업데이트 패키지에 서명한 뒤, 두
   언어의 changelog 항목으로 GitHub Release를 게시합니다. 태그는 `version`과 같아야 합니다.
5. `latest.json`이 첨부되었는지 확인합니다. 설치된 앱은 이 파일로 새 버전을 찾습니다.

업데이트 패키지는 `tauri.conf.json`의 `plugins.updater.pubkey`와 짝인 키로 서명합니다(저장소 secret `TAURI_SIGNING_PRIVATE_KEY`,
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`). 설치된 앱은 이 키만 받아들이므로 절대 바꾸지 말고, GitHub는 secret을 다시 보여 주지
않으므로 GitHub 밖에 백업해 두세요. 패키징을 바꾸는 pull request에서는 게시하지 않고 같은 빌드만 실행합니다.

## 핫픽스

`git checkout -b hotfix/X.Y.Z main` → 수정 → `main`에 병합 + 태그 → `develop`에 병합.

## 버전 관리

SemVer: CLI나 JSON 타임라인 형식이 깨지면 `MAJOR`, 하위 호환 기능은 `MINOR`, 수정은 `PATCH`.

## 커밋

명확한 명령형 요약을 씁니다. 한국어나 영어 모두 괜찮습니다. 관련 없는 변경은 커밋을 나눕니다.

## 문서 언어

모든 문서는 **영어와 한국어를 함께** 작성합니다: `README.md`/`README.ko.md`,
`CONTRIBUTING.md`/`CONTRIBUTING.ko.md`, `CHANGELOG.md`/`CHANGELOG.ko.md`. GitHub Release 노트에는
영어 섹션 다음에 한국어 섹션이 들어갑니다(릴리스 워크플로가 두 changelog에서 조립합니다).
같은 pull request에서 두 파일을 함께 고치고, PR 설명도 두 언어로 씁니다.

## push 전에

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 정렬 작업

정렬 로직은 `lyricq-core`(`align/`, `pipeline.rs`)에 있고, CLI는 인자를 해석하고 파일을 쓰기만 합니다. 빌드에는 CMake와
C/C++ 툴체인(whisper.cpp)이 필요합니다. 타이밍에 영향을 줄 수 있는 변경은 권리를 가진 곡으로 `scripts/bench.py`(곡 하나는
`examples/m0.rs` + `scripts/eval_lines.py`)를 써서 변경 전후를 측정하고, 그 수치를 pull request와 `docs/HISTORY.ko.md`에 적습니다.
권리가 없는 음원은 커밋하지 않습니다.

GUI(`crates/lyricq-gui`, Tauri 2, MasterQ처럼 순수 HTML/JS/CSS 프런트엔드)는 로직을 `src/ops.rs`에 두고(Tauri 없이 테스트),
`src/lib.rs`는 명령 연결만 합니다. Linux에서 워크스페이스를 빌드하려면 WebKitGTK(`libwebkit2gtk-4.1-dev`, `.github/workflows/ci.yml` 참고)가 필요합니다.

기여하면 기여물이 MIT OR Apache-2.0 이중 라이선스로 제공되는 데 동의한 것으로 봅니다.
