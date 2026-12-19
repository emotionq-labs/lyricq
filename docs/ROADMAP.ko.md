# 로드맵 — 다음에 할 일

[English](ROADMAP.md) · **한국어**

**2026-12-19** 기준 상태입니다(미출시 `0.1.0`: M0 + M1 CLI MVP). 이미 있는 것과 그 이유는 먼저
[HISTORY.ko.md](HISTORY.ko.md)를 읽으세요. 각 묶음 안에서 위에 있을수록 우선이고, 어느 항목도 특정 버전을 약속하지 않습니다.
항목을 끝내면 같은 pull request에서 `HISTORY.ko.md`로 옮기고 여기서는 지웁니다.

## 1. 정확도 (M2)

### R1. 보컬 분리
- **이유:** 반주가 남은 오차의 주원인입니다. 보컬 분리 없는 M0 줄 정확도는 ±0.3초 안 75%(목표 95% 이상)입니다.
  VAD 기반 보간과 단어 끝 자르기도 보컬 트랙에서만 제대로 동작합니다.
- **방법:** UVR MDX-Net 보컬 모델(ONNX)을 `ort`로 실행, 기본으로 켜고 `--no-separate`로 끔. `models.rs`와
  `MODELS.md`에 넣기 전에 `TRvlvr/model_repo`에서 라이선스 확인, MDX 보컬 모델 2–3개 비교, macOS·Windows·Linux에서
  `ort` 링크 검증. 인식기와 VAD를 보컬 트랙에 적용.
- **완료 기준:** M0 곡의 ±0.3초 비율이 좋아지고, 전체 시간이 성능 목표 안이며, 수치가 `HISTORY.ko.md`에 기록됨.

### R2. 단어·음절 정밀도
- 글자 비중 대신 음향(에너지·피치 변화점) 기반 음절 분할, 줄 마지막 단어의 끝 시각 개선.
- 단어 수준을 위한 일본어 형태소 분석(`lindera`, MIT), 중국어 병음 정규화.
- **완료 기준:** 최소 한 곡의 단어 단위 정답이 있고 단어 MAE를 보고함.

### R3. 벤치마크 세트와 도구
- 정답 곡 추가(한국어·일본어·영어, 권리 확인), `examples/m0.rs` + `scripts/eval_lines.py`를 대체하는 `lyricq-bench`,
  라이선스 확인 후 JamendoLyrics MultiLang, 결과는 `docs/BENCHMARK.md`(+`.ko.md`). 더 많은 곡으로 DTW −400 ms 보정 재확인.
- CI에 짧은 CC 라이선스 회귀 클립(CI에서 작은 모델을 받거나 캐시 필요).

## 2. GUI (M3)

### R4. Tauri 편집기
- `crates/lyricq-gui`(Tauri 2, MasterQ처럼 순수 HTML/JS/CSS, `theme.js` 재사용): 불러오기 → 진행률과 함께 정렬 →
  편집기(파형, karaoke 하이라이트, 경계 드래그, 탭 싱크, 신뢰도 낮은 줄 강조, undo, JSON 저장) → 내보내기(CSV *프레임 열
  추가* + fps). *빠르게*/*정확하게* 버튼, GUI에서 CLI 설치.
- **완료 기준:** 자동 정렬 + 보정으로 한 곡을 5분 안에 완성.

## 3. 릴리스와 배포 (M4)

### R5. 저장소와 릴리스
- `emotionq-labs/lyricq` 생성(소유자 결정), `main`/`develop` 보호, CI 3종과 `branch-policy` 활성화.
- MasterQ 기반 릴리스 워크플로: CLI 바이너리(macOS arm64/x64는 Metal 포함, Windows, Linux)와 Tauri 설치 파일, 두
  changelog로 릴리스 노트 구성. 우선 로컬(ad-hoc) 서명.
- Homebrew tap(formula + cask), crates.io(`lyricq-core`, `lyricq-cli`), 이후 winget/Scoop.

### R6. Developer ID 서명·공증, Windows 코드 서명
- 결정에 따라 미룸. 소유자의 Apple Developer·서명 인증서가 필요.

## 4. 이후
- `ctc` 백엔드(wav2vec2 계열 CTC + Viterbi 강제 정렬, 허용 라이선스 모델만).
- Windows/Linux GPU 빌드(CUDA/Vulkan feature).
- 겹치는 듀엣 파트(가수별 분리와 정렬).
- 포맷 추가(TTML).
