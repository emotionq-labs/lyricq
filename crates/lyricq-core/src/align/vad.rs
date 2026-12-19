//! Energy-based voice activity detection on 16 kHz mono audio.
//!
//! Used to keep interpolated words inside sung regions and to trim word ends that would
//! otherwise run into silence. Works best on separated vocals; on a full mix most of the
//! song is "voiced" and the detector simply has little effect.

/// Frame length in milliseconds.
pub const FRAME_MS: u64 = 20;

#[derive(Clone, Debug)]
pub struct Vad {
    voiced: Vec<bool>,
}

impl Vad {
    /// Detect voiced frames. Threshold: 35 dB below the 95th-percentile frame level,
    /// never below -55 dBFS. Gaps shorter than 200 ms are filled.
    pub fn detect(samples: &[f32], sample_rate: u32) -> Self {
        let frame = (sample_rate as u64 * FRAME_MS / 1000).max(1) as usize;
        let db: Vec<f32> = samples
            .chunks(frame)
            .map(|c| {
                let ms = c.iter().map(|s| s * s).sum::<f32>() / c.len().max(1) as f32;
                10.0 * ms.max(1e-12).log10()
            })
            .collect();
        if db.is_empty() {
            return Self { voiced: Vec::new() };
        }
        let mut sorted = db.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let p95 = sorted[((sorted.len() - 1) as f32 * 0.95) as usize];
        let thr = (p95 - 35.0).max(-55.0);
        let mut voiced: Vec<bool> = db.iter().map(|d| *d > thr).collect();
        // Fill short gaps.
        let max_gap = (200 / FRAME_MS) as usize;
        let mut i = 0;
        while i < voiced.len() {
            if !voiced[i] {
                let start = i;
                while i < voiced.len() && !voiced[i] {
                    i += 1;
                }
                if start > 0 && i < voiced.len() && i - start <= max_gap {
                    voiced[start..i].iter_mut().for_each(|v| *v = true);
                }
            } else {
                i += 1;
            }
        }
        Self { voiced }
    }

    /// A detector that treats everything as voiced.
    pub fn all_voiced(duration_ms: u64) -> Self {
        Self {
            voiced: vec![true; (duration_ms / FRAME_MS + 1) as usize],
        }
    }

    fn frame(ms: u64) -> usize {
        (ms / FRAME_MS) as usize
    }

    pub fn is_voiced(&self, ms: u64) -> bool {
        self.voiced.get(Self::frame(ms)).copied().unwrap_or(false)
    }

    /// Voiced milliseconds in `[a, b)`.
    pub fn voiced_ms(&self, a: u64, b: u64) -> u64 {
        if b <= a {
            return 0;
        }
        let (fa, fb) = (Self::frame(a), Self::frame(b).min(self.voiced.len()));
        if fa >= fb {
            return 0;
        }
        self.voiced[fa..fb].iter().filter(|v| **v).count() as u64 * FRAME_MS
    }

    /// Time `t` in `[a, b]` where the voiced time from `a` reaches `frac` of the voiced time in
    /// `[a, b]`. Falls back to linear interpolation when the range has no voiced frames.
    pub fn at_voiced_fraction(&self, a: u64, b: u64, frac: f64) -> u64 {
        let frac = frac.clamp(0.0, 1.0);
        let total = self.voiced_ms(a, b);
        if b <= a || total == 0 {
            return a + ((b.saturating_sub(a)) as f64 * frac).round() as u64;
        }
        let target = (total as f64 * frac).round() as u64;
        let mut acc = 0u64;
        let mut f = Self::frame(a);
        let fb = Self::frame(b).min(self.voiced.len());
        while f < fb {
            if self.voiced[f] {
                if acc + FRAME_MS >= target {
                    let within = target - acc;
                    return (f as u64 * FRAME_MS + within).clamp(a, b);
                }
                acc += FRAME_MS;
            }
            f += 1;
        }
        b
    }

    /// Latest voice onset (an unvoiced frame followed by a voiced one) inside `[from, to]`.
    pub fn last_onset(&self, from: u64, to: u64) -> Option<u64> {
        let (fa, fb) = (
            Self::frame(from).max(1),
            (Self::frame(to) + 1).min(self.voiced.len()),
        );
        (fa..fb)
            .rev()
            .find(|&f| self.voiced[f] && !self.voiced[f - 1])
            .map(|f| f as u64 * FRAME_MS)
    }

    /// Start of the first voiced frame inside `[from, to)`, if any.
    pub fn first_voiced(&self, from: u64, to: u64) -> Option<u64> {
        let (fa, fb) = (Self::frame(from), Self::frame(to).min(self.voiced.len()));
        (fa..fb)
            .find(|&f| self.voiced[f])
            .map(|f| (f as u64 * FRAME_MS).max(from))
    }

    /// Start of the first unvoiced run of at least `min_ms` inside `[from, to)`, if any.
    pub fn silence_start(&self, from: u64, to: u64, min_ms: u64) -> Option<u64> {
        let need = (min_ms / FRAME_MS).max(1) as usize;
        let (mut f, fb) = (Self::frame(from), Self::frame(to).min(self.voiced.len()));
        while f < fb {
            if !self.voiced[f] {
                let start = f;
                while f < self.voiced.len() && !self.voiced[f] {
                    f += 1;
                }
                if f - start >= need {
                    return Some(start as u64 * FRAME_MS);
                }
            } else {
                f += 1;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_voiced_frame() {
        let mut samples = vec![0.0f32; 16_000];
        samples.extend((0..16_000).map(|i| (i as f32 * 0.05).sin() * 0.5));
        let vad = Vad::detect(&samples, 16_000);
        let t = vad.first_voiced(0, 2_000).unwrap();
        assert!((980..=1_020).contains(&t), "{t}");
        assert_eq!(vad.first_voiced(0, 900), None);
        let o = vad.last_onset(0, 3_000).unwrap();
        assert!((980..=1_020).contains(&o), "{o}");
        assert_eq!(vad.last_onset(1_200, 3_000), None);
    }

    fn tone_with_gap() -> Vec<f32> {
        // 1 s tone, 1 s silence, 1 s tone at 16 kHz.
        let sr = 16_000;
        let mut v = Vec::new();
        for i in 0..sr {
            v.push((i as f32 * 0.05).sin() * 0.5);
        }
        v.extend(std::iter::repeat_n(0.0, sr));
        for i in 0..sr {
            v.push((i as f32 * 0.05).sin() * 0.5);
        }
        v
    }

    #[test]
    fn detects_gap() {
        let vad = Vad::detect(&tone_with_gap(), 16_000);
        assert!(vad.is_voiced(500));
        assert!(!vad.is_voiced(1500));
        assert!(vad.is_voiced(2500));
        assert_eq!(vad.voiced_ms(0, 3000), 2000);
        assert_eq!(vad.silence_start(0, 3000, 300), Some(1000));
    }

    #[test]
    fn voiced_fraction_skips_silence() {
        let vad = Vad::detect(&tone_with_gap(), 16_000);
        // Halfway through the voiced time of [0, 3000) is the end of the first tone.
        let t = vad.at_voiced_fraction(0, 3000, 0.5);
        assert!((980..=1020).contains(&t), "{t}");
        let t = vad.at_voiced_fraction(0, 3000, 0.75);
        assert!((2480..=2520).contains(&t), "{t}");
    }
}
