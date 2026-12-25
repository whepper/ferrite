//! Optional Hi-Res input resampling for `--resample`.
//!
//! The encoder's public PCM interface is 16-bit at 44.1 or 48 kHz. Sources
//! above that envelope (88.2, 96, 176.4, 192 kHz, …) are brought into it by
//! a streaming sample-rate converter built on `rubato`'s windowed-sinc
//! resampler (MIT) under the default [`ResampleMode::Auto`], or rejected
//! outright under an explicit [`ResampleMode::Off`].
//!
//! Three properties are deliberate:
//!
//! - **Zero-touch when off.** With [`ResampleMode::Off`], and with
//!   [`ResampleMode::Auto`] on a 44.1/48 kHz source, [`ResampleMode::target_rate`]
//!   returns `None` and no resampler is ever constructed. The conversion then
//!   runs the untouched pre-resampling pipeline, so existing output stays
//!   byte-identical.
//! - **Closed loop on length.** The output length is exactly
//!   `round(input_frames * target / source)` frames: the converter holds back
//!   the resampler's last chunk while the stream is running, pads the tail with
//!   silence at end of stream so the filter's history is drained, and emits
//!   exactly the accounted number of frames. No end-of-track audio is
//!   truncated and the `iTunSMPB` source-frame count and edit-list duration
//!   are the resampled count.
//! - **Time-aligned.** `rubato`'s sinc resampler starts its interpolation
//!   index before the first input frame, so its output is already aligned with
//!   the input timeline: no leading `output_delay()` frames are dropped (doing
//!   so would advance the audio by 64 frames at 96 kHz and truncate the true
//!   tail). `impulse_response_is_time_aligned` pins that behavior, and the
//!   first and last output frames carry real source audio.
//! - **Deterministic.** The sinc kernel, the chunking, and the held-back
//!   window depend only on the rates and the sample stream, so converting the
//!   same file twice is byte-identical and the bytes do not depend on the
//!   input path or batch worker order.
//!
//! Samples enter as normalized `f64` (Symphonia's decode representation, so no
//! intermediate 16-bit quantization at the source rate) and leave through the
//! converter's existing [`WideTo16`] reduction, which applies the selected
//! [`DitherMode`] once, at the target rate.

use std::fmt;
use std::str::FromStr;

use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};

use crate::dither::{ClipStats, DitherMode, WideTo16};
use crate::ConvertError;

/// Sample rates the encoder accepts, and the only two resampling targets.
pub(crate) const ENCODER_RATES: [u32; 2] = [44_100, 48_000];

/// Input frames consumed per resampler call. 4096 frames is ~43 ms at 96 kHz
/// and keeps both the held-back window and the per-call scratch bounded.
const INPUT_CHUNK_FRAMES: usize = 4_096;

/// Windowed-sinc filter length. 256 taps is `rubato`'s documented starting
/// point and keeps the passband flat to ~0.95 of the lower Nyquist frequency.
const SINC_LEN: usize = 256;

/// Intermediate sinc points between input samples for the linear
/// interpolation stage; `rubato` recommends 128–256.
const OVERSAMPLING_FACTOR: usize = 256;

/// Relative cutoff of the anti-aliasing filter (of the lower Nyquist).
const F_CUTOFF: f32 = 0.95;

/// Upper bound on silence chunks fed at end of stream to drain the filter's
/// history. Each chunk flushes ~43 ms at 96 kHz, so this is far beyond the
/// filter's latency; the loop normally stops on its frame-count condition.
const MAX_FLUSH_CHUNKS: usize = 16;

/// What `--resample` was asked to do.
///
/// `Auto` is the default: it engages only above 48 kHz (rates that `Off`
/// rejected outright), so flipping the default changes no currently
/// succeeding conversion. `Off` preserves the pre-resampling envelope
/// exactly and remains available explicitly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum ResampleMode {
    /// Never resample: any rate other than 44.1/48 kHz is rejected with
    /// [`ConvertError::UnsupportedSampleRate`].
    Off,
    /// Keep 44.1/48 kHz untouched; map 88.2/176.4 kHz to 44.1 kHz and
    /// every other rate above 48 kHz (96, 192 kHz, …) to 48 kHz. Rates below
    /// 44.1 kHz are not admitted under `auto` (upsampling them is wasteful
    /// and surprising); use an explicit fixed target for those.
    #[default]
    Auto,
    /// Resample any source not already at this rate to it (44.1 or 48 kHz).
    Fixed(u32),
}

impl ResampleMode {
    /// Target rate for `source_rate`, or `None` when the stream is passed
    /// through untouched.
    ///
    /// `None` is what guarantees the zero-touch invariant: it is returned for
    /// every rate the encoder already accepts, and for every rate at all under
    /// [`Self::Off`].
    pub fn target_rate(self, source_rate: u32) -> Option<u32> {
        match self {
            Self::Off => None,
            Self::Auto => match source_rate {
                44_100 | 48_000 => None,
                88_200 | 176_400 => Some(44_100),
                _ if source_rate > 48_000 => Some(48_000),
                // Below the encoder envelope `auto` does not upsample:
                // `None` here means `admits` rejects the rate, so low-rate
                // sources fail with UnsupportedSampleRate unless the caller
                // picked an explicit Fixed target.
                _ => None,
            },
            Self::Fixed(target) => (source_rate != target).then_some(target),
        }
    }

    /// Whether a source at `source_rate` may be opened under this mode.
    ///
    /// A rate is admitted when the encoder already accepts it, or when the
    /// mode can resample it to an accepted rate. This is the gate that keeps
    /// `--resample off` rejecting Hi-Res input with
    /// [`ConvertError::UnsupportedSampleRate`].
    pub(crate) fn admits(self, source_rate: u32) -> bool {
        ENCODER_RATES.contains(&source_rate) || self.target_rate(source_rate).is_some()
    }
}

impl fmt::Display for ResampleMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Off => f.write_str("off"),
            Self::Auto => f.write_str("auto"),
            Self::Fixed(rate) => write!(f, "{rate}"),
        }
    }
}

impl FromStr for ResampleMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "off" => Ok(Self::Off),
            "auto" => Ok(Self::Auto),
            "44100" | "48000" => Ok(Self::Fixed(
                value.parse().expect("matched a literal rate above"),
            )),
            _ => Err(format!(
                "invalid resample mode: {value} (expected off, auto, 44100, or 48000)"
            )),
        }
    }
}

/// Per-file diagnostic for a stream that is actually resampled, e.g.
/// `96000 Hz → 48000 Hz (resampled)`.
pub(crate) fn notice(source_rate: u32, target_rate: u32) -> String {
    format!("{source_rate} Hz \u{2192} {target_rate} Hz (resampled)")
}

/// Streaming sample-rate converter for one file.
///
/// Construction is the only place rates are chosen; one instance serves one
/// conversion and is driven by [`Self::push`] and a final [`Self::flush`].
pub(crate) struct StreamResampler {
    resampler: SincFixedIn<f64>,
    channels: usize,
    source_rate: u32,
    target_rate: u32,
    /// Normalized interleaved input not yet forming a full resampler chunk.
    input: Vec<f64>,
    /// Planar per-channel input scratch for one resampler call.
    in_planar: Vec<Vec<f64>>,
    /// Planar per-channel output scratch for one resampler call.
    out_planar: Vec<Vec<f64>>,
    /// Normalized interleaved output produced but not yet returned.
    pending: Vec<f64>,
    /// First still-unreturned frame in `pending`.
    pending_start: usize,
    /// Output frames held back until the end of stream fixes the count.
    hold: usize,
    /// Output frames the resampler can produce per call (allocation bound).
    out_capacity: usize,
    /// Quantization scratch for one returned block.
    quantized: Vec<i16>,
    /// Reduction that turns resampled `f64` into the encoder's `i16`.
    reduction: WideTo16,
    /// Clamping accounting for source-rate samples clamped by [`sanitize`]
    /// before the filter; merged with the reduction's own accounting at
    /// [`Self::clip_stats`].
    source_clip: ClipStats,
    /// Total input frames pushed (the frame count the output is derived from).
    total_in: u64,
    /// Output frames already returned to the caller.
    emitted: u64,
    finished: bool,
}

impl StreamResampler {
    /// Build a converter for `source_rate` → `target_rate`.
    ///
    /// `dither` is the reduction policy applied once, at the target rate, when
    /// the resampled samples are quantized to the encoder's `i16` interface.
    pub(crate) fn new(
        source_rate: u32,
        target_rate: u32,
        channels: u32,
        dither: DitherMode,
    ) -> Result<Self, ConvertError> {
        if source_rate == 0
            || target_rate == 0
            || source_rate == target_rate
            || !(1..=8).contains(&channels)
        {
            return Err(ConvertError::ResampleFailed(
                "invalid resampling request (needs two distinct rates and 1-8 channels)",
            ));
        }
        let channels = channels as usize;
        let parameters = SincInterpolationParameters {
            sinc_len: SINC_LEN,
            f_cutoff: F_CUTOFF,
            oversampling_factor: OVERSAMPLING_FACTOR,
            interpolation: SincInterpolationType::Linear,
            window: WindowFunction::BlackmanHarris2,
        };
        let resampler = SincFixedIn::<f64>::new(
            f64::from(target_rate) / f64::from(source_rate),
            1.0,
            parameters,
            INPUT_CHUNK_FRAMES,
            channels,
        )
        .map_err(|_| ConvertError::ResampleFailed("could not create the sinc resampler"))?;
        let out_capacity = resampler.output_frames_next();
        Ok(Self {
            resampler,
            channels,
            source_rate,
            target_rate,
            input: Vec::with_capacity(INPUT_CHUNK_FRAMES * channels * 2),
            in_planar: vec![vec![0.0; INPUT_CHUNK_FRAMES]; channels],
            out_planar: vec![vec![0.0; out_capacity]; channels],
            pending: Vec::with_capacity(out_capacity * channels * 4),
            pending_start: 0,
            hold: out_capacity,
            out_capacity,
            quantized: Vec::with_capacity(INPUT_CHUNK_FRAMES * channels),
            reduction: WideTo16::new(dither),
            source_clip: ClipStats::default(),
            total_in: 0,
            emitted: 0,
            finished: false,
        })
    }

    /// Output frames returned so far.
    #[cfg(test)]
    pub(crate) fn emitted_frames(&self) -> u64 {
        self.emitted
    }

    /// Clamping accounting for the whole resampling conversion: source-rate
    /// samples clamped before the filter, merged with target-rate samples
    /// clamped by the 16-bit reduction.
    pub(crate) fn clip_stats(&self) -> ClipStats {
        self.source_clip.merged(self.reduction.clip_stats())
    }

    /// Feed normalized interleaved `f64` and append every output frame that is
    /// already final to `out`.
    ///
    /// `samples` must be channel-aligned. Frames stay held back while the
    /// stream is running so the total can be clamped to the exact resampled
    /// length instead of overshooting at end of stream.
    pub(crate) fn push(&mut self, samples: &[f64], out: &mut Vec<i16>) -> Result<(), ConvertError> {
        if self.finished {
            return Err(ConvertError::ResampleFailed(
                "resampler fed after its final flush",
            ));
        }
        if samples.len() % self.channels != 0 {
            return Err(ConvertError::ResampleFailed(
                "decoded PCM is not channel-aligned",
            ));
        }
        self.total_in += (samples.len() / self.channels) as u64;
        self.source_clip.record_slice(samples);
        self.input
            .extend(samples.iter().map(|sample| sanitize(*sample)));
        while self.input.len() >= self.chunk_samples() {
            self.process_filled_chunk()?;
            self.emit_ready(out);
        }
        Ok(())
    }

    /// Drain the filter history and append the remaining tail.
    ///
    /// Everything not returned by [`Self::push`] is emitted here, clamped to
    /// the exact resampled frame count, so the last source frames reach the
    /// encoder instead of staying inside the filter's history buffer.
    pub(crate) fn flush(&mut self, out: &mut Vec<i16>) -> Result<(), ConvertError> {
        if self.finished {
            return Ok(());
        }
        self.finished = true;
        let target_frames = self.target_frames();
        let mut flushes = 0;
        while (self.pending_frames() as u64 + self.emitted) < target_frames
            && flushes < MAX_FLUSH_CHUNKS
        {
            self.pad_to_chunk();
            self.process_filled_chunk()?;
            flushes += 1;
        }
        let remaining = usize::try_from(target_frames.saturating_sub(self.emitted))
            .unwrap_or(usize::MAX)
            .min(self.pending_frames());
        self.quantize_frames(remaining, out);
        self.compact();
        Ok(())
    }

    /// Exact resampled frame count for the frames pushed so far.
    fn target_frames(&self) -> u64 {
        let numerator = u128::from(self.total_in) * u128::from(self.target_rate)
            + u128::from(self.source_rate) / 2;
        (numerator / u128::from(self.source_rate)) as u64
    }

    /// Samples in one full resampler chunk (all channels, interleaved).
    fn chunk_samples(&self) -> usize {
        INPUT_CHUNK_FRAMES * self.channels
    }

    /// Frames produced but not yet returned.
    fn pending_frames(&self) -> usize {
        self.pending.len() / self.channels - self.pending_start
    }

    /// Return everything that is already final, keeping [`Self::hold`] frames
    /// back until the end of stream fixes the exact output length.
    fn emit_ready(&mut self, out: &mut Vec<i16>) {
        let available = self.pending_frames();
        if available > self.hold {
            let frames = available - self.hold;
            self.quantize_frames(frames, out);
        }
        self.compact();
    }

    /// Append zero padding so the input buffer holds one full chunk.
    fn pad_to_chunk(&mut self) {
        let needed = self.chunk_samples();
        if self.input.len() < needed {
            self.input.resize(needed, 0.0);
        }
    }

    /// Run one full chunk through the resampler and stage its output.
    fn process_filled_chunk(&mut self) -> Result<(), ConvertError> {
        let chunk_samples = self.chunk_samples();
        for (channel, planar) in self.in_planar.iter_mut().enumerate() {
            for (frame, samples) in self.input[..chunk_samples]
                .chunks_exact(self.channels)
                .enumerate()
            {
                planar[frame] = samples[channel];
            }
        }
        self.input.drain(..chunk_samples);
        let (_, produced) = self
            .resampler
            .process_into_buffer(&self.in_planar, &mut self.out_planar, None)
            .map_err(|_| ConvertError::ResampleFailed("the resampler rejected a chunk"))?;
        let produced = produced.min(self.out_capacity);
        for frame in 0..produced {
            for channel in 0..self.channels {
                self.pending.push(self.out_planar[channel][frame]);
            }
        }
        Ok(())
    }

    /// Quantize `frames` pending frames into `out` in stream order.
    fn quantize_frames(&mut self, frames: usize, out: &mut Vec<i16>) {
        let frames = frames.min(self.pending_frames());
        if frames == 0 {
            return;
        }
        let start = self.pending_start * self.channels;
        let end = start + frames * self.channels;
        let mut quantized = std::mem::take(&mut self.quantized);
        self.reduction
            .reduce(&self.pending[start..end], &mut quantized);
        out.extend_from_slice(&quantized);
        self.quantized = quantized;
        self.pending_start += frames;
        self.emitted += frames as u64;
    }

    /// Release consumed output once it is worth the memmove.
    fn compact(&mut self) {
        if self.pending_start >= self.out_capacity {
            let start = self.pending_start * self.channels;
            self.pending.drain(..start);
            self.pending_start = 0;
        }
    }
}

/// Clamp a decoded sample to full scale, mapping NaN to silence.
///
/// Same rule as [`crate::dither::quantize`], applied before the filter so a
/// malformed float source can never inject NaN or infinity into the sinc
/// accumulation.
fn sanitize(sample: f64) -> f64 {
    if sample.is_nan() {
        0.0
    } else {
        sample.clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic sine at `rate` for `frames` mono frames.
    fn sine(rate: u32, frames: usize, frequency: f64, peak: f64) -> Vec<f64> {
        (0..frames)
            .map(|frame| {
                peak * (2.0 * std::f64::consts::PI * frequency * frame as f64 / f64::from(rate))
                    .sin()
            })
            .collect()
    }

    /// Count positive-going zero crossings, i.e. an estimate of the number of
    /// cycles present in `samples`.
    fn rising_zero_crossings(samples: &[f64]) -> usize {
        let mut crossings = 0;
        let mut previous = 0.0;
        for sample in samples {
            if previous <= 0.0 && *sample > 0.0 {
                crossings += 1;
            }
            previous = *sample;
        }
        crossings
    }

    fn resample(
        source_rate: u32,
        target_rate: u32,
        channels: u32,
        dither: DitherMode,
        input: &[f64],
    ) -> Vec<i16> {
        let mut stream = StreamResampler::new(source_rate, target_rate, channels, dither).unwrap();
        let mut out = Vec::new();
        for chunk in input.chunks(1_000 * channels as usize) {
            stream.push(chunk, &mut out).unwrap();
        }
        stream.flush(&mut out).unwrap();
        assert_eq!(
            stream.emitted_frames(),
            out.len() as u64 / u64::from(channels)
        );
        out
    }

    #[test]
    fn mode_parsing_and_display_round_trip() {
        assert_eq!("off".parse::<ResampleMode>(), Ok(ResampleMode::Off));
        assert_eq!("auto".parse::<ResampleMode>(), Ok(ResampleMode::Auto));
        assert_eq!(
            "44100".parse::<ResampleMode>(),
            Ok(ResampleMode::Fixed(44_100))
        );
        assert_eq!(
            "48000".parse::<ResampleMode>(),
            Ok(ResampleMode::Fixed(48_000))
        );
        assert!("96000".parse::<ResampleMode>().is_err());
        assert!("OFF".parse::<ResampleMode>().is_err());
        // Intentional default flip (owner decision, 2026-12-17): Auto engages
        // only above 48 kHz, so no previously succeeding conversion changes.
        // Previous expectation: ResampleMode::default() == ResampleMode::Off.
        assert_eq!(ResampleMode::default(), ResampleMode::Auto);
        assert_eq!(ResampleMode::Off.to_string(), "off");
        assert_eq!(ResampleMode::Auto.to_string(), "auto");
        assert_eq!(ResampleMode::Fixed(48_000).to_string(), "48000");
    }

    #[test]
    fn auto_maps_hires_rates_and_leaves_encoder_rates_alone() {
        let auto = ResampleMode::Auto;
        assert_eq!(auto.target_rate(44_100), None);
        assert_eq!(auto.target_rate(48_000), None);
        assert_eq!(auto.target_rate(88_200), Some(44_100));
        assert_eq!(auto.target_rate(176_400), Some(44_100));
        assert_eq!(auto.target_rate(96_000), Some(48_000));
        assert_eq!(auto.target_rate(192_000), Some(48_000));
        // Rates below the encoder envelope are not upsampled under `auto`:
        // no target rate, and not admitted at all.
        assert_eq!(auto.target_rate(32_000), None);
        assert_eq!(auto.target_rate(22_050), None);
        assert_eq!(auto.target_rate(16_000), None);
        assert_eq!(auto.target_rate(8_000), None);
        assert!(!auto.admits(32_000));
        assert!(!auto.admits(8_000));
    }

    #[test]
    fn fixed_rates_only_convert_when_the_rate_differs() {
        let to_48 = ResampleMode::Fixed(48_000);
        assert_eq!(to_48.target_rate(48_000), None);
        assert_eq!(to_48.target_rate(44_100), Some(48_000));
        assert_eq!(to_48.target_rate(96_000), Some(48_000));
        let to_44 = ResampleMode::Fixed(44_100);
        assert_eq!(to_44.target_rate(44_100), None);
        assert_eq!(to_44.target_rate(48_000), Some(44_100));
        assert_eq!(to_44.target_rate(88_200), Some(44_100));
    }

    #[test]
    fn off_never_resamples_and_only_admits_encoder_rates() {
        assert_eq!(ResampleMode::Off.target_rate(88_200), None);
        assert!(ResampleMode::Off.admits(44_100));
        assert!(ResampleMode::Off.admits(48_000));
        assert!(!ResampleMode::Off.admits(88_200));
        assert!(!ResampleMode::Off.admits(96_000));
        assert!(ResampleMode::Auto.admits(96_000));
        assert!(ResampleMode::Fixed(48_000).admits(88_200));
    }

    #[test]
    fn notice_names_both_rates() {
        assert_eq!(
            notice(96_000, 48_000),
            "96000 Hz \u{2192} 48000 Hz (resampled)"
        );
    }

    #[test]
    fn output_length_is_the_exact_resampled_frame_count() {
        for (source, target) in [
            (96_000u32, 48_000u32),
            (88_200, 44_100),
            (176_400, 44_100),
            (192_000, 48_000),
            (48_000, 44_100),
            (44_100, 48_000),
        ] {
            for frames in [1usize, 37, 4_095, 4_096, 12_000, 50_000] {
                let input = sine(source, frames, 440.0, 0.5);
                let out = resample(source, target, 1, DitherMode::Tpdf, &input);
                let expected = (frames as u128 * u128::from(target) + u128::from(source) / 2)
                    / u128::from(source);
                assert_eq!(
                    out.len() as u128,
                    expected,
                    "{source} Hz -> {target} Hz, {frames} frames"
                );
            }
        }
    }

    #[test]
    fn tone_frequency_survives_resampling() {
        for (source, target) in [(96_000u32, 48_000u32), (88_200, 44_100), (44_100, 48_000)] {
            let frames = (source / 10) as usize;
            let input = sine(source, frames, 1_000.0, 0.5);
            let out = resample(source, target, 1, DitherMode::None, &input);
            let samples: Vec<f64> = out.iter().map(|s| f64::from(*s) / 32_768.0).collect();
            let cycles = rising_zero_crossings(&samples);
            assert!(
                (cycles as i64 - 100).abs() <= 2,
                "{source} Hz -> {target} Hz: expected ~100 cycles, got {cycles}"
            );
        }
    }

    #[test]
    fn end_of_track_audio_is_not_truncated() {
        let source = 96_000u32;
        let frames = 12_000usize;
        let input = vec![0.5; frames];
        let out = resample(source, 48_000, 1, DitherMode::None, &input);
        // The final frames of any band-limited conversion are the filter's own
        // end transition (~sinc_len/2 source frames, i.e. 64 output frames
        // here). Everything before it must still carry the source signal: if
        // the last chunk were dropped or the tail were mis-trimmed, this whole
        // region would be silence.
        let end = out.len() - 80;
        let tail = &out[end - 500..end];
        for (index, sample) in tail.iter().enumerate() {
            let value = f64::from(*sample) / 32_768.0;
            assert!(
                (value - 0.5).abs() < 0.05,
                "tail sample {index} left full scale: {value}"
            );
        }
    }

    #[test]
    fn start_of_track_is_time_aligned_without_leading_latency() {
        let source = 96_000u32;
        let mut input = vec![0.0; 6_000];
        input.extend(std::iter::repeat_n(0.5, 6_000));
        let out = resample(source, 48_000, 1, DitherMode::None, &input);
        let first_loud = out
            .iter()
            .position(|sample| f64::from(*sample) / 32_768.0 > 0.25)
            .expect("the step must be present");
        let expected = 3_000usize;
        assert!(
            first_loud.abs_diff(expected) <= 64,
            "first loud sample at {first_loud}, expected ~{expected}"
        );
    }

    #[test]
    fn impulse_response_is_time_aligned() {
        // `rubato`'s sinc resampler pre-rolls its interpolation index, so the
        // output is aligned with the input timeline and no leading frames may
        // be dropped: an impulse at input frame p must land at ~p * ratio in
        // the emitted stream, at any position including chunk boundaries.
        let source = 96_000u32;
        for impulse_at in [100usize, 4_196, 8_292, 11_900] {
            let mut input = vec![0.0; 12_000];
            input[impulse_at] = 1.0;
            let out = resample(source, 48_000, 1, DitherMode::None, &input);
            let (peak_at, _) = out
                .iter()
                .enumerate()
                .max_by_key(|(_, sample)| sample.abs())
                .expect("the impulse must survive resampling");
            let expected = impulse_at / 2;
            assert!(
                peak_at.abs_diff(expected) <= 2,
                "impulse at {impulse_at} landed at {peak_at}, expected ~{expected}"
            );
        }
    }

    #[test]
    fn resampling_is_deterministic_and_chunking_independent() {
        let source = 96_000u32;
        let input = sine(source, 20_000, 330.0, 0.4);
        let whole = resample(source, 48_000, 2, DitherMode::Tpdf, &stereo(&input));
        let again = resample(source, 48_000, 2, DitherMode::Tpdf, &stereo(&input));

        let mut stream = StreamResampler::new(source, 48_000, 2, DitherMode::Tpdf).unwrap();
        let mut chunked = Vec::new();
        for chunk in stereo(&input).chunks(778) {
            stream.push(chunk, &mut chunked).unwrap();
        }
        stream.flush(&mut chunked).unwrap();

        assert_eq!(whole, again, "repeat conversion must be byte-identical");
        assert_eq!(
            whole, chunked,
            "chunk boundaries must not change the result"
        );
    }

    #[test]
    fn multichannel_inputs_resample_with_exact_length_and_channel_separation() {
        let source = 96_000u32;
        let target = 48_000u32;
        let frames = 9_600usize;
        for channels in 3u32..=8 {
            let frequencies: Vec<f64> = (0..channels)
                .map(|channel| 500.0 + 300.0 * f64::from(channel))
                .collect();
            let mut interleaved = Vec::with_capacity(frames * channels as usize);
            let tones: Vec<Vec<f64>> = frequencies
                .iter()
                .map(|&frequency| sine(source, frames, frequency, 0.4))
                .collect();
            for frame in 0..frames {
                for tone in &tones {
                    interleaved.push(tone[frame]);
                }
            }
            let out = resample(source, target, channels, DitherMode::None, &interleaved);
            let expected_frames =
                (frames as u128 * u128::from(target) + u128::from(source) / 2) / u128::from(source);
            assert_eq!(
                out.len() as u128,
                expected_frames * u128::from(channels),
                "{channels} channels: exact resampled length"
            );
            for (channel, frequency) in frequencies.iter().enumerate() {
                let samples: Vec<f64> = out
                    .iter()
                    .skip(channel)
                    .step_by(channels as usize)
                    .map(|sample| f64::from(*sample) / 32_768.0)
                    .collect();
                let cycles = rising_zero_crossings(&samples);
                let expected_cycles = (frames as f64 * frequency / f64::from(source)).round();
                assert!(
                    (cycles as f64 - expected_cycles).abs() <= 2.0,
                    "{channels} channels, channel {channel} ({frequency} Hz): {cycles} cycles, \
                     expected ~{expected_cycles}"
                );
                let peak = samples
                    .iter()
                    .fold(0.0f64, |peak, sample| peak.max(sample.abs()));
                assert!(
                    (peak - 0.4).abs() < 0.05,
                    "{channels} channels, channel {channel} peak {peak}"
                );
            }
        }
    }

    #[test]
    fn multichannel_resampling_is_deterministic_and_chunking_independent() {
        let source = 96_000u32;
        let target = 48_000u32;
        let channels = 6u32;
        let frames = 12_000usize;
        let tones: Vec<Vec<f64>> = (0..channels)
            .map(|channel| sine(source, frames, 600.0 + 250.0 * f64::from(channel), 0.4))
            .collect();
        let mut interleaved = Vec::with_capacity(frames * channels as usize);
        for frame in 0..frames {
            for tone in &tones {
                interleaved.push(tone[frame]);
            }
        }
        let whole = resample(source, target, channels, DitherMode::Tpdf, &interleaved);
        let again = resample(source, target, channels, DitherMode::Tpdf, &interleaved);
        assert_eq!(
            whole, again,
            "repeat multichannel conversion must be byte-identical"
        );
        let mut stream = StreamResampler::new(source, target, channels, DitherMode::Tpdf).unwrap();
        let mut chunked = Vec::new();
        for chunk in interleaved.chunks(137 * channels as usize) {
            stream.push(chunk, &mut chunked).unwrap();
        }
        stream.flush(&mut chunked).unwrap();
        assert_eq!(
            whole, chunked,
            "chunk boundaries must not change multichannel output"
        );
    }

    #[test]
    fn channel_gate_rejects_zero_and_more_than_eight_channels() {
        for channels in [0u32, 9, 16] {
            let err = StreamResampler::new(96_000, 48_000, channels, DitherMode::None)
                .err()
                .unwrap_or_else(|| panic!("{channels} channels accepted by resampler"));
            assert!(
                matches!(err, ConvertError::ResampleFailed(message) if message.contains("1-8 channels")),
                "{channels}: {err:?}"
            );
        }
        for channels in 1u32..=8 {
            assert!(
                StreamResampler::new(96_000, 48_000, channels, DitherMode::None).is_ok(),
                "{channels}"
            );
        }
    }

    #[test]
    fn stereo_channels_stay_separate() {
        let source = 88_200u32;
        let frames = 8_820usize;
        let left = sine(source, frames, 500.0, 0.5);
        let right = sine(source, frames, 2_000.0, 0.25);
        let mut interleaved = Vec::with_capacity(frames * 2);
        for (index, sample) in left.iter().enumerate() {
            interleaved.push(*sample);
            interleaved.push(right[index]);
        }
        let out = resample(source, 44_100, 2, DitherMode::None, &interleaved);
        let left_out: Vec<f64> = out
            .iter()
            .step_by(2)
            .map(|s| f64::from(*s) / 32_768.0)
            .collect();
        let right_out: Vec<f64> = out
            .iter()
            .skip(1)
            .step_by(2)
            .map(|s| f64::from(*s) / 32_768.0)
            .collect();
        let left_cycles = rising_zero_crossings(&left_out);
        let right_cycles = rising_zero_crossings(&right_out);
        assert!((left_cycles as i64 - 50).abs() <= 2, "left: {left_cycles}");
        assert!(
            (right_cycles as i64 - 200).abs() <= 4,
            "right: {right_cycles}"
        );
        let left_peak = left_out.iter().fold(0.0f64, |peak, s| peak.max(s.abs()));
        let right_peak = right_out.iter().fold(0.0f64, |peak, s| peak.max(s.abs()));
        assert!((left_peak - 0.5).abs() < 0.02, "left peak {left_peak}");
        assert!((right_peak - 0.25).abs() < 0.02, "right peak {right_peak}");
    }

    #[test]
    fn stop_band_tones_above_target_nyquist_are_attenuated() {
        let source = 96_000u32;
        let target = 48_000u32;
        let frames = 48_000usize;
        let input_peak = 0.5;
        let input_rms = input_peak / std::f64::consts::SQRT_2;

        // Calibrate the RMS ratio on an in-band tone first.
        let passband = resample(
            source,
            target,
            1,
            DitherMode::None,
            &sine(source, frames, 1_000.0, input_peak),
        );
        let passband_rms = rms_i16(&passband[1_000..passband.len() - 1_000]);
        let passband_db = 20.0 * (input_rms / passband_rms).log10();
        assert!(
            passband_db.abs() < 0.1,
            "in-band RMS calibration drifted: {passband_db:.3} dB"
        );

        // Tones above the 24 kHz target Nyquist (30 kHz aliases to 18 kHz,
        // 36 kHz to 12 kHz without anti-aliasing) must be rejected by the
        // windowed-sinc stop-band. The 16-bit output floor bounds how deep
        // an exact-zero measurement can be quoted.
        let quantization_floor_amplitude = 0.5 / 32_768.0;
        let floor_attenuation_db =
            20.0 * (input_rms / (quantization_floor_amplitude / std::f64::consts::SQRT_2)).log10();
        for frequency in [30_000.0, 36_000.0] {
            let out = resample(
                source,
                target,
                1,
                DitherMode::None,
                &sine(source, frames, frequency, input_peak),
            );
            let tail = &out[1_000..out.len() - 1_000];
            let rms = rms_i16(tail);
            let peak = tail
                .iter()
                .map(|s| i32::from(*s).unsigned_abs())
                .max()
                .unwrap_or(0);
            if rms == 0.0 {
                eprintln!(
                    "resample stop-band {frequency} Hz -> 48 kHz: exact zero output \
                     (>= {floor_attenuation_db:.1} dB attenuation below i16 floor)"
                );
                assert!(
                    floor_attenuation_db >= 60.0,
                    "i16 measurement floor too shallow: {floor_attenuation_db:.1} dB"
                );
            } else {
                let attenuation_db = 20.0 * (input_rms / rms).log10();
                eprintln!(
                    "resample stop-band {frequency} Hz -> 48 kHz: output peak {peak} LSB, \
                     attenuation {attenuation_db:.1} dB"
                );
                assert!(
                    attenuation_db >= 60.0,
                    "{frequency} Hz stop-band attenuation only {attenuation_db:.1} dB"
                );
            }
        }
    }

    fn rms_i16(samples: &[i16]) -> f64 {
        if samples.is_empty() {
            return 0.0;
        }
        let sum: f64 = samples
            .iter()
            .map(|sample| {
                let value = f64::from(*sample) / 32_768.0;
                value * value
            })
            .sum();
        (sum / samples.len() as f64).sqrt()
    }

    #[test]
    fn non_finite_and_out_of_range_input_cannot_produce_artefacts() {
        let source = 96_000u32;
        let mut input = sine(source, 4_800, 440.0, 0.5);
        input[10] = f64::NAN;
        input[11] = f64::INFINITY;
        input[12] = f64::NEG_INFINITY;
        input[13] = 12.0;
        let out = resample(source, 48_000, 1, DitherMode::Tpdf, &input);
        for sample in &out {
            let value = f64::from(*sample) / 32_768.0;
            assert!(value.is_finite(), "non-finite output {value}");
            assert!((-1.0..=1.0).contains(&value), "out of range output {value}");
        }
    }

    fn stereo(mono: &[f64]) -> Vec<f64> {
        let mut interleaved = Vec::with_capacity(mono.len() * 2);
        for sample in mono {
            interleaved.push(*sample);
            interleaved.push(*sample);
        }
        interleaved
    }
}
