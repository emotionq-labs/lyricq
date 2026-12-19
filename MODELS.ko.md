# 모델과 라이선스

[English](MODELS.md) · **한국어**

LyricQ 코드는 `MIT OR Apache-2.0`입니다. 모델은 따로 내려받으며 각자의 라이선스를 따릅니다. 기본 목록에는 상업 이용이
가능한 모델만 두고, 원 저장소에서 라이선스를 확인한 뒤에만 추가합니다.

| 이름 | 파일 | 크기 | 라이선스 | 출처 |
|---|---|---|---|---|
| `tiny` | `ggml-tiny-q5_1.bin` | 32 MB | MIT | [ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp) (OpenAI Whisper 가중치 변환본) |
| `base` | `ggml-base-q5_1.bin` | 60 MB | MIT | 위와 같음 |
| `small` (프리셋 `fast`) | `ggml-small-q5_1.bin` | 190 MB | MIT | 위와 같음 |
| `medium` | `ggml-medium-q5_0.bin` | 539 MB | MIT | 위와 같음 |
| `large-v3-turbo` (프리셋 `accurate`) | `ggml-large-v3-turbo-q5_0.bin` | 574 MB | MIT | 위와 같음 |
| `large-v3-turbo-f16` | `ggml-large-v3-turbo.bin` | 1625 MB | MIT | 위와 같음 |

크기와 SHA-256은 `crates/lyricq-core/src/models.rs`에 고정되어 있고, 내려받을 때마다 검증합니다.

기본으로 쓰지 않는 것:
- **Meta MMS 강제 정렬 모델** — CC-BY-NC 4.0(비상업).
- **보컬 분리 모델**(예정, UVR MDX-Net) — 원 저장소(`TRvlvr/model_repo`)에서 라이선스를 확인한 뒤에 추가합니다.
