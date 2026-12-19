//! Audio decoding (WAV/FLAC/MP3/AAC/ALAC/OGG...), mono mixdown and resampling to 16 kHz.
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

/// Decode `path` and mix it down to mono at its native sample rate.
pub fn read_mono(path: &Path) -> Result<Mono> {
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
    let mut samples = Vec::new();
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
                buf.resize(ab.samples_interleaved(), 0.0);
                ab.copy_to_slice_interleaved(&mut buf);
                let inv = 1.0 / nch as f32;
                samples.extend(buf.chunks_exact(nch).map(|f| f.iter().sum::<f32>() * inv));
            }
            Err(SErr::DecodeError(_)) => continue,
            Err(e) => return Err(Error::Decode(e.to_string())),
        }
    }
    if samples.is_empty() || sample_rate == 0 {
        return Err(Error::Decode(format!(
            "no audio decoded: {}",
            path.display()
        )));
    }
    Ok(Mono {
        sample_rate,
        samples,
    })
}

/// Resample mono audio to `target_rate`. Returns a clone when the rate already matches.
pub fn resample(audio: &Mono, target_rate: u32) -> Result<Mono> {
    if audio.sample_rate == target_rate || audio.samples.is_empty() {
        return Ok(Mono {
            sample_rate: target_rate,
            samples: audio.samples.clone(),
        });
    }
    let err = |e: &dyn std::fmt::Display| Error::Other(format!("resample error: {e}"));
    let frames = audio.samples.len();
    let mut rs = Fft::<f32>::new_custom(
        audio.sample_rate as usize,
        target_rate as usize,
        1024,
        1,
        1,
        WindowFunction::BlackmanHarris2,
        FixedSync::Both,
    )
    .map_err(|e| err(&e))?;
    let chans = vec![audio.samples.clone()];
    let input = SequentialSliceOfVecs::new(chans.as_slice(), 1, frames).map_err(|e| err(&e))?;
    let out = rs.process_all(&input, frames, None).map_err(|e| err(&e))?;
    let samples = (0..out.frames())
        .map(|i| out.read_sample(0, i).unwrap_or(0.0))
        .collect();
    Ok(Mono {
        sample_rate: target_rate,
        samples,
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
}
