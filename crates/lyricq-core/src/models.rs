//! Model registry, download (SHA-256 verified) and local cache.
//!
//! Models are never bundled: they are downloaded on first use into the model directory
//! (`LYRICQ_MODEL_DIR`, or the OS data directory + `lyricq/models`).
use crate::error::{Error, Result};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const WHISPER_BASE_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/";
/// KUIELab MDX-Net vocals model from `kuielab/mdx-net-submission` (MIT), pinned to a commit.
const KUIELAB_VOCALS_URL: &str = "https://media.githubusercontent.com/media/kuielab/mdx-net-submission/18014d705e18f222e53c7d049a0994a27c1c41be/onnx/vocals.onnx";

/// Meta Omnilingual ASR CTC 300M v2 (Apache-2.0) as an 8-bit ONNX file, pinned to a commit.
const OMNIASR_CTC_URL: &str = "https://huggingface.co/SajayR/omniasr-ctc-300m-forced-aligner/resolve/3bf7ccf2e5215a7ae70e3d64442732c6cbdde945/onnx/model_quantized.onnx";

/// Name of the forced alignment model.
pub const ALIGNMENT_MODEL: &str = "omniasr-ctc";
/// Name of the default vocal separation model.
pub const SEPARATION_MODEL: &str = "mdx-vocals";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelKind {
    Whisper,
    /// Vocal separation (ONNX).
    Separation,
    /// Forced alignment of the lyrics (ONNX).
    Alignment,
}

#[derive(Clone, Copy, Debug)]
pub struct ModelInfo {
    /// Name used on the command line.
    pub name: &'static str,
    pub kind: ModelKind,
    pub file: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    pub license: &'static str,
    pub description: &'static str,
}

impl ModelInfo {
    pub fn url(&self) -> String {
        match self.kind {
            ModelKind::Whisper => format!("{WHISPER_BASE_URL}{}", self.file),
            ModelKind::Separation => KUIELAB_VOCALS_URL.to_string(),
            ModelKind::Alignment => OMNIASR_CTC_URL.to_string(),
        }
    }
    /// Local path where this model is (or would be) stored.
    pub fn path(&self) -> PathBuf {
        model_dir().join(self.file)
    }
    pub fn is_installed(&self) -> bool {
        self.path().metadata().is_ok_and(|m| m.len() == self.size)
    }
}

/// Every downloadable model. Sizes and hashes come from the upstream LFS metadata.
pub const MODELS: &[ModelInfo] = &[
    ModelInfo {
        name: "tiny",
        kind: ModelKind::Whisper,
        file: "ggml-tiny-q5_1.bin",
        size: 32_152_673,
        sha256: "818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7",
        license: "MIT",
        description: "Whisper tiny (q5_1). Fastest, for testing only",
    },
    ModelInfo {
        name: "base",
        kind: ModelKind::Whisper,
        file: "ggml-base-q5_1.bin",
        size: 59_707_625,
        sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
        license: "MIT",
        description: "Whisper base (q5_1)",
    },
    ModelInfo {
        name: "small",
        kind: ModelKind::Whisper,
        file: "ggml-small-q5_1.bin",
        size: 190_085_487,
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        license: "MIT",
        description: "Whisper small (q5_1). Preset `fast` (default)",
    },
    ModelInfo {
        name: "medium",
        kind: ModelKind::Whisper,
        file: "ggml-medium-q5_0.bin",
        size: 539_212_467,
        sha256: "19fea4b380c3a618ec4723c3eef2eb785ffba0d0538cf43f8f235e7b3b34220f",
        license: "MIT",
        description: "Whisper medium (q5_0)",
    },
    ModelInfo {
        name: "large-v3-turbo",
        kind: ModelKind::Whisper,
        file: "ggml-large-v3-turbo-q5_0.bin",
        size: 574_041_195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        license: "MIT",
        description: "Whisper large-v3-turbo (q5_0). Preset `accurate`",
    },
    ModelInfo {
        name: "large-v3-turbo-f16",
        kind: ModelKind::Whisper,
        file: "ggml-large-v3-turbo.bin",
        size: 1_624_555_275,
        sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69",
        license: "MIT",
        description: "Whisper large-v3-turbo (f16, unquantized)",
    },
    ModelInfo {
        name: SEPARATION_MODEL,
        kind: ModelKind::Separation,
        file: "kuielab-mdx-net-vocals.onnx",
        size: 29_703_204,
        sha256: "9b7dcb9d878acb0f3e64ff3fd27750faae96577013f6d50f5996875bf4250713",
        license: "MIT",
        description: "KUIELab MDX-Net vocals (ONNX). Vocal separation, both presets",
    },
    ModelInfo {
        name: ALIGNMENT_MODEL,
        kind: ModelKind::Alignment,
        file: "omniasr-ctc-300m-v2-int8.onnx",
        size: 366_697_972,
        sha256: "d71a6b19e0a5300682653028bb20552984ca96f23a0b827a641e6b88a4468716",
        license: "Apache-2.0",
        description: "Omnilingual ASR CTC 300M (ONNX, int8). Forced alignment, both presets",
    },
];

/// Quality presets (`--preset`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    #[default]
    Fast,
    Accurate,
}

impl Preset {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "fast" => Some(Self::Fast),
            "accurate" => Some(Self::Accurate),
            _ => None,
        }
    }
    pub fn model_name(self) -> &'static str {
        match self {
            Self::Fast => "small",
            Self::Accurate => "large-v3-turbo",
        }
    }
    /// Whether the preset recognizes the full mix instead of the separated vocals. `fast` does (on
    /// the reference song separation did not improve `small`); `accurate` does not (it made
    /// `large-v3-turbo` both more accurate and robust against repetition loops). Both use the
    /// separated vocals to place line starts and ends.
    pub fn recognize_mix(self) -> bool {
        matches!(self, Self::Fast)
    }
}

pub fn find(name: &str) -> Option<&'static ModelInfo> {
    MODELS.iter().find(|m| m.name.eq_ignore_ascii_case(name))
}

pub fn find_or_err(name: &str) -> Result<&'static ModelInfo> {
    find(name).ok_or_else(|| {
        let names: Vec<_> = MODELS.iter().map(|m| m.name).collect();
        Error::Model(format!(
            "unknown model `{name}` (available: {})",
            names.join(", ")
        ))
    })
}

/// Directory holding downloaded models.
pub fn model_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("LYRICQ_MODEL_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("lyricq")
        .join("models")
}

/// Path of an installed model, or [`Error::ModelMissing`].
pub fn installed_path(info: &ModelInfo) -> Result<PathBuf> {
    let p = info.path();
    match p.metadata() {
        Ok(m) if m.len() == info.size => Ok(p),
        Ok(_) => Err(Error::Model(format!(
            "{} is incomplete or corrupt; run `lyricq models download {}` again",
            p.display(),
            info.name
        ))),
        Err(_) => Err(Error::ModelMissing(info.name.to_string())),
    }
}

/// Download `info` into the model directory, verifying its SHA-256.
/// `progress(downloaded, total)` is called as bytes arrive.
pub fn download(info: &ModelInfo, progress: &mut dyn FnMut(u64, u64)) -> Result<PathBuf> {
    let dir = model_dir();
    std::fs::create_dir_all(&dir)?;
    let dest = info.path();
    let part = dir.join(format!("{}.part", info.file));

    // ring keeps the default build free of aws-lc's C/CMake toolchain. Post-quantum key exchange
    // (the reason for the deprecation) is not needed to fetch public model files.
    #[allow(deprecated)]
    let crypto = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(crypto)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent(concat!("lyricq/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let resp = agent
        .get(&info.url())
        .call()
        .map_err(|e| Error::Model(format!("download failed: {e}")))?;
    let mut reader = resp.into_body().into_reader();

    let mut file = std::fs::File::create(&part)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| Error::Model(format!("download interrupted: {e}")))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        done += n as u64;
        progress(done, info.size);
    }
    file.flush()?;
    drop(file);

    let digest = hex(&hasher.finalize());
    if digest != info.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err(Error::Model(format!(
            "checksum mismatch for {} (expected {}, got {digest})",
            info.file, info.sha256
        )));
    }
    std::fs::rename(&part, &dest)?;
    Ok(dest)
}

/// SHA-256 of a file, as lowercase hex.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Remove an installed model. Returns whether a file was deleted.
pub fn remove(info: &ModelInfo) -> Result<bool> {
    match std::fs::remove_file(info.path()) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_consistent() {
        for m in MODELS {
            assert_eq!(m.sha256.len(), 64, "{}", m.name);
            assert!(m.size > 0);
            if m.kind == ModelKind::Whisper {
                assert!(m.url().ends_with(m.file));
            }
        }
        assert!(find(Preset::Fast.model_name()).is_some());
        assert!(find(Preset::Accurate.model_name()).is_some());
        assert!(Preset::Fast.recognize_mix() && !Preset::Accurate.recognize_mix());
        assert!(find_or_err("nope").is_err());
        assert_eq!(find(SEPARATION_MODEL).unwrap().kind, ModelKind::Separation);
        assert_eq!(find(ALIGNMENT_MODEL).unwrap().kind, ModelKind::Alignment);
    }

    #[test]
    fn sha256_of_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x");
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(
            sha256_file(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
