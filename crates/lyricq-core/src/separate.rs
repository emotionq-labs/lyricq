//! Vocal separation with the KUIELab MDX-Net vocals model (ONNX, MIT), run on the CPU by tract.
//!
//! Follows the reference inference of `kuielab/mdx-net-submission` (`predict_blend.py`, MDX part
//! only): stereo 44.1 kHz audio is cut into overlapping chunks, each chunk goes through an STFT
//! (n_fft 6144, hop 1024, 256 frames, lowest 2048 bins), the network predicts the vocal
//! spectrogram, and an inverse STFT gives the vocal waveform. Chunks run in parallel.
use crate::align::ProgressFn;
use crate::audio::{self, Multi};
use crate::error::{Error, Result};
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tract_onnx::prelude::*;

/// Sample rate the model was trained on.
pub const SAMPLE_RATE: u32 = 44_100;
const N_FFT: usize = 6144;
const HOP: usize = 1024;
const DIM_F: usize = 2048;
const DIM_T: usize = 256;
/// Samples per model chunk.
const CHUNK: usize = HOP * (DIM_T - 1);
/// Samples dropped at each chunk edge (the STFT edges are unreliable).
const TRIM: usize = N_FFT / 2;
/// Useful samples per chunk.
const GEN: usize = CHUNK - 2 * TRIM;

type Plan = Arc<TypedRunnableModel>;
/// Separated chunks produced by one worker: chunk index and its two channels.
type WorkerOutput = Result<Vec<(usize, [Vec<f32>; 2])>>;

pub struct Separator {
    plan: Plan,
    window: Arc<Vec<f32>>,
    threads: usize,
}

impl Separator {
    /// Load and optimize the ONNX model.
    pub fn load(path: &Path) -> Result<Self> {
        let err = |e: TractError| Error::Model(format!("{}: {e}", path.display()));
        let plan = tract_onnx::onnx()
            .model_for_path(path)
            .map_err(err)?
            .with_input_fact(0, f32::fact([1, 4, DIM_F, DIM_T]).into())
            .map_err(err)?
            .into_optimized()
            .map_err(err)?
            .into_runnable()
            .map_err(err)?;
        // Periodic Hann window, as torch.hann_window(periodic=True).
        let window = (0..N_FFT)
            .map(|n| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * n as f32 / N_FFT as f32).cos())
            .collect();
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        Ok(Self {
            plan,
            window: Arc::new(window),
            threads,
        })
    }

    /// Limit the number of worker threads (default: all cores).
    pub fn set_threads(&mut self, threads: usize) {
        self.threads = threads.max(1);
    }

    /// Vocal stem of `audio`, as 44.1 kHz stereo (other rates and channel counts are converted).
    pub fn vocals(&self, audio: &Multi, progress: ProgressFn) -> Result<Multi> {
        let audio = audio::resample_multi(&audio.clone().to_stereo(), SAMPLE_RATE)?;
        let n = audio.frames();
        let pad = GEN - n % GEN;
        let chunks = (n + pad) / GEN;
        let padded: Vec<Vec<f32>> = audio
            .channels
            .iter()
            .map(|c| {
                let mut p = vec![0.0f32; TRIM + n + pad + TRIM];
                p[TRIM..TRIM + n].copy_from_slice(c);
                p
            })
            .collect();

        let next = AtomicUsize::new(0);
        let done = AtomicUsize::new(0);
        let workers = self.threads.min(chunks).max(1);
        let results: Vec<WorkerOutput> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    s.spawn(|| {
                        let mut stft = Stft::new(self.window.clone());
                        let mut out = Vec::new();
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            if i >= chunks {
                                break;
                            }
                            let at = i * GEN;
                            let seg = [&padded[0][at..at + CHUNK], &padded[1][at..at + CHUNK]];
                            out.push((i, self.run_chunk(&mut stft, seg)?));
                            let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                            progress(d as f32 * 100.0 / chunks as f32);
                        }
                        Ok(out)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| Err(Error::Other("separation worker panicked".into())))
                })
                .collect()
        });

        let mut channels = vec![vec![0.0f32; chunks * GEN]; 2];
        for r in results {
            for (i, y) in r? {
                for (c, part) in y.iter().enumerate() {
                    channels[c][i * GEN..(i + 1) * GEN].copy_from_slice(part);
                }
            }
        }
        for c in &mut channels {
            c.truncate(n);
        }
        Ok(Multi {
            sample_rate: SAMPLE_RATE,
            channels,
        })
    }

    /// Separate one chunk; returns the `GEN` useful samples per channel.
    fn run_chunk(&self, stft: &mut Stft, seg: [&[f32]; 2]) -> Result<[Vec<f32>; 2]> {
        let mut input = tract_ndarray::Array4::<f32>::zeros((1, 4, DIM_F, DIM_T));
        for (c, x) in seg.iter().enumerate() {
            stft.forward(x, |t, k, z| {
                input[[0, 2 * c, k, t]] = z.re;
                input[[0, 2 * c + 1, k, t]] = z.im;
            });
        }
        let err = |e: TractError| Error::Model(format!("separation model: {e}"));
        let out = self
            .plan
            .run(tvec!(input.into_tensor().into()))
            .map_err(err)?;
        let view = out[0].to_plain_array_view::<f32>().map_err(err)?;
        if view.shape() != [1, 4, DIM_F, DIM_T] {
            return Err(Error::Model(format!(
                "separation model: unexpected output shape {:?}",
                view.shape()
            )));
        }
        let mut y: [Vec<f32>; 2] = Default::default();
        for (c, slot) in y.iter_mut().enumerate() {
            let wave = stft
                .inverse(|t, k| Complex32::new(view[[0, 2 * c, k, t]], view[[0, 2 * c + 1, k, t]]));
            *slot = wave[TRIM..CHUNK - TRIM].to_vec();
        }
        Ok(y)
    }
}

/// STFT / inverse STFT matching `torch.stft(center=True, pad_mode="reflect")` and `torch.istft`.
struct Stft {
    window: Arc<Vec<f32>>,
    r2c: Arc<dyn RealToComplex<f32>>,
    c2r: Arc<dyn ComplexToReal<f32>>,
    frame: Vec<f32>,
    spec: Vec<Complex32>,
    scratch_fwd: Vec<Complex32>,
    scratch_inv: Vec<Complex32>,
}

impl Stft {
    fn new(window: Arc<Vec<f32>>) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let r2c = planner.plan_fft_forward(N_FFT);
        let c2r = planner.plan_fft_inverse(N_FFT);
        Self {
            window,
            frame: r2c.make_input_vec(),
            spec: r2c.make_output_vec(),
            scratch_fwd: r2c.make_scratch_vec(),
            scratch_inv: c2r.make_scratch_vec(),
            r2c,
            c2r,
        }
    }

    /// STFT of one `CHUNK`-long segment; calls `put(frame, bin, value)` for the lowest `DIM_F` bins.
    fn forward(&mut self, x: &[f32], mut put: impl FnMut(usize, usize, Complex32)) {
        let half = (N_FFT / 2) as isize;
        let len = x.len() as isize;
        let reflect = |j: isize| -> usize {
            let j = if j < 0 { -j } else { j };
            (if j >= len { 2 * (len - 1) - j } else { j }) as usize
        };
        for t in 0..DIM_T {
            let start = (t * HOP) as isize - half;
            for (n, f) in self.frame.iter_mut().enumerate() {
                *f = x[reflect(start + n as isize)] * self.window[n];
            }
            // Lengths always match the plan, so the FFT cannot fail.
            let _ = self.r2c.process_with_scratch(
                &mut self.frame,
                &mut self.spec,
                &mut self.scratch_fwd,
            );
            for (k, z) in self.spec.iter().take(DIM_F).enumerate() {
                put(t, k, *z);
            }
        }
    }

    /// Inverse STFT from the lowest `DIM_F` bins (the rest are zero); returns `CHUNK` samples.
    fn inverse(&mut self, get: impl Fn(usize, usize) -> Complex32) -> Vec<f32> {
        let mut acc = vec![0.0f32; CHUNK + N_FFT];
        let mut wsum = vec![0.0f32; CHUNK + N_FFT];
        let scale = 1.0 / N_FFT as f32;
        for t in 0..DIM_T {
            for (k, z) in self.spec.iter_mut().enumerate() {
                *z = if k < DIM_F {
                    get(t, k)
                } else {
                    Complex32::new(0.0, 0.0)
                };
            }
            self.spec[0].im = 0.0;
            let _ = self.c2r.process_with_scratch(
                &mut self.spec,
                &mut self.frame,
                &mut self.scratch_inv,
            );
            let at = t * HOP;
            for n in 0..N_FFT {
                let w = self.window[n];
                acc[at + n] += self.frame[n] * scale * w;
                wsum[at + n] += w * w;
            }
        }
        let half = N_FFT / 2;
        (0..CHUNK)
            .map(|i| {
                let w = wsum[i + half];
                if w > 1e-8 {
                    acc[i + half] / w
                } else {
                    0.0
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_geometry_matches_reference() {
        assert_eq!(CHUNK, 261_120);
        assert_eq!(GEN, 254_976);
    }

    #[test]
    fn stft_round_trip_is_lossless_below_the_cutoff() {
        let window = (0..N_FFT)
            .map(|n| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * n as f32 / N_FFT as f32).cos())
            .collect();
        let mut stft = Stft::new(Arc::new(window));
        // 440 Hz + 1 kHz at 44.1 kHz: well below bin 2048 (~14.7 kHz).
        let x: Vec<f32> = (0..CHUNK)
            .map(|i| {
                let t = i as f32 / SAMPLE_RATE as f32;
                0.5 * (2.0 * std::f32::consts::PI * 440.0 * t).sin()
                    + 0.25 * (2.0 * std::f32::consts::PI * 1000.0 * t).sin()
            })
            .collect();
        let mut spec = vec![Complex32::new(0.0, 0.0); DIM_T * DIM_F];
        stft.forward(&x, |t, k, z| spec[t * DIM_F + k] = z);
        let y = stft.inverse(|t, k| spec[t * DIM_F + k]);
        // Only the middle is used (chunk edges are trimmed); the reflected edges carry content
        // above the cutoff that the model's band limit drops.
        let max_err = x[TRIM..CHUNK - TRIM]
            .iter()
            .zip(&y[TRIM..CHUNK - TRIM])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(max_err < 1e-3, "max error {max_err}");
    }
}
