//! SoundMimic's PCM conversion, activity-window detection and similarity score.
//!
//! The constants and scoring formula mirror the Java implementation found in
//! SoundMimic 1.0.2. Samples are mono `f32` in the range [-1, 1].

const ENVELOPE_POINTS: usize = 40;
const MIN_TARGET_RMS: f32 = 5.0e-4;
const MIN_TAKE_RMS: f32 = 1.0e-5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecordingScore {
    /// Final 0–100 similarity percentage.
    pub percent: f32,
    /// Combined envelope shape score (0–1).
    pub shape: f32,
    /// Duration similarity score (0–1).
    pub duration: f32,
    /// Zero-crossing/brightness similarity score (0–1).
    pub brightness: f32,
    /// True when no usable target activity was found.
    pub silent: bool,
}

impl RecordingScore {
    pub const fn silent() -> Self {
        Self {
            percent: 0.0,
            shape: 0.0,
            duration: 0.0,
            brightness: 0.0,
            silent: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    /// Normalized target snippet used as the reference/playback preview.
    pub target_preview: Vec<f32>,
    pub score: RecordingScore,
    /// True when the player's take had no activity, but the target did.
    pub take_was_silent: bool,
    /// True when the target audio did not contain detectable activity.
    pub target_missing: bool,
}

impl Analysis {
    /// Matches the original `Recording.passes` behavior.
    pub fn passes(&self, require_match: bool, threshold: f32) -> bool {
        if self.score.silent {
            return false;
        }
        if require_match {
            !self.target_missing && self.score.percent >= threshold
        } else {
            true
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Region {
    start: usize,
    end: usize,
}

impl Region {
    fn extract(&self, samples: &[f32], padding: usize) -> Vec<f32> {
        let start = self.start.saturating_sub(padding);
        let end = self.end.saturating_add(padding).min(samples.len());
        samples[start.min(samples.len())..end.max(start.min(samples.len()))].to_vec()
    }
}

#[derive(Debug)]
struct Feature {
    envelope: [f32; ENVELOPE_POINTS],
    seconds: f64,
    zcr: f64,
}

impl Feature {
    fn of(samples: &[f32], sample_rate: u32) -> Option<Self> {
        if sample_rate == 0 || samples.is_empty() {
            return None;
        }

        let mut max_abs = 0.0_f32;
        for &sample in samples {
            max_abs = max_abs.max(sample.abs());
        }

        let frame_size = (sample_rate as usize / 100).max(1);
        let hop = (sample_rate as usize / 400).max(1);
        let rms = frame_rms(samples, frame_size, hop)?;
        if rms.is_empty() {
            return None;
        }

        let mut envelope = [0.0_f32; ENVELOPE_POINTS];
        let mut envelope_max = 0.0_f32;
        for (index, point) in envelope.iter_mut().enumerate() {
            let position = index as f64 * (rms.len() - 1) as f64
                / (ENVELOPE_POINTS - 1) as f64;
            let left = position.floor() as usize;
            let right = (left + 1).min(rms.len() - 1);
            let fraction = position - left as f64;
            let interpolated = rms[left] as f64 * (1.0 - fraction)
                + rms[right] as f64 * fraction;
            *point = interpolated.sqrt() as f32;
            envelope_max = envelope_max.max(*point);
        }
        if envelope_max > 0.0 {
            for point in &mut envelope {
                *point /= envelope_max;
            }
        }

        let threshold = max_abs * 0.02;
        let mut sign = 0_i8;
        let mut crossings = 0_u64;
        for &sample in samples {
            if sample > threshold {
                // The Java implementation counts transitions between an
                // established negative/positive run, not the initial run.
                if sign < 0 {
                    crossings += 1;
                }
                sign = 1;
            } else if sample < -threshold {
                if sign > 0 {
                    crossings += 1;
                }
                sign = -1;
            }
        }

        let seconds = samples.len() as f64 / sample_rate as f64;
        if seconds <= 0.0 {
            return None;
        }
        Some(Self {
            envelope,
            seconds,
            zcr: crossings as f64 / seconds,
        })
    }
}

/// Converts little-endian signed PCM16 to normalized floating-point samples.
pub fn pcm16_to_float(pcm: &[u8]) -> Vec<f32> {
    pcm.chunks_exact(2)
        .map(|pair| {
            let value = i16::from_le_bytes([pair[0], pair[1]]);
            value as f32 / 32768.0
        })
        .collect()
}

/// Converts samples to little-endian PCM16, following Java's `Math.round` rule.
pub fn float_to_pcm16(samples: &[f32]) -> Vec<u8> {
    let mut pcm = Vec::with_capacity(samples.len() * 2);
    for &sample in samples {
        let scaled = sample.clamp(-1.0, 1.0) * 32767.0;
        // Java Math.round(float) is floor(value + 0.5), including negatives.
        let rounded = (scaled + 0.5).floor() as i32;
        let value = rounded.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        pcm.extend_from_slice(&value.to_le_bytes());
    }
    pcm
}

/// Returns the maximum absolute sample in each of `bins` equal-sized regions.
pub fn peaks(samples: &[f32], bins: usize) -> Vec<f32> {
    let bins = bins.max(1);
    let mut result = vec![0.0_f32; bins];
    if samples.is_empty() {
        return result;
    }
    for (index, peak) in result.iter_mut().enumerate() {
        let start = index * samples.len() / bins;
        let end = ((index + 1) * samples.len() / bins).max(start + 1);
        for &sample in samples.get(start..end.min(samples.len())).unwrap_or(&[]) {
            *peak = (*peak).max(sample.abs());
        }
    }
    result
}

/// Normalizes to a peak amplitude of 0.95 (unless already effectively silent).
pub fn normalize(samples: &[f32]) -> Vec<f32> {
    let max_abs = samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    if max_abs < 1.0e-4 {
        return samples.to_vec();
    }
    let gain = 0.95 / max_abs;
    samples.iter().map(|sample| sample * gain).collect()
}

/// Compares a captured take against the target sound.
///
/// Target audio is expected to already be decoded and converted to mono. The
/// capture and target can have different sample rates.
pub fn analyze(
    take: &[f32],
    take_rate: u32,
    target: &[f32],
    target_rate: u32,
) -> Analysis {
    let Some(target_region) = activity(target, target_rate, true) else {
        return Analysis {
            target_preview: Vec::new(),
            score: RecordingScore::silent(),
            take_was_silent: false,
            target_missing: false,
        };
    };

    let target_padding = (target_rate as usize * 3) / 100;
    let target_preview = normalize(&target_region.extract(target, target_padding));

    let Some(take_region) = activity(take, take_rate, false) else {
        return Analysis {
            target_preview,
            score: RecordingScore {
                percent: 0.0,
                shape: 0.0,
                duration: 0.0,
                brightness: 0.0,
                silent: false,
            },
            take_was_silent: true,
            target_missing: true,
        };
    };

    let Some(take_feature) = Feature::of(&take_region.extract(take, 0), take_rate) else {
        return Analysis {
            target_preview,
            score: RecordingScore::silent(),
            take_was_silent: true,
            target_missing: true,
        };
    };
    let Some(target_feature) = Feature::of(&target_region.extract(target, 0), target_rate) else {
        return Analysis {
            target_preview,
            score: RecordingScore::silent(),
            take_was_silent: false,
            target_missing: true,
        };
    };

    Analysis {
        target_preview,
        score: compare(&take_feature, &target_feature),
        take_was_silent: false,
        target_missing: false,
    }
}

fn activity(samples: &[f32], sample_rate: u32, target: bool) -> Option<Region> {
    if sample_rate == 0 {
        return None;
    }
    let frame_size = (sample_rate as usize / 100).max(1);
    let hop = (sample_rate as usize / 400).max(1);
    if samples.len() < frame_size {
        return None;
    }

    let rms = frame_rms(samples, frame_size, hop)?;
    if rms.is_empty() {
        return None;
    }
    let mut sorted = rms.clone();
    sorted.sort_by(f32::total_cmp);
    let peak = *sorted.last()?;
    let min_peak = if target { MIN_TARGET_RMS } else { MIN_TAKE_RMS };
    if !peak.is_finite() || peak < min_peak {
        return None;
    }
    let floor = sorted[sorted.len() / 8];

    if target && samples.len() >= sample_rate as usize / 5 && peak < floor * 1.5 {
        let max_abs = samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        if max_abs > peak * 2.8 {
            return None;
        }
    }

    let threshold = (peak * 0.08).max((floor * 1.8).min(peak * 0.55));
    let gap_frames = (sample_rate as usize / 4) / hop;
    let mut start = None;
    let mut last = None;

    for (index, &value) in rms.iter().enumerate() {
        if value < threshold {
            continue;
        }
        if target && value < peak * 0.3 {
            if start.is_none() {
                continue;
            }
            if let Some(last_index) = last {
                if index.saturating_sub(last_index) > gap_frames {
                    break;
                }
            }
        }
        if start.is_none() {
            start = Some(index);
        }
        last = Some(index);
    }

    let mut start = start?;
    let last = last?;
    while start > 0 && rms[start - 1] >= threshold {
        start -= 1;
    }

    let start_sample = (start * hop).min(samples.len() - frame_size);
    let end_sample = (last * hop + frame_size).min(samples.len());
    Some(Region {
        start: start_sample,
        end: end_sample.max(start_sample),
    })
}

fn frame_rms(samples: &[f32], frame_size: usize, hop: usize) -> Option<Vec<f32>> {
    if frame_size == 0 || hop == 0 || samples.len() < frame_size {
        return None;
    }
    let count = 1 + (samples.len() - frame_size + hop - 1) / hop;
    let mut out = Vec::with_capacity(count);
    for frame in 0..count {
        let start = (frame * hop).min(samples.len() - frame_size);
        let slice = &samples[start..start + frame_size];
        let mut sum = 0.0_f64;
        let mut square_sum = 0.0_f64;
        for &sample in slice {
            let sample = sample as f64;
            sum += sample;
            square_sum += sample * sample;
        }
        let mean = sum / frame_size as f64;
        let variance = (square_sum / frame_size as f64 - mean * mean).max(0.0);
        out.push(variance.sqrt() as f32);
    }
    Some(out)
}

fn compare(a: &Feature, b: &Feature) -> RecordingScore {
    let mae = a
        .envelope
        .iter()
        .zip(b.envelope.iter())
        .map(|(x, y)| (*x - *y).abs() as f64)
        .sum::<f64>()
        / ENVELOPE_POINTS as f64;
    let correlation = pearson(&a.envelope, &b.envelope);
    let shape = 0.5 * clamp01(1.0 - mae * 1.6) + 0.5 * clamp01(correlation);

    let duration = (a.seconds.min(b.seconds) / a.seconds.max(b.seconds)).powf(0.6);
    let max_zcr = a.zcr.max(b.zcr);
    let brightness = if max_zcr == 0.0 {
        1.0
    } else {
        (a.zcr.min(b.zcr) / max_zcr).sqrt()
    };

    let combined = 0.55 * shape + 0.25 * duration + 0.20 * brightness;
    let percent = clamp01((combined - 0.12) / 0.88) * 100.0;
    RecordingScore {
        percent: percent as f32,
        shape: shape as f32,
        duration: duration as f32,
        brightness: brightness as f32,
        silent: false,
    }
}

fn pearson(a: &[f32], b: &[f32]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mean_a = a.iter().map(|&v| v as f64).sum::<f64>() / a.len() as f64;
    let mean_b = b.iter().map(|&v| v as f64).sum::<f64>() / b.len() as f64;
    let mut covariance = 0.0;
    let mut variance_a = 0.0;
    let mut variance_b = 0.0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        let dx = x as f64 - mean_a;
        let dy = y as f64 - mean_b;
        covariance += dx * dy;
        variance_a += dx * dx;
        variance_b += dy * dy;
    }
    if variance_a == 0.0 && variance_b == 0.0 {
        return 1.0;
    }
    if variance_a == 0.0 || variance_b == 0.0 {
        return 0.0;
    }
    covariance / (variance_a * variance_b).sqrt()
}

fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm_round_trip_is_little_endian() {
        let input = [-1.0, -0.5, 0.0, 0.5, 1.0];
        let bytes = float_to_pcm16(&input);
        assert_eq!(bytes.len(), 10);
        let decoded = pcm16_to_float(&bytes);
        assert_eq!(decoded.len(), input.len());
        assert!((decoded[2]).abs() < 1.0e-6);
        assert!(decoded[0] <= -0.99 && decoded[4] > 0.99);
    }

    #[test]
    fn identical_audio_passes_a_normal_threshold() {
        let rate = 22_050_u32;
        let samples: Vec<f32> = (0..rate / 2)
            .map(|i| {
                let t = i as f32 / rate as f32;
                let envelope = (std::f32::consts::PI * t / 0.5).sin().max(0.0);
                0.4 * envelope * (2.0 * std::f32::consts::PI * 440.0 * t).sin()
            })
            .collect();
        let result = analyze(&samples, rate, &samples, rate);
        assert!(!result.score.silent);
        assert!(!result.take_was_silent);
        assert!(result.score.percent >= 99.0, "score={:?}", result.score);
        assert!(result.passes(true, 50.0));
    }

    #[test]
    fn upstream_allows_a_silent_take_when_match_is_optional() {
        // This is the original Forge behavior: `requireMatch=false` accepts
        // a silent take if the target itself is a valid, non-silent sound.
        let rate = 22_050_u32;
        let target: Vec<f32> = (0..rate / 2)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin() * 0.4)
            .collect();
        let silence = vec![0.0; rate as usize / 2];
        let result = analyze(&silence, rate, &target, rate);
        assert!(result.take_was_silent);
        assert!(!result.passes(true, 50.0));
        assert!(result.passes(false, 50.0));
    }
}
