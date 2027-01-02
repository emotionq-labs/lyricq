# 변경 이력

[English](CHANGELOG.md) · **한국어**

주요 변경 사항을 기록합니다. 형식은 [Keep a Changelog](https://keepachangelog.com/)를 따르고,
[Semantic Versioning](https://semver.org/)을 사용합니다.

## [Unreleased]

## [0.3.0] - 2027-01-03

### 변경
- 줄과 단어의 시각이 더 정밀해짐: 두 프리셋 모두 새 모델 `omniasr-ctc`(Apache-2.0)로 가사를 분리한 보컬에 직접 정렬. 11곡에서
  시작이 0.3초 안에 드는 줄이 78 → 85%로 늘고, 0.5초 넘게 어긋나는 줄이 절반으로 줄어듦(10 → 5%). 모델을 한 번 더
  내려받고(367 MB) 곡당 약 10초가 더 걸림. 모델이 없으면 CLI가 알린 뒤 이전처럼 진행.

### 추가
- `lyricq-gui`: 파형 위 전체 보기를 드래그해 곡 안의 위치를 이동. 드래그하는 동안 재생이 멈췄다가 새 위치에서 이어짐.

### 수정
- `lyricq-gui`(macOS): 정렬한 뒤 종료하거나 업데이트로 재시작할 때 크래시 보고가 뜨던 문제 해결.

## [0.2.0] - 2027-01-01

### 변경
- `lyricq-gui`: 가사지를 중심으로 한 새 디자인. 부르는 만큼 가사가 채워지고 확인할 줄은 형광펜으로 표시되며, 파란 타임라인이
  아래에 항상 보임. 단어는 가사 안에서 바로 고침. 불러오기와 정렬은 별도 시작 화면으로, 내보내기·명령줄 도구·업데이트는
  패널로 옮김.
- 줄의 시작과 끝이 더 정밀해짐: 두 프리셋 모두 분리한 보컬에 맞춤(10곡 줄 시작 중앙 오차 0.17 → 0.12초). 그래서 `fast`도
  `mdx-vocals` 모델(30 MB)을 쓰고 곡당 몇 초가 더 걸림. `--no-separate`로 끌 수 있고, 모델이 없으면 CLI가 알린 뒤 그대로 진행.
- 다음 줄까지의 쉼이 2초 이하면 줄이 다음 줄 시작까지 이어짐.

### 추가
- `lyricq-gui`: 다음 확인할 줄로 이동하는 버튼, *지금 시작* / *지금 끝* 버튼(*Starts now* / *Ends now*).
- `lyricq-gui`: ⌘/Ctrl + ← / →로 선택한 줄이나 단어의 끝을 50 ms씩 이동(Shift는 10 ms).
- `lyricq-gui`: 드래그한 줄 경계가 앞뒤 줄에 가까워지면 빈틈이나 겹침 없이 붙음. 일시정지 중에는 줄과
  단어의 경계가 재생 위치에도 붙음.

### 수정
- `lyricq-gui`: 재생을 누르면 재생 위치가 소리보다 최대 0.35초 앞서가다 잠깐 멈추던 문제. 그사이의 탭도 어긋났음.

## [0.1.0] - 2026-12-22

### 추가
- `lyricq-gui`: 데스크톱 편집기(Tauri). 곡(가사는 이름으로 찾음)이나 타임라인 JSON을 열고 *Fast*/*Accurate*로 정렬(모델은 첫
  사용 때 내려받음)한 뒤 파형에서 탭 싱크, 경계 드래그, 미세 조정 키, undo로 줄을 고치고(단어 모드에서는 같은 키와 드래그로 단어를 고침) JSON 저장과 모든 포맷 내보내기(CSV 프레임 열 포함).
- `lyricq-gui`: 앱에서 `lyricq` 명령을 설치·업데이트·제거. `scripts/bundle_gui.py`는 이 명령을 넣은 앱을 빌드.
- `lyricq-gui`: 서명된 GitHub 릴리스로 앱 업데이트. 사용자가 누를 때만 설치하고, 시작할 때 확인하는 기능은 끌 수 있음.
  `scripts/update_manifest.py`가 릴리스에 필요한 `latest.json`을 만듦.
- LyricQ 로고와 앱 아이콘.
- macOS(유니버설 앱), Windows, Linux용 CLI 압축 파일과 앱 설치 파일을 릴리스 워크플로로 제공.
- `lyricq-core`: 가사-음원 정렬 엔진 — 오디오 디코딩(WAV/FLAC/MP3/M4A/OGG), DTW 토큰 타임스탬프를 쓰는 Whisper
  (whisper.cpp) 인식기, 인식 결과와 가사의 글자 단위 semi-global 정렬, 동떨어진 매칭 제거, 매칭이 안 된 줄의 두 번째
  인식 패스, 환각(같은 시각에 몰린 토큰) 필터, 에너지 기반 VAD와 보간.
- 가사 입력: `.txt`, `.lrc`(재싱크), `.md`. 섹션 표기와 반복 표기는 무시하고, 가수·백킹 보컬 처리는 선택(`--parts`).
- 출력: JSON(정식 포맷), LRC, Enhanced LRC, SRT, WebVTT, CSV(`start_time,end_time,lyrics`, `--frames`/`--fps`로
  `start_frame,end_frame`을 `MM:SS.FF`로 추가, 기본 30 fps).
- 정렬 수준 `line`, `word`, `syllable`(한국어 음절, 일본어 모라).
- CLI `lyricq`: `align`, `batch`, `convert`, `models list|download|remove|path`. 프리셋 `fast`(`small`)와
  `accurate`(`large-v3-turbo`), SHA-256 검증 모델 다운로드, 스크립트·CI용 종료 코드.
- 기본은 CPU로 실행하고, `--features metal`로 빌드한 경우 `--gpu`로 GPU(Metal)를 선택.
- 인식 전 보컬 분리: KUIELab MDX-Net 보컬 모델(`mdx-vocals`, MIT, 30 MB)을 tract로 모든 코어에서 순수 Rust 실행.
  `--preset accurate`에서는 켜고 `fast`에서는 끄며, `--separate` / `--no-separate`로 바꿀 수 있음. 보컬 트랙에서는 줄 시작을 목소리 시작점에 맞춤.
- 인식 창마다 앞쪽 무음을 건너뛰고, 두 번째 패스는 신뢰도 가중 점수가 가장 높은 결과를 유지.
- 괄호 지시문(`(Duet)`, `(잔잔한 피아노)`, `[Chorus] (Duet)`)을 더 이상 가사로 정렬하지 않음. 뺀 줄은 CLI(`--json`의
  `skipped_notes`)와 GUI에 표시.
- 줄·단어·음절 시각이 앞의 숨소리가 아니라 목소리에서 시작(+200 ms, `--offset -200`으로 예전처럼 미리 시작).
- 빈 구간 패스: 인식된 단어 없이 길게 빈 구간(whisper가 반복 구절을 건너뜀)을 다시 인식. 보컬 분리를 쓰면 간주 구간은 건너뜀.
- 수정: 일부 곡에서 `lyricq`가 whisper.cpp 안에서 abort(종료 코드 134)되던 문제. 짧은 창은 세그먼트 하나로 디코딩.
- `scripts/bench.py`: 여러 정답 곡의 줄 시작 정확도 측정. `eval_lines.py`는 텍스트로 줄을 짝지음.
