//! Audio decoding (WAV/FLAC/MP3/AAC/ALAC/OGG...), mono mixdown and resampling.
use crate::error::{Error, Result};
use audioadapter::Adapter;
use audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{Fft, FixedSync, Resampler, WindowFunction};
use std::path::Path;

/// Sample rate expected by the recognition models.
pub const MODEL_SAMPLE_RATE: u32 = 16_000;

/// Mono f32 audio.
#[derive(Clone, Debug)]
pub struct Mono {
    pub sample_rate: u32,
    pub samples: Vec<f32>,
}

impl Mono {
    pub fn duration_ms(&self) -> u64 {
        (self.samples.len() as u64 * 1000) / self.sample_rate.max(1) as u64
    }
}

/// Multi-channel f32 audio, one `Vec` per channel (all the same length).
#[derive(Clone, Debug)]
pub struct Multi {
    pub sample_rate: u32,
    pub channels: Vec<Vec<f32>>,
}

impl Multi {
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }
    /// Average of all channels.
    pub fn to_mono(&self) -> Mono {
        let n = self.channels.len().max(1) as f32;
        let samples = (0..self.frames())
            .map(|i| self.channels.iter().map(|c| c[i]).sum::<f32>() / n)
            .collect();
        Mono {
            sample_rate: self.sample_rate,
            samples,
        }
    }
    /// Exactly two channels: mono is duplicated, extra channels are dropped.
    pub fn to_stereo(mut self) -> Multi {
        match self.channels.len() {
            1 => {
                let c = self.channels[0].clone();
                self.channels.push(c);
            }
            n if n > 2 => self.channels.truncate(2),
            _ => {}
        }
        self
    }
}

/// Decode `path` and mix it down to mono at its native sample rate.
pub fn read_mono(path: &Path) -> Result<Mono> {
    Ok(read_audio(path)?.to_mono())
}

/// Decode `path` keeping its channels and native sample rate.
pub fn read_audio(path: &Path) -> Result<Multi> {
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::errors::Error as SErr;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;

    let file = std::fs::File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| Error::Decode(format!("{}: {e}", path.display())))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| Error::Decode("no audio track".into()))?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| Error::Decode("missing codec parameters".into()))?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| Error::Decode(e.to_string()))?;
    let track_id = track.id;

    let mut sample_rate = 0u32;
    let mut channels: Vec<Vec<f32>> = Vec::new();
    let mut buf: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(e) => return Err(Error::Decode(e.to_string())),
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(ab) => {
                let spec = ab.spec();
                sample_rate = spec.rate();
                let nch = spec.channels().count().max(1);
                if channels.is_empty() {
                    channels = vec![Vec::new(); nch];
                }
                buf.resize(ab.samples_interleaved(), 0.0);
                ab.copy_to_slice_interleaved(&mut buf);
                for frame in buf.chunks_exact(nch) {
                    for (c, ch) in channels.iter_mut().enumerate() {
                        ch.push(frame.get(c).copied().unwrap_or(0.0));
                    }
                }
            }
            Err(SErr::DecodeError(_)) => continue,
            Err(e) => return Err(Error::Decode(e.to_string())),
        }
    }
    if channels.first().is_none_or(Vec::is_empty) || sample_rate == 0 {
        return Err(Error::Decode(format!(
            "no audio decoded: {}",
            path.display()
        )));
    }
    Ok(Multi {
        sample_rate,
        channels,
    })
}

/// Resample mono audio to `target_rate`. Returns a clone when the rate already matches.
pub fn resample(audio: &Mono, target_rate: u32) -> Result<Mono> {
    let multi = Multi {
        sample_rate: audio.sample_rate,
        channels: vec![audio.samples.clone()],
    };
    let mut out = resample_multi(&multi, target_rate)?;
    Ok(Mono {
        sample_rate: target_rate,
        samples: out.channels.pop().unwrap_or_default(),
    })
}

/// Resample every channel to `target_rate`. Returns a clone when the rate already matches.
pub fn resample_multi(audio: &Multi, target_rate: u32) -> Result<Multi> {
    let frames = audio.frames();
    if audio.sample_rate == target_rate || frames == 0 {
        return Ok(Multi {
            sample_rate: target_rate,
            channels: audio.channels.clone(),
        });
    }
    let err = |e: &dyn std::fmt::Display| Error::Other(format!("resample error: {e}"));
    let nch = audio.channels.len();
    let mut rs = Fft::<f32>::new_custom(
        audio.sample_rate as usize,
        target_rate as usize,
        1024,
        1,
        nch,
        WindowFunction::BlackmanHarris2,
        FixedSync::Both,
    )
    .map_err(|e| err(&e))?;
    let input =
        SequentialSliceOfVecs::new(audio.channels.as_slice(), nch, frames).map_err(|e| err(&e))?;
    let out = rs.process_all(&input, frames, None).map_err(|e| err(&e))?;
    let channels = (0..nch)
        .map(|c| {
            (0..out.frames())
                .map(|i| out.read_sample(c, i).unwrap_or(0.0))
                .collect()
        })
        .collect();
    Ok(Multi {
        sample_rate: target_rate,
        channels,
    })
}

/// Decode a file and return 16 kHz mono audio ready for the models.
pub fn load_for_model(path: &Path) -> Result<Mono> {
    let mono = read_mono(path)?;
    resample(&mono, MODEL_SAMPLE_RATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_changes_length_proportionally() {
        let a = Mono {
            sample_rate: 48_000,
            samples: vec![0.0; 48_000],
        };
        let b = resample(&a, 16_000).unwrap();
        assert_eq!(b.sample_rate, 16_000);
        assert!((b.samples.len() as i64 - 16_000).abs() < 50);
        assert_eq!(b.duration_ms() / 100, 10);
    }

    #[test]
    fn stereo_helpers() {
        let m = Multi {
            sample_rate: 8_000,
            channels: vec![vec![1.0, 0.0], vec![0.0, 1.0]],
        };
        assert_eq!(m.to_mono().samples, vec![0.5, 0.5]);
        let r = resample_multi(&m, 16_000).unwrap();
        assert_eq!(r.channels.len(), 2);
        let mono = Multi {
            sample_rate: 8_000,
            channels: vec![vec![0.25; 4]],
        };
        assert_eq!(mono.to_stereo().channels.len(), 2);
    }
}
