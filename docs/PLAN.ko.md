# LyricQ 기획서 — 음원 가사 타임라인 추출기

[English](PLAN.md) · **한국어**

**2026-12-19** 작성 · 상태: 초안(주요 결정 확정, §13)

> 음원과 가사 텍스트를 넣으면 가사 줄·단어·음절마다 시작/끝 시각을 찾아 LRC·SRT·VTT·JSON·CSV로 내보내는
> 오픈 소스 도구입니다. CLI와 GUI를 함께 제공하며, 형제 프로젝트 [MasterQ](https://github.com/emotionq-labs/masterq)와
> 같은 구조(Rust core · CLI · Tauri GUI)와 운영 관례를 따릅니다.

---

## 1. 개요

### 문제
- 스트리밍 서비스·노래방·영상 자막에 쓰는 **싱크 가사(LRC 등)를 손으로 맞추면 곡당 30분 넘게** 걸리고, 단어 단위
  karaoke 싱크는 몇 배 더 걸립니다.
- 기존 자동 정렬 도구는 대부분 Python 연구 코드(설치가 어렵고 GPU 의존)이거나 유료 클라우드 서비스입니다.
  **오프라인에서 돌고, 설치가 쉽고, 한국어·일본어까지 다루는 무료 도구**는 드뭅니다.
- 음원 유통 시 싱크 가사 메타데이터를 요구하는 플랫폼이 늘고 있어 인디 뮤지션의 반복 작업이 늘었습니다.

### 목표
1. 가사 텍스트 + 음원만으로 **줄 단위는 수정 없이 바로 쓸 수 있는 수준**, 단어·음절 단위는 GUI에서 몇 군데만 고치면
   되는 수준의 타임라인을 만든다.
2. 단일 바이너리 / 설치 파일 하나로 macOS · Windows · Linux에서 **오프라인** 동작한다.
3. CLI(자동화·배치)와 GUI(확인·보정)가 **같은 core**를 공유한다.

### 대상 사용자
| 사용자 | 주로 쓰는 것 |
|---|---|
| 인디 뮤지션 · 레이블 | 앨범 단위 배치 → 유통사 제출용 LRC |
| 노래방 · 가사 영상 제작자 | 단어/음절 단위 Enhanced LRC, SRT/VTT |
| 영상 편집자 · 자막 제작자 | SRT / VTT |
| 개발자 · 연구자 | JSON / CSV, `lyricq-core` 라이브러리 |

## 2. 범위

### 포함
- 사용자가 제공한 가사와 음원의 **강제 정렬(forced alignment)**
- 정렬 수준: 줄(line) · 단어(word) · 음절(syllable, 한국어·일본어)
- 보컬 분리를 통한 정확도 향상(끌 수 있음)
- 앨범 폴더 배치 처리
- GUI에서 파형을 보며 수동 보정 · 탭 싱크
- 출력: LRC, Enhanced LRC, SRT, VTT, JSON, CSV 및 포맷 간 변환

### 제외 (Non-goals)
- 가사 받아쓰기(전사) — 가사는 항상 사용자가 제공한다
- 가사 검색 · 다운로드 · 크롤링
- 클라우드 서비스 · 계정 · 원격 업로드
- 가사 영상 렌더링 (출력한 SRT/VTT를 다른 도구에서 사용)
- 음원 자체의 수정 (원본 파일은 절대 바꾸지 않음)

## 3. 사용 시나리오

**① 한 곡 → LRC (CLI)**
```bash
lyricq align song.wav --lyrics song.txt -f lrc
# → lyrics/song.lrc
```

**② 앨범 배치 (CLI)**
```bash
lyricq batch ./album -f lrc,srt,json --level word
# 01-intro.wav ↔ 01-intro.txt 처럼 같은 파일명(확장자 제외)을 짝지음
# → ./album/lyrics/01-intro.lrc ... + 곡별 신뢰도 요약 표
```

**③ GUI 보정**
1. 음원과 가사 파일을 드래그 앤 드롭 (또는 가사를 직접 붙여넣기)
2. *자동 정렬* → 진행 표시줄 (분리 → 정렬)
3. 편집기에서 재생하며 하이라이트를 확인, 신뢰도가 낮게 표시된 줄의 경계를 파형 위에서 드래그로 수정
4. *내보내기* → 원하는 포맷 선택

## 4. 기능 요구사항

### 4.1 입력
- 오디오: WAV · FLAC · MP3 · M4A(AAC/ALAC) · OGG(Vorbis/Opus). 디코딩은 `symphonia` (순수 Rust, MPL-2.0 — 호환성 검증 필요)
- 가사: UTF-8 `.txt` (UTF-8 BOM, UTF-16 자동 감지)
  - 한 줄 = 가사 한 줄, 빈 줄 = 절(stanza) 구분
  - `[Verse]`, `[Chorus]`, `(x2)` 같은 섹션·반복 표기는 정렬 대상에서 제외하고 출력 메타데이터로만 유지
  - 이미 타임스탬프가 있는 `.lrc`를 입력하면 텍스트만 쓰고 다시 정렬 (재싱크)
- 가사: Markdown `.md` — 가사를 노트·위키에 정리해 두는 경우를 위해 지원
  - `#`~`######` 제목은 섹션 태그(`[Verse]`와 같은 취급), 빈 줄은 절 구분
  - 목록 기호(`-`, `*`, `1.`), 강조(`**`, `_`), 인라인 코드 표시는 지우고 글자만 사용
  - YAML front matter(`title`, `artist`, `album`)가 있으면 LRC의 `[ti:] [ar:] [al:]` 태그로 사용
  - 코드 블록·표·HTML·링크 대상 URL은 가사로 보지 않음 (링크는 표시 텍스트만 사용)
- 언어: `--lang auto`(기본, 가사 텍스트의 문자 체계 + 모델 언어 감지) 또는 `ko` · `en` · `ja` · `zh` · `es` · `fr` · `de` 등.
  한 곡 안의 혼용(한국어 + 영어 후렴)은 줄 단위로 문자 체계를 판별해 처리

### 4.2 정렬 수준
| 수준 | 단위 | 비고 |
|---|---|---|
| `line` | 가사 한 줄 | 기본값 |
| `word` | 공백 단위 단어 (일본어·중국어는 형태소 분석 단위) | |
| `syllable` | 한국어 음절(글자), 일본어 모라(가나) | 단어 구간을 음향 특징으로 다시 나눔. 그 외 언어는 `word`와 같음 |

### 4.3 출력
- **정식 포맷은 JSON**이며 나머지는 모두 JSON에서 변환합니다 (`lyricq convert`로 언제든 다시 변환 가능).

| 포맷 | 확장자 | 내용 |
|---|---|---|
| `json` | `.json` | 줄 → 단어 → 음절 계층, 시작/끝(ms), 신뢰도(0–1), 메타데이터(언어, 모델, 버전) |
| `lrc` | `.lrc` | `[mm:ss.xx]` 줄 타임스탬프, `[ti:] [ar:] [al:] [length:]` 태그 |
| `elrc` | `.lrc` | Enhanced LRC(A2) — 줄 안에 `<mm:ss.xx>` 단어 태그 |
| `srt` | `.srt` | 줄 단위 자막 |
| `vtt` | `.vtt` | WebVTT, `word` 이상이면 `<00:00:01.000>` 단어 타이밍 태그 |
| `csv` | `.csv` | 기본 `start_time,end_time,lyrics`, 옵션으로 프레임 열 (아래 참고) |

JSON 예시:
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

CSV 출력:
- **기본 열은 `start_time,end_time,lyrics` 세 개**입니다. 스프레드시트나 영상 편집 툴에 바로 붙여 넣기 위한 최소 구성입니다
  - 시각 형식은 `HH:MM:SS.mmm` (예: `00:00:12.340`)
  - 행 단위는 `--level`을 따름: `line`이면 한 줄당 한 행, `word`·`syllable`이면 단어·음절당 한 행
  - UTF-8(BOM 포함, Excel에서 한글이 깨지지 않도록), RFC 4180 따옴표 규칙(쉼표·따옴표가 들어간 가사 처리)
- **`--frames` 옵션**을 켜면 `start_frame,end_frame` 열을 `end_time` 뒤에 추가합니다
  - 기준 프레임레이트는 **30 fps**, `--fps <N>`으로 바꿀 수 있음 (예: `24`, `25`, `60`)
  - 계산: `start_frame = floor(start_time × fps)`, `end_frame = floor(end_time × fps)`, 0번 프레임 = 0초.
    드롭 프레임 타임코드(29.97)는 v1에서 지원하지 않음
- `--parts`를 켜면 맨 끝에 `singer` 열이 붙습니다 (§4.4)
- 신뢰도·줄 번호 같은 분석용 값이 필요하면 JSON을 씁니다

```csv
start_time,end_time,lyrics
00:00:12.340,00:00:15.020,너를 처음 만난 날
```
```csv
start_time,end_time,start_frame,end_frame,lyrics
00:00:12.340,00:00:15.020,370,450,너를 처음 만난 날
```

### 4.4 듀엣 · 코러스 표기 (옵션)
- **기본은 가사만** 출력합니다. 줄 앞의 `[F]`, `[M]`, `[D]` 같은 대괄호 가수 표기는 부르는 가사가 아니므로 정렬과 출력에서
  빼고, 괄호 `( … )` 안의 코러스·백킹 보컬은 쓰인 그대로 그 줄의 가사로 둡니다
- **`--parts` 옵션**(GUI는 *가수·코러스 표기* 체크박스)을 켜면:
  - **가수 표기:** `[F]`, `[M]`, `[D]`(함께)와 `이름:` 접두어를 인식해 JSON `singer` 필드에 보존하고, LRC/ELRC에는
    `F: ` 같은 접두어, VTT에는 `<v F>` 화자 태그, CSV에는 `singer` 열로 출력 (`이름:` 접두어는 가사 속 콜론과
    헷갈릴 수 있어 이 옵션을 켰을 때만 인식)
  - **백킹 보컬:** 괄호 안 가사를 `backing`으로 표시하고 단어 정렬에서 빼며, 앞 줄의 시간 범위를 물려받아 같은 줄에
    붙임 (메인 보컬 정렬이 흔들리지 않게 하기 위함)
- **겹치는 두 줄 동시 정렬**(서로 다른 가수가 동시에 부르는 부분)은 옵션과 관계없이 v1에서 하지 않음. 먼저 시작하는
  줄에 맞추고 GUI에서 고치게 함. 화자별 트랙 분리 정렬은 v1 이후 ROADMAP 항목
- 이유: 대부분의 소비처(LRC 플레이어, 유통사 제출용)는 가사 텍스트만 원하고 한 번에 한 줄만 표시함. 겹침 정렬은
  보컬을 가수별로 다시 분리해야 해서 비용 대비 효과가 낮음

### 4.5 품질 보조
- 줄마다 **신뢰도 점수**를 계산하고 임계값(기본 0.6) 미만은 CLI 요약·GUI에서 강조
- 후처리: 시각이 단조 증가하도록 보정, 최소 길이(단어 80 ms), 겹침 제거, 줄 끝은 다음 줄 시작 또는 무음 시작에 맞춤
- 전역 오프셋 `--offset <ms>` (플레이어 지연 보정용)

## 5. 기술 설계

### 5.1 구조 (Cargo workspace, MasterQ와 동일)
```
lyricq/
├─ crates/
│  ├─ lyricq-core/   # 오디오 로딩, 보컬 분리, VAD, 정렬, 후처리, 포맷 입출력, 모델 관리
│  ├─ lyricq-cli/    # clap 기반 CLI
│  └─ lyricq-gui/    # Tauri 2, 프론트엔드는 MasterQ처럼 바닐라 HTML/CSS/JS (ui/)
├─ assets/              # 앱·README가 쓰는 공용 이미지
├─ docs/                # 개발 문서(기획서·로드맵·히스토리) — 릴리스 제외
├─ .gitattributes       # docs/ export-ignore
└─ .github/workflows/
```
- `lyricq-core`는 crates.io에 라이브러리로도 공개 (다른 앱에서 정렬 엔진만 쓸 수 있도록)
- 진행률은 core가 콜백(`ProgressSink`)으로 보내고 CLI는 진행 표시줄, GUI는 Tauri 이벤트로 받음

### 5.2 처리 파이프라인
```
디코딩(symphonia) → 16 kHz mono 리샘플(rubato)
   → [보컬 분리] ONNX (ort) — 기본 켬, --no-separate로 끔
   → VAD — 노래가 없는 구간(전주·간주·후주) 찾기
   → 가사 정규화 · 토큰화 (언어별)
   → 정렬 백엔드 (Aligner trait)
   → 후처리 · 신뢰도 계산
   → JSON → 요청한 포맷으로 출력
```
- **보컬 분리:** 반주가 정렬 오류의 가장 큰 원인이므로 기본으로 켭니다. **기본 추천은 UVR MDX-Net 보컬 모델(ONNX)**
  입니다 — 이미 ONNX로 배포되어 `ort`로 바로 돌릴 수 있고, 모델 하나가 수십 MB 수준으로 가벼우며 CPU에서도 빠릅니다.
  정렬에는 "들리는 보컬"이면 충분해서 분리 음질의 차이가 정렬 정확도 차이로 크게 이어지지 않습니다.
  HTDemucs는 더 깨끗하지만 무겁고 ONNX 변환(STFT 연산)이 까다로워 v1 이후 `--separator htdemucs` 선택지로 미룹니다.
  M0에서 MDX 계열 보컬 모델 2–3개를 비교해 하나로 고르고, 원 저장소 라이선스 확인을 기본값 채택의 조건으로 둡니다.
- **VAD:** 분리된 보컬의 에너지 기반 + 모델 기반(Silero VAD ONNX, MIT — 검증 필요) 중 M0에서 선택. 정렬 탐색 범위를
  노래 구간으로 좁혀 반복 후렴이 엉뚱한 곳에 붙는 문제를 줄입니다.

### 5.3 정렬 백엔드
`Aligner` trait로 추상화해 교체 가능하게 합니다.

**v1 `whisper` (기본)** — 인식 + 텍스트 정렬
1. `whisper-rs`(whisper.cpp 바인딩, MIT)로 보컬 트랙을 인식하면서 DTW 토큰 타임스탬프(`t_dtw`)를 얻음.
   사용자 가사를 initial prompt로 넣어 인식 결과를 가사 쪽으로 유도
2. 인식 결과와 사용자 가사를 **정규화된 표기**로 바꿔 Needleman–Wunsch(전역 정렬)로 짝지음
   - 한국어: 한글 자모 분해 (발음이 비슷한 받침 오인식에 강함)
   - 일본어: `lindera`(MIT, 형태소 분석)로 읽기(가나) 변환
   - 중국어: 병음 변환 (crate 선정은 M2)
   - 그 외: 소문자화, 문장부호 제거, 유니코드 정규화(NFKC)
3. 짝지은 단어는 인식 시각을 그대로 쓰고, 짝이 없는 단어는 앞뒤 기준점 사이를 글자 수 비율로 보간
4. 한국어·일본어 `syllable`은 단어 구간 안에서 에너지·피치 변화 지점을 찾아 나눔 (실패하면 균등 분할)

> whisper.cpp의 DTW 토큰 타임스탬프는 upstream에서 **실험적 기능**으로 표시되어 있습니다. M0에서 실제 노래로 정확도를
> 재고, 기대에 못 미치면 v2를 앞당깁니다.

**v2 `ctc` (정밀 모드)** — 진짜 강제 정렬
- 언어별 wav2vec2 계열 CTC 음향 모델을 ONNX로 실행하고, 가사 토큰 열에 대해 Viterbi 강제 정렬
- 인식 오류에 영향을 받지 않아 단어·음절 경계가 더 정확함
- 모델 라이선스가 관건: Meta MMS 정렬 모델은 **CC-BY-NC 4.0이라 기본값에서 제외**하고, Apache-2.0/MIT로 공개된
  언어별 모델만 기본 목록에 올림

### 5.4 모델 관리
- 모델은 바이너리에 넣지 않고 **처음 쓸 때 내려받음** (`lyricq models download <name>`)
- 모델 목록(`models.toml`)에 URL · 크기 · SHA-256 · 라이선스를 적고, 받은 뒤 해시를 검증
- 캐시: OS 표준 경로(`dirs` crate), `LYRICQ_MODEL_DIR`로 변경 가능. `lyricq models list`가 경로·용량·라이선스를 표시
- whisper 모델 크기 `tiny / base / small / medium / large-v3(-turbo)`. 프리셋 두 개로 단순화:
  - **`fast`(기본) = `small`** (양자화 시 약 200 MB) — 가사가 정답으로 주어지고 텍스트 정렬이 인식 오류를 흡수하므로
    큰 모델이 꼭 필요하지 않음. 첫 다운로드가 작아 첫 경험이 좋음
  - **`accurate` = `large-v3-turbo`** (양자화 시 약 600 MB–1 GB) — 한국어·일본어처럼 작은 모델이 약한 언어, 신뢰도가
    낮게 나온 곡의 재시도용. `medium`보다 빠르면서 정확해 `medium`은 프리셋에 넣지 않음
  - 두 모델 모두 whisper.cpp에 DTW alignment-head 프리셋(`WHISPER_AHEADS_SMALL`, `WHISPER_AHEADS_LARGE_V3_TURBO`)이
    있어 단어 타임스탬프를 바로 쓸 수 있음
  - 신뢰도가 임계값 아래인 줄이 많으면 CLI·GUI가 `accurate`로 다시 돌리기를 제안. M0 실측 결과로 기본값 재확인
- 오프라인 환경: 모델 파일을 직접 복사해 넣을 수 있게 파일명 규칙을 문서화

### 5.5 가속
- 기본은 CPU(멀티스레드). whisper.cpp의 Metal(macOS), CUDA/Vulkan과 ONNX Runtime의 CoreML/CUDA execution provider는
  **Cargo feature**로 제공
- 릴리스 바이너리: macOS는 Metal 켬, Windows·Linux는 CPU 기본 + GPU 빌드는 M4 이후 검토

### 5.6 라이선스 원칙
- 코드: `MIT OR Apache-2.0` (MasterQ와 동일)
- 기본 빌드의 의존성은 이와 호환되어야 함. 비호환 의존성은 MasterQ의 `mp3` feature처럼 opt-in으로 분리
- **모델 가중치도 상업 이용이 가능한 라이선스만 기본값**으로 둠. 비상업 모델은 사용자가 명시적으로 고르고 라이선스를
  확인하는 절차를 거침
- 기본 후보 라이선스 현황 (검증 필요 표시는 원 저장소의 라이선스 파일로 확정해야 함)

| 구성 요소 | 라이선스 | 상태 |
|---|---|---|
| whisper.cpp / `whisper-rs` | MIT | 확인 |
| Whisper 모델 가중치 (OpenAI) | MIT | 확인 |
| UVR MDX-Net ONNX 가중치 | MIT (미러 기준) | 검증 필요 — 원 저장소 `TRvlvr/model_repo` |
| HTDemucs | MIT | 검증 필요 |
| Meta MMS forced-alignment 모델 | CC-BY-NC 4.0 | 기본값 제외 |
| `symphonia` | MPL-2.0 | 호환성 검증 필요 |
| ONNX Runtime / `ort` | MIT / MIT OR Apache-2.0 | 검증 필요 |

## 6. CLI 설계

```
lyricq align <AUDIO> --lyrics <TXT|LRC|MD> [옵션]
lyricq batch <DIR> [옵션]               # 같은 파일명의 오디오·가사 짝을 모두 처리
lyricq convert <JSON> -f <FORMATS>      # 저장된 JSON을 다른 포맷으로
lyricq models list | download <NAME> | remove <NAME>
```

| 옵션 | 기본값 | 설명 |
|---|---|---|
| `--lang <auto\|ko\|en\|ja…>` | `auto` | 가사 언어 |
| `--level <line\|word\|syllable>` | `line` | 정렬 수준 |
| `-f, --format <list>` | `lrc` | `lrc,elrc,srt,vtt,json,csv` 중 쉼표로 여러 개 |
| `-o, --out <DIR>` | `<입력 폴더>/lyrics/` | 출력 폴더 |
| `--backend <whisper\|ctc>` | `whisper` | 정렬 백엔드 |
| `--preset <fast\|accurate>` | `fast` | `small` / `large-v3-turbo` 프리셋 |
| `--model <NAME>` | — | whisper 모델 직접 지정 (프리셋보다 우선) |
| `--no-separate` | — | 보컬 분리 끄기 (이미 보컬만 있는 트랙일 때) |
| `--frames` | — | CSV에 `start_frame,end_frame` 열 추가 |
| `--fps <N>` | `30` | `--frames`의 기준 프레임레이트 |
| `--parts` | — | 가수·백킹 보컬 표기를 출력에 포함 (기본은 가사만, §4.4) |
| `--offset <ms>` | `0` | 전역 오프셋 |
| `--overwrite` | — | 같은 이름의 출력 파일 덮어쓰기 |
| `--json` | — | 결과 요약을 stdout에 JSON으로 (스크립트용) |
| `-q / -v` | — | 출력 줄이기 / 자세히 |

- 원본 오디오·가사는 절대 수정하지 않음. 출력은 기본 `lyrics/` 폴더 (MasterQ의 `mastered/` 관례)
- `--help`와 실행 메시지는 영어
- 종료 코드: `0` 성공 · `1` 일반 오류 · `2` 잘못된 인자 · `3` 모델 없음(다운로드 안내) · `4` 일부 곡 실패(배치) ·
  `5` 신뢰도 임계값 미달 (`--fail-under <0–1>` 지정 시, CI용)

## 7. GUI 설계

Tauri 2 데스크톱 앱. 화면은 하나의 작업 흐름으로 구성합니다.

1. **불러오기** — 오디오·가사 드래그 앤 드롭, 가사 직접 입력/붙여넣기, 언어·수준·모델 선택
2. **정렬** — 단계별 진행(분리 → VAD → 정렬), 취소 가능. 첫 실행이면 모델 다운로드 안내와 진행률
3. **편집기**
   - 위: 파형(분리된 보컬 / 원곡 전환) + 줄·단어 구간 블록
   - 아래: 가사 목록. 재생 중 현재 줄·단어 karaoke 하이라이트, 클릭하면 그 지점으로 이동
   - 구간 경계 드래그, 줄 단위 앞뒤 이동(키보드 `[` `]`), 전체 오프셋 슬라이더
   - **탭 싱크 모드**: 재생하면서 스페이스바를 눌러 줄 시작을 직접 찍기 (자동 결과가 나쁜 곡의 대안)
   - 신뢰도 낮은 줄 노란색 강조, *다음 의심 줄로 이동* 버튼
   - 재생 속도 0.5×–1.0×, undo/redo, 작업 파일(JSON) 저장 후 이어서 편집
4. **내보내기** — 포맷 여러 개 선택, 미리보기, 저장 위치. CSV를 고르면 *프레임 열 추가* 체크박스와 fps 입력(기본 30)
- 기타: 라이트/다크 테마(MasterQ `theme.js` 재사용), 영어/한국어 UI, GUI에서 CLI 설치(MasterQ R13과 동일 방식)
- 품질 선택은 *빠르게*(`fast`) / *정확하게*(`accurate`) 두 버튼으로만 노출하고 모델 이름은 고급 설정에 둠
- **MasterQ와는 별도 앱**으로 배포합니다. 코드 공유는 복사가 아니라 관례(문서·CI·릴리스 구조)와 UI 자산(`theme.js`) 수준으로
  하고, 서로의 crate에 의존하지 않습니다

## 8. 품질 목표와 평가

### 지표
- **단어 시작 시각 평균 절대 오차(MAE)**, **허용 범위(±0.3 s) 안 비율** — 줄·단어 수준 각각
- 처리 시간(실시간 대비 배율)

### 데이터셋
- **JamendoLyrics MultiLang** — 영어·프랑스어·독일어·스페인어 80곡, 단어 단위 정답 정렬이 있는 정렬 벤치마크.
  데이터셋 자체의 라이선스와 곡별 라이선스는 **검증 필요** (파생 데이터셋 Jam-ALT는 CC BY 4.0)
- **한국어 · 일본어 자체 테스트셋** — 권리를 확보한 곡(직접 제작한 곡, CC 라이선스 곡)에 정답 타임라인을 직접 만들어
  최소 각 10곡. 저장소에는 권리가 허용하는 것만 넣고, 나머지는 로컬 평가 전용
- CI 회귀 테스트: 짧은(10–20초) CC 클립 몇 개로 정렬 결과가 이전보다 나빠지지 않는지 확인

### 목표 (v1.0, 보컬 분리 켬, `small` 모델 기준 — M0 이후 조정)
| 수준 | 목표 |
|---|---|
| 줄 | ±0.3 s 안 95% 이상 |
| 단어 | MAE 0.2 s 이하, ±0.3 s 안 85% 이상 |
| 한국어 음절 | ±0.3 s 안 75% 이상 (GUI 보정 전제) |

- `lyricq-core`에 평가 하네스(`cargo run -p lyricq-bench`)를 두고 결과를 `docs/BENCHMARK.md`(+`.ko.md`)에 공개

## 9. 성능 목표
- Apple Silicon(M1 이상) CPU, 3분 곡, 분리 포함, `small` 모델: **60초 이내**
- Metal 사용 시 30초 이내
- 메모리 최대 2 GB 이하 (`small` 기준)
- 배치 처리는 곡 단위로 순차 처리하되 모델은 한 번만 로드

## 10. 오픈 소스 운영
- 저장소: `emotionq-labs/lyricq` (2026-12-19 기준 GitHub 저장소 이름과 crates.io의 `lyricq`, `syncq` 모두 사용 가능 확인)
- 문서는 모두 영어 + 한국어. 사용자용 문서(`README`, `CONTRIBUTING`, `CHANGELOG`, `MODELS`)는 repo root에 둠
- **개발 문서는 repo root의 `docs/`에 모음** — 이 기획서(`PLAN`), `ROADMAP`, `HISTORY`, `BENCHMARK` 등
  - `docs/`는 문서 전용이며 **릴리스에 포함하지 않음**: `.gitattributes`의 `docs/ export-ignore`로 GitHub 자동 생성
    소스 압축 파일과 `git archive`에서 빠지고, 바이너리 · 설치 파일 · crate는 `crates/`만으로 빌드하므로 들어가지 않음
  - 그래서 앱이 쓰는 파일(아이콘, 이미지, 모델 목록)은 `docs/`에 두지 않고 `assets/`나 해당 crate 안에 둠
  - 작업을 끝내면 `ROADMAP`에서 지우고 `HISTORY`로 옮기는 것을 같은 PR에서 함 (MasterQ 관례)
- Git flow + SemVer. `main`·`develop` 보호, PR + CI 3종(`cargo fmt --check`, `clippy -D warnings`, `cargo test`)
- 릴리스: MasterQ의 `.github/workflows/release.yml`을 기반으로 macOS(arm64/x64) · Windows · Linux의 CLI 바이너리와
  Tauri 설치 파일 빌드, 릴리스 노트는 영어 + 한국어 changelog 조합
- **코드 서명: 우선 로컬(ad-hoc) 서명** — macOS는 `tauri.conf.json`의 `bundle.macOS.signingIdentity: "-"`로 ad-hoc
  서명만 하고(MasterQ 현재 방식), Windows는 서명하지 않음. README에 Gatekeeper(*그래도 열기* 또는
  `xattr -dr com.apple.quarantine`)와 SmartScreen 우회 안내를 둠. Apple Developer ID 서명·공증과 Windows 코드 서명은
  ROADMAP 항목으로 미룸
- 배포 경로: GitHub Releases → Homebrew tap(formula + cask) → crates.io(`lyricq-core`, `lyricq-cli`) → winget/Scoop
- 이슈 템플릿에 "정렬이 틀린 곡" 제보 양식(언어, 장르, 신뢰도, 잘못된 줄 시각) — 오디오 첨부는 권리 있는 경우만
- 행동 강령, 보안 정책(SECURITY.md), 모델 라이선스 고지 파일(`MODELS.md`)

## 11. 마일스톤

| 단계 | 기간(예상) | 내용 | 완료 기준 |
|---|---|---|---|
| **M0 기술 검증** | 1–2주 | whisper-rs DTW 타임스탬프로 노래 정렬 실측, ONNX 보컬 분리 속도 측정, 한국어·영어·일본어 곡 각 3개 | 줄 단위 ±0.3 s 비율 실측치, 백엔드·분리 모델·기본 whisper 크기 결정, 결과를 `HISTORY`에 기록 |
| **M1 CLI MVP** | 3–4주 | `align`, 줄 단위, LRC/SRT/JSON, 모델 다운로드 | 한 곡을 처음 설치부터 LRC까지 명령 두 개로 |
| **M2 정밀도 · 배치** | 4주 | 단어·음절 수준, ELRC/VTT/CSV, `batch`, `convert`, 보컬 분리, 신뢰도, 벤치마크 하네스 | §8 단어 목표에 근접, JamendoLyrics 결과 공개 |
| **M3 GUI** | 4–6주 | 편집기, 탭 싱크, 내보내기, CLI 설치 | 자동 정렬 + 보정으로 한 곡 5분 안에 완성 |
| **M4 v1.0** | 2주 | 패키징(ad-hoc 서명), 문서, 벤치마크 문서, Homebrew | 3개 OS 설치 파일, 설치 안내 포함 이중 언어 문서 완비 |
| 이후 | — | `ctc` 백엔드, HTDemucs 분리, GPU 빌드, 겹치는 듀엣 파트 정렬, Developer ID 서명·공증, 포맷 확장(TTML) | `ROADMAP`에서 관리 |

## 12. 리스크와 대응

| 리스크 | 영향 | 대응 |
|---|---|---|
| 노래 음성 인식은 말보다 훨씬 부정확함 (비브라토, 늘어지는 모음, 반주) | 정렬 품질 | 보컬 분리 기본 켬, 가사 기반 전역 정렬로 인식 오류 흡수, 신뢰도 표시 + GUI 보정, v2 CTC 백엔드 |
| whisper.cpp DTW 타임스탬프가 실험적 기능 | 단어 정밀도 | M0에서 실측, 부족하면 CTC 백엔드를 앞당김 |
| 반복 후렴이 다른 반복 구간에 붙음 | 줄 순서 오류 | 단조 정렬 제약, VAD 구간 제약, 앞뒤 줄 문맥 |
| 모델 가중치 라이선스 | 배포 · 상업 이용 | 허용 라이선스만 기본값, `MODELS.md`에 고지, 원 저장소 라이선스 확인 전에는 기본 목록에 넣지 않음 |
| 바이너리 · 모델 용량 | 설치 경험 | 모델 분리 다운로드, 작은 모델 기본, 진행률·용량 안내 |
| ONNX Runtime 네이티브 라이브러리 배포 | 빌드 · 패키징 | M0에서 `ort`의 정적/동적 링크 방식을 3개 OS 모두 검증 |
| 저작권 (음원·가사) | 법적 | 도구는 사용자가 가진 파일만 로컬 처리, 데이터를 외부로 보내지 않음, 테스트셋은 권리 확인된 곡만 |
| 1인 유지보수 부담 | 지속성 | MasterQ와 CI·릴리스·문서 구조 공유, ROADMAP/HISTORY로 인수인계 쉽게 |

## 13. 결정 사항 (2026-12-19 확정)

| 항목 | 결정 |
|---|---|
| 프로젝트명 | **`lyricq`** (앱 표시 이름 `LyricQ`, 저장소 `emotionq-labs/lyricq`) |
| 가사 입력 포맷 | `.txt` · `.lrc` · `.md` (§4.1) |
| 듀엣 · 코러스 | **기본은 가사만**, 가수·백킹 보컬 표기는 `--parts` 옵션. 겹침 정렬은 v1 이후 (§4.4) |
| 기본 모델 | `fast` = `small`(기본), `accurate` = `large-v3-turbo` (§5.4) |
| 보컬 분리 | UVR MDX-Net 보컬 ONNX 기본, HTDemucs는 v1 이후 선택지 (§5.2) |
| MasterQ와의 관계 | 별도 앱 — 관례와 UI 자산만 공유, crate 의존 없음 (§7) |
| macOS 서명 | 우선 로컬(ad-hoc) 서명, 정식 서명·공증은 ROADMAP (§10) |

이름 후보 검토 기록 (2026-12-19): `lyricq`(crates.io 비어 있음, GitHub 같은 이름 2개), `lyncq`(0개, 읽기 어려움),
`syncq`(5개, 가사 도구임이 드러나지 않음), `cueq`(2개, 자막 도구로 오해), `lyriq`(30개, 흔한 이름).

### M0에서 확인할 것
- whisper.cpp DTW 단어 타임스탬프의 노래 정확도 → 기본 모델(`small`) 재확인
- MDX-Net 보컬 모델 2–3개 비교와 원 저장소(`TRvlvr/model_repo`) 라이선스 확인
- JamendoLyrics 데이터셋·곡별 라이선스, `symphonia`(MPL-2.0)·`ort` 라이선스 호환성
- `ort`(ONNX Runtime) 링크 방식을 3개 OS에서 검증

---

### 참고 자료
- whisper.cpp `whisper.h` — `dtw_token_timestamps`, `t_dtw`(실험적): <https://github.com/ggml-org/whisper.cpp/blob/master/whisper.h>
- `whisper-rs` `DtwParameters`: <https://docs.rs/whisper-rs/>
- JamendoLyrics MultiLang (Durand et al., ICASSP 2023), Jam-ALT(CC BY 4.0): <https://arxiv.org/abs/2311.13987>, <https://huggingface.co/datasets/audioshake/jam-alt>
- UVR 모델 원 저장소: <https://github.com/TRvlvr/model_repo>
