# Models and their licenses

**English** · [한국어](MODELS.ko.md)

LyricQ's code is `MIT OR Apache-2.0`. Models are separate downloads with their own licenses. Only models whose
license allows commercial use are on the default list; a model is added only after its upstream license is confirmed.

| Name | File | Size | License | Source |
|---|---|---|---|---|
| `tiny` | `ggml-tiny-q5_1.bin` | 32 MB | MIT | [ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp) (OpenAI Whisper weights, converted) |
| `base` | `ggml-base-q5_1.bin` | 60 MB | MIT | same |
| `small` (preset `fast`) | `ggml-small-q5_1.bin` | 190 MB | MIT | same |
| `medium` | `ggml-medium-q5_0.bin` | 539 MB | MIT | same |
| `large-v3-turbo` (preset `accurate`) | `ggml-large-v3-turbo-q5_0.bin` | 574 MB | MIT | same |
| `large-v3-turbo-f16` | `ggml-large-v3-turbo.bin` | 1625 MB | MIT | same |
| `mdx-vocals` (vocal separation, both presets) | `kuielab-mdx-net-vocals.onnx` | 30 MB | MIT | [kuielab/mdx-net-submission](https://github.com/kuielab/mdx-net-submission) (`onnx/vocals.onnx`, branch `leaderboard_B`, pinned commit `18014d7`), KUIELab MDX-Net by Minseok Kim, Woosung Choi, Jaehwa Chung and Soonyoung Jung |
| `omniasr-ctc` (forced alignment, both presets) | `omniasr-ctc-300m-v2-int8.onnx` | 367 MB | Apache-2.0 | [Meta Omnilingual ASR](https://github.com/facebookresearch/omnilingual-asr) `omniASR-CTC-300M` v2, © Meta Platforms, Inc. and affiliates; 8-bit ONNX conversion by Cis Labs, [SajayR/omniasr-ctc-300m-forced-aligner](https://huggingface.co/SajayR/omniasr-ctc-300m-forced-aligner) (pinned commit `3bf7ccf`) |

`crates/lyricq-core/src/align/omniasr_chars.txt` is the character list of `omniasr-ctc` (Apache-2.0, from the same
conversion), reduced to letters and digits.

Sizes and SHA-256 hashes are pinned in `crates/lyricq-core/src/models.rs` and checked after every download.

Not used by default:
- **Meta MMS forced-alignment model** — CC-BY-NC 4.0 (non-commercial).
- **UVR community separation models** (`TRvlvr/model_repo`, e.g. Kim Vocal, MDX23C, RoFormer) — the repository has no
  license and Ultimate Vocal Remover states that every model keeps its own license, set by its authors. None is added
  until a model's license is confirmed.
