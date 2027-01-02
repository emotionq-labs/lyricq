# <img src="assets/logo.png" alt="LyricQ" width="360" />

[English](README.md) · **한국어**

오픈 소스 가사 타임라인 추출기입니다. 음원과 가사를 넣으면 가사 줄·단어·음절(한국어·일본어)마다 부르는 시각을 찾아
**LRC, Enhanced LRC, SRT, WebVTT, JSON, CSV**로 내보냅니다. macOS · Windows · Linux에서 오프라인으로 동작합니다.

- **받아쓰기가 아니라 강제 정렬**: 가사는 사용자가 주고 LyricQ는 시각만 찾습니다. 인식 오류가 있어도 가사가 틀리게
  나오지 않고, 그 부분의 시각 정확도만 조금 떨어집니다.
- **다국어**: 한국어, 영어, 일본어, 중국어 등 Whisper가 아는 언어와, 여러 언어가 섞인 곡을 지원합니다.
- **CLI와 데스크톱 편집기**: 일괄 처리와 스크립트에는 CLI, 정렬한 뒤 들으면서 줄을 고칠 때는 GUI 편집기. 둘 다 `lyricq-core`를 공유합니다.

> 상태: `0.3.0`. 줄은 목소리가 나는 순간에 시작합니다. 11곡의 정답지와 비교하면 `accurate`에서 줄 시작의
> 85%가 0.3초 안, 98%가 1초 안입니다(다른 수치는 [docs/HISTORY.ko.md](docs/HISTORY.ko.md)). 자막을 조금 먼저 띄우려면
> `--offset -200`을 쓰세요.

## 설치

[최신 릴리스](https://github.com/emotionq-labs/lyricq/releases/latest)에서 내려받습니다. 앱에는 `lyricq` 명령이 들어 있어 앱에서 바로
설치할 수 있습니다.

| | 앱 | 명령만 |
|---|---|---|
| macOS 11 이상 (Apple silicon, Intel) | `…-universal-apple-darwin.dmg` | `…-apple-darwin.tar.gz` |
| Windows (64비트) | `…-setup.exe` 또는 `.msi` | `…-windows-msvc.zip` |
| Linux (64비트) | `.AppImage` 또는 `.deb` | `…-linux-gnu.tar.gz` |

- 아직 Apple·Microsoft 인증서로 서명하지 않았습니다. macOS: 앱을 한 번 연 뒤 *시스템 설정 → 개인정보 보호 및 보안 → 그래도 열기*로
  허용합니다. Windows: *추가 정보 → 실행*.
- Windows와 Linux에서는 AVX2를 지원하는 프로세서(2013년 이후 대부분)가 필요합니다. 더 오래된 프로세서에서는 소스에서 빌드하세요.

### 소스에서 빌드

Rust stable, CMake, C/C++ 툴체인이 필요합니다(whisper.cpp 빌드용).

```bash
cargo install --path crates/lyricq-cli                    # CPU만
cargo install --path crates/lyricq-cli --features metal   # macOS: Apple GPU 지원 추가
```

`--gpu`를 주지 않으면 항상 CPU로 실행합니다(`--gpu`는 GPU 지원을 넣어 빌드한 경우에만 동작).

## 데스크톱 편집기 (GUI)

<img src="assets/app-icon.png" alt="LyricQ 앱 아이콘" width="96" align="right" />

```bash
cargo run --release -p lyricq-gui --features metal   # macOS GPU 사용. 다른 OS에서는 --features metal 빼기
```

곡을 끌어다 놓으면(같은 이름의 가사 파일은 자동으로 찾음) 또는 타임라인 `.json`을 열고 *Fast*나 *Accurate*를 골라 *Align*을
누릅니다. 첫 실행 때 모델을 내려받습니다. 그다음 들으면서 타임라인을 고칩니다.

| 키 / 동작 | 효과 |
|---|---|
| Space | 재생 / 일시정지 |
| Enter | 탭: 선택한 줄이 재생 위치에서 시작하고 다음 줄이 선택됨 |
| `]` | 선택한 줄이 재생 위치에서 끝남 |
| ← / → (Shift) | 선택한 줄의 시작을 50 ms(10 ms)씩 이동. Alt는 줄 전체를 이동 |
| ⌘← / ⌘→ (Ctrl+← / Ctrl+→) | 선택한 줄의 끝을 50 ms씩 이동. Shift를 함께 누르면 10 ms |
| ↑ / ↓ | 이전 / 다음 줄 선택 |
| 전체 보기(파형 위의 띠)를 클릭하거나 드래그 | 재생 위치와 파형에 보이는 구간을 이동. 재생 중이었으면 놓은 위치에서 이어짐 |
| 파형에서 줄 경계 드래그 | 시작이나 끝을 이동. 가까워지면 앞 줄의 끝이나 뒤 줄의 시작에 붙음. 일시정지 중에는 재생 위치에도 붙으며, 단어도 마찬가지 |
| ⌘Z / ⇧⌘Z (Ctrl+Z / Ctrl+Y) | 실행 취소 / 다시 실행 |
| W | 단어 모드 켜기 / 끄기: Enter, `]`, 방향키, 드래그가 줄 대신 선택한 단어에 적용됨 |
| `,` / `.` | 단어 모드: 이전 / 다음 단어 |
| ⌘S (Ctrl+S) | 타임라인 JSON 저장 |

신뢰도 0.6 미만인 줄은 고치기 전까지 형광펜으로 표시되고, 곡 제목 옆 버튼을 누르면 다음 확인할 줄로 이동합니다. 줄을 옮기면 단어·음절도 함께 따라갑니다. 줄 순서는 유지되어,
줄을 옮기면 단어도 함께 움직이므로 줄을 먼저 맞추고 단어를 고치세요. 첫·마지막 단어를 옮기면 줄의 시작·끝도 따라옵니다.
이웃 줄을 넘어가게 옮기면 그 줄을 밀어냅니다. *Export*는 원하는 포맷(CSV 프레임 열 포함)을 음원 옆 `lyrics/`에 쓰고,
*Overwrite existing files*를 켜지 않으면 기존 파일을 덮어쓰지 않습니다.

### 앱에서 명령줄 도구 설치

앱의 *Settings → Command line tool*에서 앱에 들어 있는 `lyricq` 명령을 관리자 권한 없이 설치합니다. 위치는 macOS·Linux가
`~/.local/bin`, Windows가 `%LOCALAPPDATA%\Programs\LyricQ\bin`입니다. 그 폴더가 `PATH`에 없으면 추가할 내용을 보여 주며, 셸
설정을 직접 고치지는 않습니다. 앱을 업데이트하면 버튼이 *Update*로 바뀌고, *Remove*로 다시 지울 수 있습니다. 다른 곳(Homebrew,
cargo)에서 설치한 `lyricq`는 지우지 않으며, 확인을 받은 뒤에만 바꿉니다. `scripts/bundle_gui.py`로 만든 앱에는 명령이 들어 있고,
`cargo run`으로 실행할 때는 `cargo build --release -p lyricq-cli`를 한 번 해 두면 됩니다.

### 앱 업데이트

설치한 앱은 시작할 때 GitHub에 새 릴리스가 있는지 확인하고, 있으면 맨 위에 알려 줍니다. *Update and restart*를 누르기 전에는
아무것도 내려받지 않으며, 서명이 올바른 파일만 설치합니다. *Settings → Updates*에서 자동 확인을 끄거나 직접 확인할 수 있습니다.
`lyricq` 명령은 따로 업데이트되며, 해당 칸의 버튼을 사용합니다.

## 빠른 시작

```bash
lyricq models download small mdx-vocals omniasr-ctc  # 처음 한 번: 587 MB, SHA-256 검증
lyricq align song.wav --lyrics song.txt            # → lyrics/song.lrc
lyricq align song.wav -l song.txt --level word -f lrc,elrc,srt,json
lyricq batch ./album -f lrc,csv                    # 01-intro.wav ↔ 01-intro.txt, ...
lyricq convert lyrics/song.json -f vtt,csv --frames
```

`align`·`batch`에 `--download`를 붙이면 없는 모델을 자동으로 받습니다. 가장 정확한 결과는 `--preset accurate`
(`large-v3-turbo`, 574 MB)로 얻을 수 있습니다. 두 프리셋 모두 정밀한 시각을 위해 모델 두 개를 더 씁니다.
`mdx-vocals`(30 MB)는 목소리를 분리하고 `omniasr-ctc`(367 MB)는 그 안에서 가사의 위치를 찾습니다. 둘이 없어도 `fast`는
동작하지만 시각이 덜 정밀합니다.

## 명령

| 명령 | 하는 일 |
|---|---|
| `align <AUDIO> -l <LYRICS>` | 한 곡 정렬 |
| `batch <DIR>` | 폴더 안의 모든 음원을 같은 이름의 가사 파일과 정렬(`.txt` 우선, 그다음 `.md`, `.lrc`) |
| `convert <JSON> -f <FORMATS>` | 저장된 JSON 타임라인을 다른 포맷으로 다시 출력(`--level`, `--offset` 선택) |
| `models list \| download \| remove \| path` | 인식·분리·정렬 모델 관리 |

### 주요 옵션 (`align`, `batch`)

| 옵션 | 기본값 | 설명 |
|---|---|---|
| `--lang` | `auto` | 가사 언어(`ko`, `en`, `ja`, …). `auto`는 가사의 문자 체계로 추정하고, 추정이 안 되면 Whisper가 감지 |
| `--level` | `line` | `line`, `word`, `syllable`(한국어 음절, 일본어 모라) |
| `-f, --format` | `lrc` | 쉼표로 구분: `lrc,elrc,srt,vtt,json,csv` |
| `-o, --out` | 음원 옆 `lyrics/` | 출력 폴더. 원본 파일은 절대 바꾸지 않음 |
| `--preset` | `fast` | `fast` = 믹스를 듣는 `small` 모델, `accurate` = 분리한 보컬을 듣는 `large-v3-turbo`. 줄 위치는 둘 다 분리한 보컬로 맞춤 |
| `--model` | — | `lyricq models list`의 인식 모델 직접 지정(`--preset`보다 우선) |
| `--separate` / `--no-separate` | 프리셋에 따름 | `--separate`: `fast`도 분리한 보컬로 인식. `--no-separate`: 분리하지 않음(빠르지만 시각이 덜 정밀함) |
| `--parts` | 끔 | 가수 표기와 백킹 보컬 유지(아래 참고) |
| `--frames` / `--fps` | 끔 / `30` | CSV에 `start_frame,end_frame`(`MM:SS.FF`) 추가 |
| `--offset` | `0` | 전체 시각 이동(ms, 음수 = 앞으로) |
| `--fail-under` | — | 평균 신뢰도가 이 값보다 낮으면 종료 코드 5 (CI용) |
| `--review-below` | `0.6` | 신뢰도가 이 값보다 낮은 줄을 확인 대상으로 표시 |
| `--gpu` | 끔 | GPU 지원 빌드에서 GPU(macOS는 Metal) 사용. 기본은 CPU |
| `--json` | 끔 | 결과 요약을 stdout에 JSON으로 |

## 가사 입력

- **`.txt`**: 한 줄에 가사 한 줄, 빈 줄은 새 절. 혼자 한 줄을 차지하는 섹션 표기(`[Verse]`, `[Chorus]`)와 줄 끝의
  반복 표기(`(x2)`, `×3`)는 정렬하지 않습니다. 혼자 한 줄을 차지하는 괄호 지시문(`(Duet)`, `(잔잔한 피아노)`)과 섹션 뒤의
  괄호(`[Chorus] (Duet)`)도 뺍니다. 한 줄짜리 지시문은 실행 뒤에 무엇을 뺐는지 알려 줍니다. `(ooh yeah)`처럼 부르는 괄호는 남깁니다. lyricq가 알아보지
  못한 지시문도 남으니 파일에서 지우세요.
- **`.lrc`**: 기존 타임스탬프와 Enhanced LRC 단어 태그는 버리고 텍스트를 다시 정렬합니다. `[ti:] [ar:] [al:]`은 유지합니다.
- **`.md`**: 제목은 섹션 표기로 처리하고, 목록 기호·강조·인라인 코드 표시는 지웁니다. 코드 블록·표·HTML·이미지는
  무시하고, 링크는 표시 텍스트만 씁니다. YAML front matter의 `title`/`artist`/`album`은 LRC 태그가 됩니다.
- UTF-8(BOM 있음/없음)과 BOM이 있는 UTF-16을 읽습니다.

**듀엣과 코러스.** 기본은 가사만 출력합니다. 줄 앞의 대괄호 가수 표기(`[F]`, `[M]`, `[D]`)는 지우고, 괄호 안 텍스트는
쓰인 그대로 그 줄에 남깁니다. `--parts`를 켜면 가수 표기(`이름:` 접두어 포함)를 유지해 LRC에는 `F: ` 접두어, VTT에는
`<v F>`, CSV에는 `singer` 열로 출력하고, 괄호 안 백킹 보컬은 따로 보관하며 단어 정렬하지 않습니다.

## 출력 포맷

| 포맷 | 파일 | 내용 |
|---|---|---|
| `json` | `<stem>.json` | 정식 포맷: 줄 → 단어 → 음절, ms 단위 시각, 신뢰도, 메타데이터. `convert`가 다시 읽음 |
| `lrc` | `<stem>.lrc` | 줄마다 `[mm:ss.xx]` |
| `elrc` | `<stem>.enhanced.lrc` | Enhanced LRC(A2), 단어·음절마다 `<mm:ss.xx>` 태그 |
| `srt` | `<stem>.srt` | 줄마다 자막 하나 |
| `vtt` | `<stem>.vtt` | WebVTT, `word` 수준이면 `<hh:mm:ss.mmm>` 단어 타이밍 |
| `csv` | `<stem>.csv` | `start_time,end_time,lyrics`(`HH:MM:SS.mmm`). `--frames`로 `start_frame,end_frame`을 `MM:SS.FF`로 추가(분, 초, 그 초 안의 프레임 = `floor(밀리초 × fps / 1000)`. 프레임은 2자리, 100fps 초과면 3자리). `--level` 단위로 한 행. BOM 포함 UTF-8 |

```csv
start_time,end_time,start_frame,end_frame,lyrics
00:00:12.340,00:00:15.020,00:12.10,00:15.00,너를 처음 만난 날
```

## 모델

모델은 처음 쓸 때 내려받고(바이너리에 넣지 않음) SHA-256으로 검증합니다. OS 데이터 폴더에 저장되며
(`lyricq models path`, `LYRICQ_MODEL_DIR`로 변경), 오프라인 환경에서는 모델 파일을 그 폴더에 직접 복사하면 됩니다.
모델 라이선스: [MODELS.ko.md](MODELS.ko.md).

## 종료 코드

`0` 성공 · `1` 오류 · `2` 잘못된 인자 · `3` 모델 없음 · `4` 일부 곡 실패(`batch`) · `5` 평균 신뢰도가 `--fail-under` 미만

## 동작 방식

디코딩 → 보컬 분리(KUIELab MDX-Net, ONNX, tract로 순수 Rust 실행, `fast`의 인식은 믹스 그대로) → 16 kHz mono →
가사를 프롬프트로 준 Whisper(whisper.cpp) 인식과 DTW 토큰 타임스탬프 → 정규화한 인식 결과와
정규화한 가사(한글은 자모로 분해, 가타카나는 히라가나로)를 글자 단위로 semi-global 정렬 → 동떨어진 매칭 제거와,
매칭이 안 된 줄만 다시 인식하는 두 번째 패스 → 소리가 있는 구간 안에서 보간 → 보컬 트랙에 가사를 강제
정렬(Omnilingual ASR CTC, ONNX, 역시 tract로 실행), 보컬 트랙에서 목소리가 시작하고 멈추는 곳으로 줄의 시작과 끝을 옮김 → JSON → 다른 포맷.
자세한 내용과 실측 결과: [docs/HISTORY.ko.md](docs/HISTORY.ko.md).

## 기여와 라이선스

[CONTRIBUTING.ko.md](CONTRIBUTING.ko.md)를 참고하세요. [MIT](LICENSE-MIT) 또는 [Apache-2.0](LICENSE-APACHE) 이중 라이선스입니다.
LyricQ는 내 컴퓨터의 파일만 처리하고, 모델 다운로드 외에는 어떤 데이터도 외부로 보내지 않습니다.
