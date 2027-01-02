//! # lyricq-core
//!
//! Lyrics-to-audio alignment engine. Give it an audio file and the song's lyrics; it returns a
//! [`Timeline`] with start/end times per line, word and (Korean/Japanese) syllable, which can be
//! rendered as LRC, Enhanced LRC, SRT, WebVTT, JSON or CSV.
//!
//! ```no_run
//! # #[cfg(feature = "whisper")]
//! # fn main() -> lyricq_core::Result<()> {
//! use lyricq_core::{align::whisper::WhisperRecognizer, formats, lyrics, models, pipeline};
//! use std::path::Path;
//!
//! let model = models::find_or_err("small")?;
//! let mut rec = WhisperRecognizer::load(&models::installed_path(model)?, model.name, false)?;
//! let lyrics = lyrics::read(Path::new("song.txt"), Default::default())?;
//! let tl = pipeline::align_file(
//!     Path::new("song.wav"),
//!     &lyrics,
//!     &mut rec,
//!     None, // vocal separator
//!     None, // forced aligner
//!     &Default::default(),
//!     pipeline::no_progress(),
//! )?;
//! println!("{}", formats::render(&tl, formats::Format::Lrc, &Default::default())?);
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "whisper"))]
//! # fn main() {}
//! ```
pub mod align;
pub mod audio;
pub mod error;
pub mod formats;
pub mod lyrics;
pub mod models;
pub mod pipeline;
#[cfg(feature = "separate")]
pub mod separate;
pub mod text;
pub mod timeline;

pub use error::{Error, Result};
pub use pipeline::VERSION;
pub use timeline::{Level, Timeline};
