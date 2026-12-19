# 히스토리 — 만든 것과 그 이유

[English](HISTORY.md) · **한국어**

무엇이 있는지, 왜 그렇게 정했는지, 잊기 쉬운 측정 결과를 기록합니다. 기획은 [PLAN.ko.md](PLAN.ko.md), 다음 할 일은
[ROADMAP.ko.md](ROADMAP.ko.md)에 있습니다. `docs/`는 문서 전용이며 릴리스에 포함되지 않습니다(`.gitattributes`
`export-ignore`, 빌드는 `crates/`만 사용).

## 연표

| 날짜 | 버전 | 내용 |
|---|---|---|
| 2026-12-19 | — | 기획서 작성·확정(`docs/PLAN*.md`) |
| 2026-12-19 | 0.1.0(미출시) | M0 기술 검증 + M1 CLI MVP: `lyricq-core`, `lyricq` CLI |

## 구조

```
crates/lyricq-core   audio.rs     디코딩(symphonia) → mono → 16 kHz(rubato)
                     lyrics.rs    .txt / .lrc / .md → Lyrics(섹션, 절, --parts 가수/백킹)
                     text.rs      단어·음절 분리, 정규화(NFKC, 자모, 가나 통일), 언어 추정
                     align/       Recognizer trait, whisper.rs(whisper-rs + DTW), match_words, 동떨어진 매칭 제거,
                                  같은 시각에 몰린 토큰 필터, fill_gaps, tidy, vad.rs
                     pipeline.rs  두 단계 정렬 → Timeline
                     timeline.rs  정식 JSON 모델(스키마 버전 1)
                     formats.rs   JSON, LRC, Enhanced LRC, SRT, VTT, CSV
                     models.rs    크기·SHA-256을 고정한 모델 목록, 다운로드, 캐시
crates/lyricq-cli    main.rs      align, batch, convert, models
examples/m0.rs, scripts/eval_lines.py   측정 도구
```

### 정렬 파이프라인 (v1 `whisper` 백엔드)

1. 디코딩 후 16 kHz mono로 리샘플.
2. Whisper(greedy, temperature 0)를 DTW 토큰 타임스탬프와 함께 실행. 가사 앞부분(CJK 100자 / 라틴 350자 이하)을 initial
   prompt로 줌. 토큰 시작 = `t_dtw` − 400 ms(측정 결과 참고).
3. 같은 시각에 4개 이상 몰린 토큰 묶음은 버림(환각, 함정 참고).
4. 두 텍스트를 글자 단위로 정규화(NFKC, 소문자, 문장부호 제거, 한글 → 자모, 가타카나 → 히라가나)하고 semi-global
   Needleman–Wunsch 정렬(가사는 전부 정렬, 인식 결과의 앞뒤 공백은 무료). 일치 +2, 불일치 −1, 공백 −1.
5. 단어마다 매칭된 글자 중 가장 큰 묶음(시작 시각 간격 1초 이하)만 사용. 3글자 이상인데 40% 미만만 맞은 단어는 버림.
   줄 안에서 나머지와 동떨어진 맨 앞·맨 뒤 매칭 단어는 버림.
6. 두 번째 패스: 신뢰도 0.5 미만인 줄 묶음은 양옆 기준점 사이 구간만 다시 인식. 먼저 해당 줄들을 프롬프트로, 필요하면
   프롬프트 없이 시도하고, 더 많은 단어가 맞으면 채택.
7. 매칭 안 된 단어는 기준점 사이에서 글자 수 비율로, 소리가 있는 프레임 안에서(에너지 VAD) 보간. 긴 공백 안의 묶음은
   줄 첫 단어로 시작하면 다음 줄 쪽에, 아니면 앞 줄 쪽에 붙임.
8. 시각을 단조 증가로 맞추고, 300 ms 이상 무음에서 단어 끝을 자르고, 최소 80 ms, 줄 안의 1초 이하 틈은 메움(레가토),
   줄 끝에 300 ms 여유.

## 결정

- **JSON이 정식 포맷**이고 나머지는 모두 JSON에서 만듦. `convert`는 다시 정렬하지 않고 출력만 다시 함.
- **Enhanced LRC는 `<stem>.enhanced.lrc`**로 저장해 `-f lrc,elrc`에서 파일명이 겹치지 않게 함.
- **CSV** 기본 열 `start_time,end_time,lyrics`(`HH:MM:SS.mmm`), `--frames`로 `start_frame,end_frame` 추가
  (`floor(초 × fps)`, 기본 30 fps). Excel용 BOM 포함 UTF-8, CRLF 행. 신뢰도 같은 분석 값은 JSON에만.
- **가수 표기**: 대괄호 표기는 항상 가사 텍스트에서 지움. `이름:` 접두어는 가사 속 콜론과 헷갈리기 쉬워 `--parts`일 때만 인식.
- **일본어·중국어 단어**는 형태소 분석기를 넣기 전까지 글자 하나가 한 단어(작은 가나는 앞 모라에 붙임). ROADMAP 참고.
- **음절**은 단어 구간을 글자 비중으로 나눔. 음향 기반 분할은 ROADMAP.
- **모델**: `ggerganov/whisper.cpp`(MIT)의 양자화 ggml 파일, 크기와 SHA-256 고정, OS 데이터 폴더에 저장.
  `fast` = `small`(q5_1, 190 MB), `accurate` = `large-v3-turbo`(q5_0, 574 MB).
- **다운로드 TLS는 rustls + ring**(aws-lc 아님): 기본 빌드에 두 번째 C/CMake 의존성을 넣지 않기 위함. rustls 0.23.48에서
  `ring::default_provider`가 deprecated된 이유는 양자 내성 키 교환 미지원뿐이고, 모델 다운로드에는 필요 없음.
- **기본은 CPU, GPU는 선택**(소유자 결정, 2026-12-19): `--gpu`는 `--features metal`로 빌드한 경우에만 Metal을 쓰고,
  GPU 지원이 없으면 경고 후 CPU로 실행. CPU로도 성능 목표를 넉넉히 맞추고(4분 19초 곡 11초) 어느 기기에서나 같은 방식으로 동작.
- **Whisper 창마다 `no_context` 켬**(테스트 곡에서는 차이 없음. 원리상 환각 텍스트가 다음 창으로 이어지는 것을 줄임).

## M0 측정 (2026-12-19)

테스트 곡: *당신이라는 기적 (You Are Our Miracle)*(EmotionQ, 소유자 자작곡), 4분 19초, 한국어 + 영어, 원곡 믹스
(보컬 분리 없음). 정답: 소유자가 직접 만든 줄 타임라인(52줄). 지표: 줄 시작 시각 오차. Apple M5 Pro.

| 설정 | MAE | 중앙값 | ≤0.3초 | ≤0.5초 | ≤1초 | 시간 |
|---|---|---|---|---|---|---|
| `small`, DTW 시각, 첫 버전 | 0.98초 | 0.48초 | 17.3% | 51.9% | 86.5% | 3.2초 |
| `small`, whisper `t0` 시각 | 1.36초 | 0.48초 | 38.5% | 50.0% | 67.3% | 3.1초 |
| `small` + DTW −400 ms, 동떨어진 매칭 제거, 두 번째 패스 | 0.27초 | 0.15초 | 71.2% | 92.3% | 96.2% | 3.5초 |
| **`small`, 최종(신뢰도 기준 재인식)** | **0.19초** | **0.15초** | **75.0%** | **96.2%** | **100%** | **3.6초(Metal) / 11초(CPU)** |
| `large-v3-turbo`, 몰린 토큰 필터 전 | 21.8초 | 3.37초 | 34.6% | 40.4% | 44.2% | 18초 |
| `large-v3-turbo`, 최종 | 0.32초 | 0.16초 | 78.8% | 88.5% | 94.2% | 16초 |

결론:
- 보컬 분리 없이는 줄 단위 목표(±0.3초 안 95% 이상)에 아직 못 미침(75%). ±0.5초는 96%. 남은 오차는 대부분 작은 지연
  (+0.3~0.6초)이며, 다음 단계는 보컬 분리와 테스트 곡 추가(ROADMAP R1, R3).
- 기본값은 `small` 유지: 이 곡에서 `large-v3-turbo`보다 정확하고 4.5배 빠름.
- 성능 목표 달성: 4분 19초 곡을 Metal 3.6초, CPU 11초(목표: 3분 곡 CPU 60초 이내).
- DTW 시각은 노래 시작보다 일관되게 늦고(~+0.45초), t0는 편향은 없지만 흔들림. −400 ms 보정은 일부러 보수적으로
  잡았고 곡 하나 기준이므로, 정답 곡이 늘면 다시 확인할 것.

## 함정

- **Whisper 반복 루프.** 가사 프롬프트를 주면 `large-v3-turbo`가 96초 무렵부터 곡 끝까지 "You're my hero, my only one
  who's in love"를 반복함. 증상: 수십 개 토큰이 *같은* DTW 시각을 가짐(정상 출력은 2개 이하). 몰린 토큰 필터와
  프롬프트 없는 재시도로 해결. 프롬프트를 빼면 루프는 없지만 두 모델 모두 정확도가 떨어짐.
- **한 단어의 글자가 멀리 떨어져 매칭됨.** 정렬이 자모 하나를 전주에, 나머지를 12초 뒤에 맞추면 단어가 전주에서
  시작함. 단어마다 가장 큰 글자 묶음만 써서 해결.
- **단어 끝은 시작보다 부정확함.** DTW는 시작 시각을 주고, 끝은 다음 시작이나 whisper `t1`에서 옴. 줄 안에서는 레가토
  처리로 나아지지만 줄 마지막 단어는 너무 짧을 수 있음.
- **로컬 릴리스 빌드**에서 rustup 툴체인이 불완전하면 `stripping debug info with rust-objcopy failed` 경고가 나올 수
  있음. 바이너리에는 영향 없음.
- **테스트할 때 사용자의 음원 폴더에 쓰지 말 것**: `-o`로 임시 폴더를 지정(기본 출력은 음원 옆 `lyrics/`).
