//! Real-time spectrum analysis of the PCM captured by [`crate::tap::Tap`].

use crate::tap::SAMPLE_RATE;
use rustfft::{Fft, FftPlanner, num_complex::Complex};
use std::sync::Arc;

pub const FFT_SIZE: usize = 4096;
const MIN_HZ: f32 = 35.0;
const MAX_HZ: f32 = 16_000.0;
const FLOOR_DB: f32 = -62.0;

/// Named in the config as on screen (see `label`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    #[serde(rename = "spectrum")]
    Bars,
    #[serde(rename = "mirror")]
    Mirror,
    #[serde(rename = "oscilloscope")]
    Wave,
    #[serde(rename = "cats")]
    Cats,
}

impl Mode {
    pub fn next(self) -> Self {
        match self {
            Self::Bars => Self::Mirror,
            Self::Mirror => Self::Wave,
            Self::Wave => Self::Cats,
            Self::Cats => Self::Bars,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Bars => "spectrum",
            Self::Mirror => "mirror",
            Self::Wave => "oscilloscope",
            Self::Cats => "cats",
        }
    }
}

pub struct Analyzer {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    buf: Vec<Complex<f32>>,
    pub samples: Vec<f32>,
    /// Smoothed band levels in 0..=1.
    pub bands: Vec<f32>,
    /// Falling peak markers in 0..=1.
    pub peaks: Vec<f32>,
    /// Smoothed RMS loudness in 0..=1.
    pub level: f32,
    /// 1 on a beat, falling back to 0 (from the low end of the signal).
    pub pulse: f32,
    bass_avg: f32,
    since_beat: u32,
    /// Beats found so far.
    pub beats: u64,
    /// Beats a second, smoothed; 0 without a beat.
    pub tempo: f32,
    pub active: bool,
    /// Sample rate of `samples`, in Hz.
    pub sample_rate: f32,
}

impl Default for Analyzer {
    fn default() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(FFT_SIZE);
        let window = (0..FFT_SIZE)
            .map(|i| {
                0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (FFT_SIZE - 1) as f32).cos()
            })
            .collect();
        Self {
            fft,
            window,
            buf: vec![Complex::default(); FFT_SIZE],
            samples: vec![0.0; FFT_SIZE],
            bands: Vec::new(),
            peaks: Vec::new(),
            level: 0.0,
            pulse: 0.0,
            bass_avg: 0.0,
            since_beat: 0,
            beats: 0,
            tempo: 0.0,
            active: false,
            sample_rate: SAMPLE_RATE,
        }
    }
}

impl Analyzer {
    /// A beat is a jump in bass energy over its recent average, at most about
    /// four a second.
    fn detect_beat(&mut self) {
        let frame = (self.sample_rate / 30.0) as usize;
        let start = self.samples.len().saturating_sub(frame * 2);
        // One-pole low-pass at ~150 Hz; the first half warms it up.
        let k = 1.0 - (-std::f32::consts::TAU * 150.0 / self.sample_rate).exp();
        let (mut low, mut energy, mut n) = (0.0f32, 0.0f32, 0u32);
        for (i, s) in self.samples[start..].iter().enumerate() {
            low += (s - low) * k;
            if i >= frame {
                energy += low * low;
                n += 1;
            }
        }
        let bass = (energy / n.max(1) as f32).sqrt();
        self.since_beat += 1;
        if self.bass_avg == 0.0 {
            // Starting to play is not a beat.
            self.bass_avg = bass;
        }
        if bass > 0.01 && bass > self.bass_avg * 1.4 && self.since_beat >= 8 {
            // Frames are 1/30 s apart; ignore gaps too long to be a beat.
            if self.since_beat <= 45 {
                let rate = 30.0 / self.since_beat as f32;
                self.tempo += (rate - self.tempo) * 0.25;
            }
            self.pulse = 1.0;
            self.since_beat = 0;
            self.beats += 1;
        } else {
            self.pulse *= 0.88;
            if self.since_beat > 60 {
                self.tempo *= 0.97;
            }
        }
        self.bass_avg += (bass - self.bass_avg) * 0.06;
    }

    /// Recompute `n` bands. Call once per frame after filling `self.samples`
    /// (or with `has_audio == false` to let everything fall to zero).
    pub fn update(&mut self, n: usize, has_audio: bool) {
        if self.bands.len() != n {
            self.bands = vec![0.0; n];
            self.peaks = vec![0.0; n];
        }
        self.active = has_audio;
        if n == 0 {
            return;
        }

        let mut target = vec![0.0f32; n];
        if has_audio {
            for (i, (s, w)) in self.samples.iter().zip(&self.window).enumerate() {
                self.buf[i] = Complex::new(s * w, 0.0);
            }
            self.fft.process(&mut self.buf);

            let bin_hz = self.sample_rate / FFT_SIZE as f32;
            let half = FFT_SIZE / 2;
            // Normalise so a full-scale sine reads ~0 dB (Hann window halves amplitude).
            let norm = 2.0 / (FFT_SIZE as f32 * 0.5);
            let ratio = (MAX_HZ / MIN_HZ).powf(1.0 / n as f32);
            for (b, t) in target.iter_mut().enumerate() {
                let lo = MIN_HZ * ratio.powi(b as i32);
                let hi = lo * ratio;
                let lo_bin = ((lo / bin_hz).floor() as usize).clamp(1, half - 1);
                let hi_bin = ((hi / bin_hz).ceil() as usize).clamp(lo_bin + 1, half);
                let mag = self.buf[lo_bin..hi_bin]
                    .iter()
                    .map(|c| c.norm())
                    .fold(0.0f32, f32::max)
                    * norm;
                // Gentle tilt so highs are not drowned out by bass energy.
                let tilt = 1.0 + 3.0 * (b as f32 / n as f32);
                let db = 20.0 * (mag * tilt).max(1e-9).log10();
                *t = ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0);
            }
            let rms = (self.samples.iter().map(|s| s * s).sum::<f32>() / FFT_SIZE as f32).sqrt();
            self.level += ((rms * 3.0).min(1.0) - self.level) * 0.3;
            self.detect_beat();
        } else {
            self.pulse *= 0.85;
            self.tempo = 0.0;
            self.bass_avg = 0.0;
            self.samples.fill(0.0);
            self.level *= 0.85;
        }

        for (i, &t) in target.iter().enumerate() {
            let cur = self.bands[i];
            // Fast attack, gravity-like release.
            self.bands[i] = if t > cur {
                cur + (t - cur) * 0.65
            } else {
                (cur - 0.035).max(t)
            };
            self.peaks[i] = if self.bands[i] >= self.peaks[i] {
                self.bands[i]
            } else {
                (self.peaks[i] - 0.012).max(0.0)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_peaks_in_the_right_band() {
        let mut a = Analyzer::default();
        let hz = 1000.0;
        for (i, s) in a.samples.iter_mut().enumerate() {
            *s = (2.0 * std::f32::consts::PI * hz * i as f32 / SAMPLE_RATE).sin() * 0.8;
        }
        for _ in 0..20 {
            a.update(32, true);
        }
        let loudest = a
            .bands
            .iter()
            .enumerate()
            .max_by(|x, y| x.1.total_cmp(y.1))
            .unwrap()
            .0;
        let ratio = (MAX_HZ / MIN_HZ).powf(1.0 / 32.0);
        let expected = ((hz / MIN_HZ).ln() / ratio.ln()) as usize;
        assert!(
            (loudest as i32 - expected as i32).abs() <= 1,
            "loudest={loudest} expected={expected}"
        );
    }

    #[test]
    fn silence_decays_to_zero() {
        let mut a = Analyzer {
            bands: vec![1.0; 8],
            peaks: vec![1.0; 8],
            ..Default::default()
        };
        for _ in 0..200 {
            a.update(8, false);
        }
        assert!(a.bands.iter().all(|&b| b == 0.0));
    }

    #[test]
    fn finds_beats_in_a_kick_pattern_only() {
        let count = |kicks: bool| {
            let mut a = Analyzer::default();
            let (rate, hop) = (a.sample_rate, (a.sample_rate / 30.0) as usize);
            // 120 bpm for 10 s: a 60 Hz thump every half second over a steady tone.
            let signal: Vec<f32> = (0..(rate * 10.0) as usize)
                .map(|i| {
                    let t = i as f32 / rate;
                    let tone = 0.05 * (std::f32::consts::TAU * 440.0 * t).sin();
                    let k = t % 0.5;
                    let thump = 0.6 * (-k * 18.0).exp() * (std::f32::consts::TAU * 60.0 * k).sin();
                    tone + if kicks { thump } else { 0.0 }
                })
                .collect();
            let mut beats = 0;
            for end in (FFT_SIZE..signal.len()).step_by(hop) {
                a.samples.copy_from_slice(&signal[end - FFT_SIZE..end]);
                a.update(16, true);
                beats += (a.pulse == 1.0) as u32;
            }
            (beats, a.tempo)
        };
        let (beats, tempo) = count(true);
        assert!((17..=21).contains(&beats), "20 kicks, found {beats}");
        assert!(
            (1.8..2.2).contains(&tempo),
            "120 bpm is 2 a second, got {tempo}"
        );
        assert_eq!(count(false), (0, 0.0));
    }
}
