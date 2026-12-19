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

Sizes and SHA-256 hashes are pinned in `crates/lyricq-core/src/models.rs` and checked after every download.

Not used by default:
- **Meta MMS forced-alignment model** — CC-BY-NC 4.0 (non-commercial).
- **Vocal separation models** (planned, UVR MDX-Net) — the license must be confirmed in the upstream repository
  (`TRvlvr/model_repo`) before one is added.
