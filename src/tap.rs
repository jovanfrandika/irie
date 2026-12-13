//! A short, timestamped history of the audio signal that's playing, shared
//! between the code that captures it and the visualizers that draw it.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SAMPLE_RATE: f32 = 44_100.0;

struct Chunk {
    at: Instant,
    mono: Vec<f32>,
}

/// A short, timestamped history of the mono PCM signal.
#[derive(Clone)]
pub struct Tap {
    inner: Arc<Mutex<VecDeque<Chunk>>>,
    rate: Arc<std::sync::atomic::AtomicU32>,
    /// Chunks queued in the output after the point we capture from.
    queued_chunks: f32,
}

impl Tap {
    pub fn new(rate: u32, queued_chunks: f32) -> Self {
        Self {
            inner: Arc::default(),
            rate: Arc::new(std::sync::atomic::AtomicU32::new(rate)),
            queued_chunks,
        }
    }

    /// A tap fed with what's already playing (e.g. captured output).
    pub fn realtime(rate: u32) -> Self {
        Self::new(rate, 0.0)
    }

    pub fn rate(&self) -> f32 {
        self.rate.load(std::sync::atomic::Ordering::Relaxed) as f32
    }

    pub fn set_rate(&self, rate: u32) {
        self.rate.store(rate, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn push_mono(&self, mono: Vec<f32>) {
        let mut q = self.inner.lock().unwrap();
        q.push_back(Chunk {
            at: Instant::now(),
            mono,
        });
        while q.len() > 400 {
            q.pop_front();
        }
    }

    /// Fill `out` with the most recent `out.len()` samples that are audible
    /// right now (compensating for the sink's buffer). Returns false if there
    /// is no recent audio (paused / stopped).
    pub fn snapshot(&self, out: &mut [f32]) -> bool {
        let q = self.inner.lock().unwrap();
        let Some(last) = q.back() else { return false };
        let chunk_secs = last.mono.len() as f32 / self.rate();
        let delay = Duration::from_secs_f32((chunk_secs * self.queued_chunks).min(1.5));
        let now = Instant::now();
        if now.duration_since(last.at) > delay + Duration::from_millis(400) {
            return false; // nothing written for a while: silence
        }
        let target = now.checked_sub(delay).unwrap_or(now);
        // Last chunk written at or before `target` is the one playing now.
        let end = q.iter().rposition(|c| c.at <= target).unwrap_or(0);
        let mut filled = out.len();
        for c in q.iter().take(end + 1).rev() {
            for &s in c.mono.iter().rev() {
                if filled == 0 {
                    return true;
                }
                filled -= 1;
                out[filled] = s;
            }
        }
        out[..filled].fill(0.0);
        true
    }
}
