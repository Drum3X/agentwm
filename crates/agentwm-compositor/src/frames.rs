//! How long frames take, per screen, while asked to record (`agentwm msg frame-stats`).

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use agentwm_ipc::FrameStatsInfo;

const KEPT: usize = 2000;

#[derive(Default)]
pub struct Frames {
    pub recording: bool,
    screens: HashMap<String, Vec<(Instant, Duration)>>,
    vblanks: HashMap<String, Vec<Instant>>,
}

impl Frames {
    /// A frame of `output` that started at `at` and took `took` until the GPU finished it.
    pub fn record(&mut self, output: &str, at: Instant, took: Duration) {
        if !self.recording {
            return;
        }
        let frames = self.screens.entry(output.to_string()).or_default();
        if frames.len() == KEPT {
            frames.remove(0);
        }
        frames.push((at, took));
    }

    /// A frame of `output` was shown at `at`.
    pub fn shown(&mut self, output: &str, at: Instant) {
        if self.recording {
            self.vblanks.entry(output.to_string()).or_default().push(at);
        }
    }

    pub fn start(&mut self) {
        self.recording = true;
        self.screens.clear();
        self.vblanks.clear();
    }

    /// What was recorded since `start`, and recording stops.
    pub fn stop(&mut self) -> Vec<FrameStatsInfo> {
        self.recording = false;
        let mut out: Vec<FrameStatsInfo> = self
            .screens
            .drain()
            .map(|(output, frames)| {
                let shown = self.vblanks.remove(&output).unwrap_or_default();
                stats(output, &frames, &shown)
            })
            .collect();
        out.sort_by(|a, b| a.output.cmp(&b.output));
        out
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn stats(output: String, frames: &[(Instant, Duration)], shown: &[Instant]) -> FrameStatsInfo {
    let mut flips: Vec<f64> = shown
        .windows(2)
        .map(|w| ms(w[1] - w[0]))
        .filter(|g| *g < 500.0)
        .collect();
    let mut took: Vec<f64> = frames.iter().map(|f| ms(f.1)).collect();
    // Frames closer than half a second apart are one stretch of drawing; the gaps between
    // stretches are left out of the intervals.
    let mut gaps: Vec<f64> = frames
        .windows(2)
        .map(|w| ms(w[1].0 - w[0].0))
        .filter(|g| *g < 500.0)
        .collect();
    let at = |v: &mut Vec<f64>, q: f64| {
        if v.is_empty() {
            return 0.0;
        }
        v.sort_by(f64::total_cmp);
        v[((v.len() - 1) as f64 * q).round() as usize]
    };
    let mean = |v: &[f64]| {
        if v.is_empty() {
            0.0
        } else {
            v.iter().sum::<f64>() / v.len() as f64
        }
    };
    FrameStatsInfo {
        output,
        frames: frames.len(),
        draw_ms_mean: mean(&took),
        draw_ms_p95: at(&mut took, 0.95),
        draw_ms_max: at(&mut took, 1.0),
        interval_ms_mean: mean(&gaps),
        interval_ms_p95: at(&mut gaps, 0.95),
        interval_ms_p50: at(&mut gaps, 0.5),
        interval_ms_max: at(&mut gaps, 1.0),
        shown_ms_mean: mean(&flips),
        shown_ms_p50: at(&mut flips, 0.5),
        shown_ms_p95: at(&mut flips, 0.95),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_counted_only_while_recording_and_gaps_between_stretches_are_left_out() {
        let mut f = Frames::default();
        let t = Instant::now();
        f.record("A", t, Duration::from_millis(1));
        f.start();
        for i in 0..10 {
            f.record(
                "A",
                t + Duration::from_millis(16 * i),
                Duration::from_millis(2 + i),
            );
        }
        f.record("A", t + Duration::from_secs(5), Duration::from_millis(3));
        f.shown("A", t);
        f.shown("A", t + Duration::from_millis(7));
        let s = f.stop();
        assert!((s[0].shown_ms_mean - 7.0).abs() < 0.01);

        assert_eq!(s[0].frames, 11);
        assert!((s[0].interval_ms_mean - 16.0).abs() < 0.01);
        assert!((s[0].draw_ms_max - 11.0).abs() < 0.01);
        f.record("A", t, Duration::from_millis(1));
        assert!(f.stop().is_empty());
    }
}
