//! Where singing starts and stops, from the level of an isolated vocal stem.
//!
//! The recognizer places a line within a few hundred milliseconds. By ear, a line starts where the
//! voice has just dipped (a breath, a consonant) and rises into the first syllable, also in the
//! middle of continuous singing. That dip is visible in the level of the stem.

/// Milliseconds per level value.
const STEP_MS: u64 = 10;
/// Quietest level kept, in dB below the loud parts: deeper silence tells nothing more.
const FLOOR_DB: f32 = -45.0;

/// Level of a vocal stem in dB relative to its loud parts (95th percentile).
#[derive(Clone, Debug)]
pub struct VoiceLevel {
    db: Vec<f32>,
    /// Running sum of `db`, for means over any range.
    sum: Vec<f64>,
}

impl VoiceLevel {
    pub fn new(samples: &[f32], sample_rate: u32) -> Self {
        let step = (sample_rate as u64 * STEP_MS / 1000).max(1) as usize;
        let power: Vec<f32> = samples
            .chunks_exact(step)
            .map(|c| c.iter().map(|s| s * s).sum::<f32>() / step as f32)
            .collect();
        let n = power.len();
        let raw: Vec<f32> = (0..n)
            .map(|i| {
                let near = &power[i.saturating_sub(1)..(i + 2).min(n)];
                10.0 * (near.iter().sum::<f32>() / near.len() as f32 + 1e-10).log10()
            })
            .collect();
        let mut sorted = raw.clone();
        sorted.sort_by(f32::total_cmp);
        let loud = sorted
            .get((n.saturating_sub(1) as f32 * 0.95) as usize)
            .copied()
            .unwrap_or(0.0);
        let db: Vec<f32> = raw.iter().map(|d| (d - loud).max(FLOOR_DB)).collect();
        let mut sum = Vec::with_capacity(n + 1);
        let mut acc = 0.0f64;
        sum.push(acc);
        for d in &db {
            acc += *d as f64;
            sum.push(acc);
        }
        Self { db, sum }
    }

    /// Mean level of the values `[at + a, at + b)`.
    fn mean(&self, at: usize, a: i64, b: i64) -> f32 {
        let (lo, hi) = ((at as i64 + a) as usize, (at as i64 + b) as usize);
        ((self.sum[hi] - self.sum[lo]) / (hi - lo) as f64) as f32
    }

    /// The dip before a syllable nearest to `expected` ms, inside `[from, to]`. `None` when that
    /// range is too small or too close to either end of the song.
    pub fn onset_near(&self, expected: u64, from: u64, to: u64, prior: Prior) -> Option<u64> {
        let lo = from.max(expected.saturating_sub(3 * prior.before_ms)) / STEP_MS;
        let hi = to.min(expected + 3 * prior.after_ms) / STEP_MS;
        let lo = (lo as usize).max(CONTEXT);
        let hi = (hi as usize + 1).min(self.db.len().saturating_sub(CONTEXT));
        let score = |i: usize| {
            let dip = self.mean(i, -2, 2);
            let rise = (self.mean(i, 3, 15) - dip).clamp(0.0, 20.0);
            let fall = (self.mean(i, -15, -4) - dip).clamp(0.0, 12.0);
            let off = i as f32 * STEP_MS as f32 - expected as f32;
            let spread = if off < 0.0 {
                prior.before_ms
            } else {
                prior.after_ms
            };
            let off = off / spread as f32;
            rise + FALL_WEIGHT * fall - prior.cost * off * off
        };
        (lo..hi)
            .max_by(|&a, &b| score(a).total_cmp(&score(b)).then(b.cmp(&a)))
            .map(|i| i as u64 * STEP_MS)
    }

    /// Where the voice that sings at `from` stops: the start of the first pause of at least
    /// [`PAUSE_MS`] before `to`, or the last sound before `to`. `None` when there is no voice.
    pub fn end_after(&self, from: u64, to: u64) -> Option<u64> {
        let (lo, hi) = (from / STEP_MS, (to / STEP_MS).min(self.db.len() as u64));
        let mut last = None;
        for i in lo..hi {
            if self.db[i as usize] > QUIET_DB {
                last = Some(i);
            } else if last.is_some_and(|l| (i - l) * STEP_MS >= PAUSE_MS) {
                break;
            }
        }
        last.map(|l| (l + 1) * STEP_MS)
    }
}

/// How far a syllable may be from where it is expected.
#[derive(Clone, Copy, Debug)]
pub struct Prior {
    /// Spread towards earlier and later times; three times this is the limit.
    before_ms: u64,
    after_ms: u64,
    /// Cost in dB at one spread.
    cost: f32,
}

impl Prior {
    /// Around a start found by the recognizer.
    pub const RECOGNIZED: Self = Self {
        before_ms: 120,
        after_ms: 120,
        cost: 5.0,
    };
    /// Around a start found by the forced aligner, which is rarely early.
    pub const ALIGNED: Self = Self {
        before_ms: 180,
        after_ms: 60,
        cost: 8.0,
    };
}

/// Values needed on both sides of a candidate.
const CONTEXT: usize = 15;
// This and the priors were chosen on all benchmark songs together (docs/HISTORY.md, "Line timing on
// the vocal stem" and "Forced alignment"); the result changes little around these values.
const FALL_WEIGHT: f32 = 0.7;
/// Below this the stem holds only breath and leftovers of the band.
const QUIET_DB: f32 = -28.0;
/// Shorter pauses are consonants or breaths inside a phrase.
const PAUSE_MS: u64 = 500;

#[cfg(test)]
mod tests {
    use super::*;

    /// 1 kHz-rate "stem" whose level is given per 100 ms.
    fn stem(levels: &[f32]) -> VoiceLevel {
        let samples: Vec<f32> = levels.iter().flat_map(|&l| [l; 100]).collect();
        VoiceLevel::new(&samples, 1000)
    }

    #[test]
    fn onset_is_the_dip_before_the_rise() {
        // Continuous singing with a short dip at 1.0-1.1 s.
        let mut l = vec![0.5; 20];
        l[10] = 0.05;
        let at = stem(&l)
            .onset_near(1200, 0, 2000, Prior::RECOGNIZED)
            .unwrap();
        assert!((1000..=1100).contains(&at), "{at}");
        // Outside the allowed range it is not used.
        assert!(
            stem(&l)
                .onset_near(1200, 1150, 2000, Prior::RECOGNIZED)
                .unwrap()
                >= 1150
        );
        // A steady level keeps the expected time.
        assert_eq!(
            stem(&[0.5; 20]).onset_near(1000, 0, 2000, Prior::RECOGNIZED),
            Some(1000)
        );
    }

    #[test]
    fn voice_end_ignores_short_pauses() {
        let mut l = vec![0.5; 30];
        l[8..10].fill(0.0); // 200 ms: still the same phrase
        l[15..25].fill(0.0);
        assert!((1490..=1520).contains(&stem(&l).end_after(500, 3000).unwrap()));
        assert_eq!(stem(&l).end_after(1600, 2400), None);
    }

    #[test]
    fn empty_audio_has_no_onsets() {
        let v = VoiceLevel::new(&[], 16_000);
        assert_eq!(v.onset_near(0, 0, 1000, Prior::RECOGNIZED), None);
        assert_eq!(v.end_after(0, 1000), None);
    }
}
