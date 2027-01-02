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
| `mdx-vocals` (보컬 분리, 두 프리셋 모두) | `kuielab-mdx-net-vocals.onnx` | 30 MB | MIT | [kuielab/mdx-net-submission](https://github.com/kuielab/mdx-net-submission) (`onnx/vocals.onnx`, `leaderboard_B` 브랜치, 커밋 `18014d7` 고정), KUIELab MDX-Net(김민석·최우성·정재화·정순영) |
| `omniasr-ctc` (강제 정렬, 두 프리셋 모두) | `omniasr-ctc-300m-v2-int8.onnx` | 367 MB | Apache-2.0 | [Meta Omnilingual ASR](https://github.com/facebookresearch/omnilingual-asr) `omniASR-CTC-300M` v2, © Meta Platforms, Inc. and affiliates. Cis Labs의 8비트 ONNX 변환본 [SajayR/omniasr-ctc-300m-forced-aligner](https://huggingface.co/SajayR/omniasr-ctc-300m-forced-aligner)(커밋 `3bf7ccf` 고정) |

`crates/lyricq-core/src/align/omniasr_chars.txt`는 `omniasr-ctc`의 글자 목록(Apache-2.0, 같은 변환본)에서 글자와 숫자만 남긴
것입니다.

크기와 SHA-256은 `crates/lyricq-core/src/models.rs`에 고정되어 있고, 내려받을 때마다 검증합니다.

기본으로 쓰지 않는 것:
- **Meta MMS 강제 정렬 모델** — CC-BY-NC 4.0(비상업).
- **UVR 커뮤니티 분리 모델**(`TRvlvr/model_repo`, 예: Kim Vocal, MDX23C, RoFormer) — 저장소에 라이선스가 없고,
  Ultimate Vocal Remover는 모델마다 만든 사람이 정한 라이선스를 따른다고 밝힙니다. 모델별 라이선스를 확인하기 전에는 추가하지 않습니다.
