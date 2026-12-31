use std::io::Cursor;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use hound::{SampleFormat as HoundSampleFormat, WavSpec, WavWriter};

/// Target audio sample rate in Hz for speech-to-text encoding (16 kHz mono 16-bit PCM).
pub const TARGET_SAMPLE_RATE: u32 = 16_000;

/// Number of real-time frequency bands streamed to the VoiceGlow bar.
pub const SPECTRUM_BANDS: usize = 7;

/// Center frequencies (Hz) spanning speech fundamentals through sibilants/consonants.
pub const SPECTRUM_CENTER_HZ: [f32; SPECTRUM_BANDS] = [
    110.0, 210.0, 400.0, 800.0, 1500.0, 2800.0, 4800.0,
];

/// Speech tilt compensation offsetting natural vocal `-6 dB/octave` high-frequency rolloff.
const SPECTRUM_TILT: [f32; SPECTRUM_BANDS] = [1.0, 1.15, 1.35, 1.65, 2.10, 2.75, 3.60];

/// Rolling mono analysis window size (~21 ms at 48 kHz, ~47 Hz bin spacing).
const ANALYSIS_WINDOW_LEN: usize = 1024;

/// Live microphone amplitude + 7-band Hz spectrum snapshot.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize)]
pub struct AudioMetrics {
    pub speaking: bool,
    pub level: f32,
    pub bands: [f32; SPECTRUM_BANDS],
}

/// Computes 7 normalized (`0.0..=1.0`) Hz frequency-band energies from mono `f32` audio
/// using a Hann window and the Goertzel algorithm at [`SPECTRUM_CENTER_HZ`].
///
/// Returns `[0.0; SPECTRUM_BANDS]` if fewer than 16 samples are supplied or `sample_rate == 0`.
pub fn compute_spectrum_bands(mono_samples: &[f32], sample_rate: u32) -> [f32; SPECTRUM_BANDS] {
    let n = mono_samples.len();
    if n < 16 || sample_rate == 0 {
        return [0.0; SPECTRUM_BANDS];
    }

    let n_f64 = n as f64;
    let denom = (n - 1) as f64;
    let sr = sample_rate as f64;
    let nyquist_guard = sr * 0.48;
    let inv_n = 4.0 / n_f64;

    const MIN_DB: f64 = -54.0;
    const MAX_DB: f64 = -8.0;
    const DB_SPAN: f64 = MAX_DB - MIN_DB;

    let mut out = [0.0f32; SPECTRUM_BANDS];
    for (b, (&freq_hz, &tilt)) in SPECTRUM_CENTER_HZ
        .iter()
        .zip(SPECTRUM_TILT.iter())
        .enumerate()
    {
        let f = freq_hz as f64;
        if f >= nyquist_guard {
            continue;
        }
        let omega = std::f64::consts::TAU * f / sr;
        let coeff = 2.0 * omega.cos();
        let mut s1 = 0.0f64;
        let mut s2 = 0.0f64;
        for (i, &sample) in mono_samples.iter().enumerate() {
            let x = if sample.is_finite() { sample as f64 } else { 0.0 };
            let win = 0.5 * (1.0 - (std::f64::consts::TAU * i as f64 / denom).cos());
            let s0 = x * win + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
        let mag = power.sqrt() * inv_n * (tilt as f64);
        if mag <= 1e-6 || !mag.is_finite() {
            out[b] = 0.0;
            continue;
        }
        let db = 20.0 * mag.log10();
        let normalized = ((db - MIN_DB) / DB_SPAN).clamp(0.0, 1.0) as f32;
        out[b] = if normalized.is_finite() { normalized } else { 0.0 };
    }
    out
}

struct SpectrumRing {
    window: Vec<f32>,
}

impl SpectrumRing {
    fn new(capacity: usize) -> Self {
        Self {
            window: Vec::with_capacity(capacity),
        }
    }

    fn push_interleaved_and_analyze(
        &mut self,
        interleaved: &[f32],
        channels: usize,
        sample_rate: u32,
    ) -> AudioMetrics {
        let level = compute_rms_level(interleaved);
        if channels == 0 {
            return AudioMetrics {
                speaking: false,
                level,
                bands: [0.0; SPECTRUM_BANDS],
            };
        }
        let inv_ch = 1.0 / channels as f32;
        for frame in interleaved.chunks_exact(channels) {
            let mut sum = 0.0f32;
            for &s in frame {
                if s.is_finite() {
                    sum += s;
                }
            }
            let mono = (sum * inv_ch).clamp(-1.0, 1.0);
            if self.window.len() == ANALYSIS_WINDOW_LEN {
                self.window.remove(0);
            }
            self.window.push(mono);
        }
        AudioMetrics {
            speaking: false,
            level,
            bands: compute_spectrum_bands(&self.window, sample_rate),
        }
    }
}

/// Maximum buffered capture duration (2 minutes) to prevent unbounded memory growth
/// if push-to-talk release is missed.
const MAX_RECORDING_SECS: usize = 120;

/// Computes the normalized root-mean-square (RMS) amplitude of normalized `f32` audio samples.
///
/// Non-finite samples are treated as `0.0`. The returned value is clamped to `0.0..=1.0`.
pub fn compute_rms_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }

    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = if s.is_finite() { s as f64 } else { 0.0 };
            v * v
        })
        .sum();

    let rms = (sum_sq / samples.len() as f64).sqrt() as f32;
    if rms.is_finite() {
        rms.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Converts interleaved normalized `f32` audio to 16 kHz mono 16-bit signed PCM via
/// channel averaging and linear interpolation, clamping each sample to `i16::MIN..=i16::MAX`.
pub fn downsample_to_16k_mono(input: &[f32], src_rate: u32, channels: usize) -> Vec<i16> {
    if input.is_empty() || src_rate == 0 || channels == 0 {
        return Vec::new();
    }

    let frame_count = input.len() / channels;
    if frame_count == 0 {
        return Vec::new();
    }

    let inv_channels = 1.0 / channels as f32;
    let mut mono = Vec::with_capacity(frame_count);
    for frame in input.chunks_exact(channels) {
        let mut sum = 0.0f32;
        for &sample in frame {
            if sample.is_finite() {
                sum += sample;
            }
        }
        mono.push((sum * inv_channels).clamp(-1.0, 1.0));
    }

    if src_rate == TARGET_SAMPLE_RATE {
        return mono.into_iter().map(f32_to_i16).collect();
    }

    let ratio = src_rate as f64 / TARGET_SAMPLE_RATE as f64;
    let out_len = ((mono.len() as f64) / ratio).round() as usize;
    if out_len == 0 {
        return Vec::new();
    }

    let last_idx = mono.len() - 1;
    let mut output = Vec::with_capacity(out_len);
    if ratio > 1.0 {
        // Area-averaging (boxcar) downsampling reduces aliasing on 44.1/48/96 kHz mics.
        for i in 0..out_len {
            let start = i as f64 * ratio;
            let end = ((i + 1) as f64 * ratio).min(mono.len() as f64);
            let mut sum = 0.0f64;
            let mut weight = 0.0f64;
            let mut idx = start.floor() as usize;
            while (idx as f64) < end && idx < mono.len() {
                let seg_start = (idx as f64).max(start);
                let seg_end = ((idx + 1) as f64).min(end);
                let w = seg_end - seg_start;
                if w > 0.0 {
                    sum += mono[idx] as f64 * w;
                    weight += w;
                }
                idx += 1;
            }
            let avg = if weight > 0.0 { (sum / weight) as f32 } else { 0.0 };
            output.push(f32_to_i16(avg));
        }
    } else {
        for i in 0..out_len {
            let src_pos = i as f64 * ratio;
            let idx = src_pos.floor() as usize;
            let frac = (src_pos - idx as f64) as f32;

            let s0 = mono[idx.min(last_idx)];
            let s1 = mono[(idx + 1).min(last_idx)];
            let interpolated = s0 + (s1 - s0) * frac;
            output.push(f32_to_i16(interpolated));
        }
    }

    output
}

/// Encodes 16 kHz mono 16-bit signed PCM samples into an in-memory WAV byte vector.
pub fn encode_wav_16k_mono(samples: &[i16]) -> Result<Vec<u8>, String> {
    let spec = WavSpec {
        channels: 1,
        sample_rate: TARGET_SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: HoundSampleFormat::Int,
    };

    let mut cursor = Cursor::new(Vec::with_capacity(44 + samples.len() * 2));
    {
        let mut writer = WavWriter::new(&mut cursor, spec)
            .map_err(|e| format!("Failed to initialize WAV encoder: {e}"))?;

        for &sample in samples {
            writer
                .write_sample(sample)
                .map_err(|e| format!("Failed to write WAV sample: {e}"))?;
        }

        writer
            .finalize()
            .map_err(|e| format!("Failed to finalize WAV buffer: {e}"))?;
    }

    Ok(cursor.into_inner())
}

#[inline]
fn f32_to_i16(sample: f32) -> i16 {
    if !sample.is_finite() {
        return 0;
    }
    let clamped = sample.clamp(-1.0, 1.0);
    let scaled = if clamped < 0.0 {
        clamped * (-(i16::MIN as f32))
    } else {
        clamped * (i16::MAX as f32)
    };
    scaled.round().clamp(i16::MIN as f32, i16::MAX as f32) as i16
}

struct RecorderWorker {
    stop_tx: Sender<()>,
    handle: JoinHandle<Result<Vec<u8>, String>>,
}

/// Configuration for hands-free Live Voice utterance detection (VAD).
#[derive(Debug, Clone, Copy)]
pub struct LiveVadConfig {
    pub initial_noise_floor: f32,
    pub min_noise_floor: f32,
    pub max_noise_floor: f32,
    pub onset_multiplier: f32,
    pub min_onset_rms: f32,
    pub onset_confirm_ms: u64,
    pub pre_roll_ms: u64,
    pub min_speech_before_endpoint_ms: u64,
    pub trailing_silence_ms: u64,
    pub min_utterance_ms: u64,
    pub min_peak_rms: f32,
    pub max_utterance_ms: u64,
}

impl Default for LiveVadConfig {
    fn default() -> Self {
        Self {
            initial_noise_floor: 0.003,
            min_noise_floor: 0.002,
            max_noise_floor: 0.08,
            onset_multiplier: 2.5,
            min_onset_rms: 0.006,
            onset_confirm_ms: 60,
            pre_roll_ms: 250,
            min_speech_before_endpoint_ms: 320,
            trailing_silence_ms: 560,
            min_utterance_ms: 350,
            min_peak_rms: 0.009,
            max_utterance_ms: 12_000,
        }
    }
}

/// Pure, deterministic energy-based VAD and utterance segmenter for Live Voice mode.
pub struct LiveUtteranceDetector {
    cfg: LiveVadConfig,
    sample_rate: u32,
    noise_floor: f32,
    pre_roll: std::collections::VecDeque<f32>,
    pending_onset: Vec<f32>,
    pending_onset_samples: usize,
    speaking: bool,
    utterance: Vec<f32>,
    silence_samples: usize,
    peak_rms: f32,
}

impl LiveUtteranceDetector {
    pub fn new(sample_rate: u32, cfg: LiveVadConfig) -> Self {
        let pre_roll_cap = samples_for_ms(sample_rate, cfg.pre_roll_ms);
        Self {
            cfg,
            sample_rate,
            noise_floor: cfg.initial_noise_floor.clamp(cfg.min_noise_floor, cfg.max_noise_floor),
            pre_roll: std::collections::VecDeque::with_capacity(pre_roll_cap),
            pending_onset: Vec::new(),
            pending_onset_samples: 0,
            speaking: false,
            utterance: Vec::new(),
            silence_samples: 0,
            peak_rms: 0.0,
        }
    }

    pub fn is_speaking(&self) -> bool {
        self.speaking
    }

    pub fn noise_floor(&self) -> f32 {
        self.noise_floor
    }

    fn reset_utterance(&mut self) {
        self.speaking = false;
        self.utterance.clear();
        self.pending_onset.clear();
        self.pending_onset_samples = 0;
        self.silence_samples = 0;
        self.peak_rms = 0.0;
    }

    fn push_pre_roll(&mut self, mono: &[f32]) {
        let cap = samples_for_ms(self.sample_rate, self.cfg.pre_roll_ms);
        if cap == 0 {
            return;
        }
        for &s in mono {
            if self.pre_roll.len() >= cap {
                self.pre_roll.pop_front();
            }
            self.pre_roll.push_back(s);
        }
    }

    fn finalize_if_valid(&mut self) -> Option<Vec<f32>> {
        let min_samples = samples_for_ms(self.sample_rate, self.cfg.min_utterance_ms);
        let result = if self.utterance.len() >= min_samples && self.peak_rms >= self.cfg.min_peak_rms
        {
            Some(std::mem::take(&mut self.utterance))
        } else {
            None
        };
        self.reset_utterance();
        result
    }

    /// Feeds interleaved audio, converts internally to mono, and returns a finalized
    /// mono utterance (`f32`) whenever speech ends cleanly or hits `max_utterance_ms`.
    pub fn push_interleaved(&mut self, interleaved: &[f32], channels: usize) -> Option<Vec<f32>> {
        if interleaved.is_empty() || channels == 0 || self.sample_rate == 0 {
            return None;
        }
        let frame_count = interleaved.len() / channels;
        if frame_count == 0 {
            return None;
        }
        let inv_ch = 1.0 / channels as f32;
        let mut mono = Vec::with_capacity(frame_count);
        for frame in interleaved.chunks_exact(channels) {
            let mut sum = 0.0f32;
            for &s in frame {
                if s.is_finite() {
                    sum += s;
                }
            }
            mono.push((sum * inv_ch).clamp(-1.0, 1.0));
        }
        self.push_mono(&mono)
    }

    /// Feeds mono `f32` audio samples and returns a finalized utterance when endpointed.
    pub fn push_mono(&mut self, mono: &[f32]) -> Option<Vec<f32>> {
        if mono.is_empty() || self.sample_rate == 0 {
            return None;
        }
        let rms = compute_rms_level(mono);
        let onset_threshold =
            (self.noise_floor * self.cfg.onset_multiplier).max(self.cfg.min_onset_rms);
        let onset_confirm_samples = samples_for_ms(self.sample_rate, self.cfg.onset_confirm_ms);
        let min_speech_samples =
            samples_for_ms(self.sample_rate, self.cfg.min_speech_before_endpoint_ms);
        let trailing_silence_samples =
            samples_for_ms(self.sample_rate, self.cfg.trailing_silence_ms);
        let max_utterance_samples = samples_for_ms(self.sample_rate, self.cfg.max_utterance_ms);

        if !self.speaking {
            if rms >= onset_threshold {
                self.pending_onset.extend_from_slice(mono);
                self.pending_onset_samples += mono.len();
                self.peak_rms = self.peak_rms.max(rms);
                if self.pending_onset_samples >= onset_confirm_samples {
                    self.speaking = true;
                    self.silence_samples = 0;
                    self.utterance.clear();
                    self.utterance.extend(self.pre_roll.iter().copied());
                    self.utterance.extend_from_slice(&self.pending_onset);
                    self.pending_onset.clear();
                    self.pending_onset_samples = 0;
                    self.pre_roll.clear();
                }
            } else {
                // Slow EMA adaptation during quiet frames.
                let updated = self.noise_floor * 0.96 + rms * 0.04;
                self.noise_floor =
                    updated.clamp(self.cfg.min_noise_floor, self.cfg.max_noise_floor);
                if !self.pending_onset.is_empty() {
                    let discarded = std::mem::take(&mut self.pending_onset);
                    self.push_pre_roll(&discarded);
                    self.pending_onset_samples = 0;
                    self.peak_rms = 0.0;
                }
                self.push_pre_roll(mono);
            }
            return None;
        }

        // Currently speaking.
        self.utterance.extend_from_slice(mono);
        self.peak_rms = self.peak_rms.max(rms);

        let continue_threshold = (onset_threshold * 0.72).max(self.cfg.min_onset_rms * 0.75);
        if rms >= continue_threshold {
            self.silence_samples = 0;
        } else {
            self.silence_samples += mono.len();
        }

        if self.utterance.len() >= max_utterance_samples {
            return self.finalize_if_valid();
        }

        if self.utterance.len() >= min_speech_samples
            && self.silence_samples >= trailing_silence_samples
        {
            return self.finalize_if_valid();
        }

        None
    }
}

fn samples_for_ms(sample_rate: u32, ms: u64) -> usize {
    ((sample_rate as u64).saturating_mul(ms) / 1000) as usize
}

/// Cross-platform microphone recorder that runs the `cpal::Stream` on a dedicated worker thread
/// so `AudioRecorder` remains `Send` on platforms where `cpal::Stream` is `!Send`.
pub struct AudioRecorder {
    worker: Option<RecorderWorker>,
}

impl AudioRecorder {
    pub fn new() -> Self {
        Self { worker: None }
    }

    /// Returns `true` if a recording worker thread is currently active.
    pub fn is_recording(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| !worker.handle.is_finished())
    }

    /// Starts capturing audio from the default input device.
    ///
    /// `metrics_callback` is invoked from the audio callback thread with RMS level (`0.0..=1.0`)
    /// and 7-band Hz spectrum energies of each captured chunk.
    pub fn start(
        &mut self,
        metrics_callback: Arc<dyn Fn(AudioMetrics) + Send + Sync>,
    ) -> Result<(), String> {
        if self.is_recording() {
            return Err("Recording is already in progress.".to_string());
        }

        // Clean up any stale finished worker handle before starting a new session.
        if let Some(stale) = self.worker.take() {
            let _ = stale.stop_tx.send(());
            let _ = stale.handle.join();
        }

        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();

        let handle = thread::Builder::new()
            .name("openfall-audio-recorder".to_string())
            .spawn(move || run_capture_thread(metrics_callback, ready_tx, stop_rx))
            .map_err(|e| format!("Failed to spawn audio recording thread: {e}"))?;

        match ready_rx.recv() {
            Ok(Ok(())) => {
                self.worker = Some(RecorderWorker { stop_tx, handle });
                Ok(())
            }
            Ok(Err(err)) => {
                let _ = handle.join();
                Err(err)
            }
            Err(_) => {
                let worker_result = handle
                    .join()
                    .unwrap_or_else(|_| Err("Audio recording thread panicked unexpectedly.".to_string()));
                Err(worker_result
                    .err()
                    .unwrap_or_else(|| "Audio recording thread exited before starting.".to_string()))
            }
        }
    }

    /// Starts continuous hands-free Live Voice capture, streaming RMS + 7-band Hz metrics
    /// and emitting finalized 16 kHz mono WAV utterances over `utterance_tx`.
    pub fn start_live(
        &mut self,
        metrics_callback: Arc<dyn Fn(AudioMetrics) + Send + Sync>,
        utterance_tx: Sender<Vec<u8>>,
    ) -> Result<(), String> {
        if self.is_recording() {
            return Err("Recording is already in progress.".to_string());
        }
        if let Some(stale) = self.worker.take() {
            let _ = stale.stop_tx.send(());
            let _ = stale.handle.join();
        }

        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();

        let handle = thread::Builder::new()
            .name("openfall-audio-live".to_string())
            .spawn(move || run_live_capture_thread(metrics_callback, utterance_tx, ready_tx, stop_rx))
            .map_err(|e| format!("Failed to spawn live audio thread: {e}"))?;

        match ready_rx.recv() {
            Ok(Ok(())) => {
                self.worker = Some(RecorderWorker { stop_tx, handle });
                Ok(())
            }
            Ok(Err(err)) => {
                let _ = handle.join();
                Err(err)
            }
            Err(_) => {
                let worker_result = handle
                    .join()
                    .unwrap_or_else(|_| Err("Live audio thread panicked unexpectedly.".to_string()));
                Err(worker_result
                    .err()
                    .unwrap_or_else(|| "Live audio thread exited before starting.".to_string()))
            }
        }
    }

    /// Stops an active Live Voice capture session cleanly.
    pub fn stop_live(&mut self) -> Result<(), String> {
        let Some(worker) = self.worker.take() else {
            return Ok(());
        };
        let _ = worker.stop_tx.send(());
        worker
            .handle
            .join()
            .map_err(|_| "Live audio thread panicked unexpectedly.".to_string())??;
        Ok(())
    }

    /// Stops recording, finalizes the capture stream, and returns 16 kHz mono 16-bit PCM WAV bytes.
    pub fn stop(&mut self) -> Result<Vec<u8>, String> {
        let worker = self
            .worker
            .take()
            .ok_or_else(|| "Cannot stop recording: no recording session is active.".to_string())?;

        // Ignore send error in case the capture thread already stopped early.
        let _ = worker.stop_tx.send(());

        worker
            .handle
            .join()
            .map_err(|_| "Audio recording thread panicked unexpectedly.".to_string())?
    }
}

impl Default for AudioRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AudioRecorder {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.stop_tx.send(());
            let _ = worker.handle.join();
        }
    }
}

fn run_capture_thread(
    metrics_callback: Arc<dyn Fn(AudioMetrics) + Send + Sync>,
    ready_tx: Sender<Result<(), String>>,
    stop_rx: mpsc::Receiver<()>,
) -> Result<Vec<u8>, String> {
    let setup = (|| {
        let host = cpal::default_host();
        let device = host.default_input_device().ok_or_else(|| {
            "No microphone input device found. Please connect or enable a microphone and try again."
                .to_string()
        })?;

        let supported_config = device
            .default_input_config()
            .map_err(|e| format!("Failed to read default microphone configuration: {e}"))?;

        let sample_format = supported_config.sample_format();
        let stream_config: StreamConfig = supported_config.into();
        let src_rate = stream_config.sample_rate.0;
        let channels = stream_config.channels as usize;

        if src_rate == 0 || channels == 0 {
            return Err(format!(
                "Microphone reported an invalid audio format ({src_rate} Hz, {channels} channels)."
            ));
        }

        let max_samples = (src_rate as usize)
            .saturating_mul(channels)
            .saturating_mul(MAX_RECORDING_SECS);
        let buffer: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
        let (error_tx, error_rx) = mpsc::sync_channel(1);
        let err_fn = move |err| {
            let _ = error_tx.try_send(err);
        };

        let stream = match sample_format {
            SampleFormat::F32 => {
                let buf = Arc::clone(&buffer);
                let cb = Arc::clone(&metrics_callback);
                let mut ring = SpectrumRing::new(ANALYSIS_WINDOW_LEN);
                device.build_input_stream(
                    &stream_config,
                    move |data: &[f32], _| {
                        let metrics = ring.push_interleaved_and_analyze(data, channels, src_rate);
                        cb(metrics);
                        let mut guard = buf.lock().unwrap_or_else(|e| e.into_inner());
                        append_capped(&mut guard, data, max_samples);
                    },
                    err_fn,
                    None,
                )
            }
            SampleFormat::I16 => {
                let buf = Arc::clone(&buffer);
                let cb = Arc::clone(&metrics_callback);
                let mut ring = SpectrumRing::new(ANALYSIS_WINDOW_LEN);
                device.build_input_stream(
                    &stream_config,
                    move |data: &[i16], _| {
                        let converted: Vec<f32> = data
                            .iter()
                            .map(|&s| (s as f32 / 32768.0).clamp(-1.0, 1.0))
                            .collect();
                        let metrics =
                            ring.push_interleaved_and_analyze(&converted, channels, src_rate);
                        cb(metrics);
                        let mut guard = buf.lock().unwrap_or_else(|e| e.into_inner());
                        append_capped(&mut guard, &converted, max_samples);
                    },
                    err_fn,
                    None,
                )
            }
            SampleFormat::U16 => {
                let buf = Arc::clone(&buffer);
                let cb = Arc::clone(&metrics_callback);
                let mut ring = SpectrumRing::new(ANALYSIS_WINDOW_LEN);
                device.build_input_stream(
                    &stream_config,
                    move |data: &[u16], _| {
                        let converted: Vec<f32> = data
                            .iter()
                            .map(|&s| ((s as f32 - 32768.0) / 32768.0).clamp(-1.0, 1.0))
                            .collect();
                        let metrics =
                            ring.push_interleaved_and_analyze(&converted, channels, src_rate);
                        cb(metrics);
                        let mut guard = buf.lock().unwrap_or_else(|e| e.into_inner());
                        append_capped(&mut guard, &converted, max_samples);
                    },
                    err_fn,
                    None,
                )
            }
            other => {
                return Err(format!(
                    "Unsupported microphone sample format: {other:?}. Expected F32, I16, or U16."
                ));
            }
        }
        .map_err(|e| format!("Failed to open microphone input stream: {e}"))?;

        stream
            .play()
            .map_err(|e| format!("Failed to start microphone capture: {e}"))?;

        Ok((stream, buffer, src_rate, channels, error_rx))
    })();

    let (stream, buffer, src_rate, channels, error_rx) = match setup {
        Ok(parts) => parts,
        Err(err) => {
            let _ = ready_tx.send(Err(err.clone()));
            return Err(err);
        }
    };

    // Signal to the caller that the microphone stream is open and actively capturing.
    let _ = ready_tx.send(Ok(()));

    // Wait until stop() signals or drops the sender.
    let _ = stop_rx.recv();

    // Drop the stream before encoding so callbacks cease before reading the buffer.
    drop(stream);

    if let Ok(err) = error_rx.try_recv() {
        return Err(format!("Microphone capture was interrupted: {err}. Please record again."));
    }

    let captured = {
        let mut guard = buffer.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *guard)
    };

    if captured.is_empty() {
        return Err("No audio was captured from the microphone.".to_string());
    }

    let pcm16 = downsample_to_16k_mono(&captured, src_rate, channels);
    if pcm16.is_empty() {
        return Err("Captured audio buffer was too short to encode.".to_string());
    }

    encode_wav_16k_mono(&pcm16)
}

fn run_live_capture_thread(
    metrics_callback: Arc<dyn Fn(AudioMetrics) + Send + Sync>,
    utterance_tx: Sender<Vec<u8>>,
    ready_tx: Sender<Result<(), String>>,
    stop_rx: mpsc::Receiver<()>,
) -> Result<Vec<u8>, String> {
    let setup = (|| {
        let host = cpal::default_host();
        let device = host.default_input_device().ok_or_else(|| {
            "No microphone input device found. Please connect or enable a microphone and try again."
                .to_string()
        })?;
        let supported_config = device
            .default_input_config()
            .map_err(|e| format!("Failed to read default microphone configuration: {e}"))?;
        let sample_format = supported_config.sample_format();
        let stream_config: StreamConfig = supported_config.into();
        let src_rate = stream_config.sample_rate.0;
        let channels = stream_config.channels as usize;
        if src_rate == 0 || channels == 0 {
            return Err(format!(
                "Microphone reported an invalid audio format ({src_rate} Hz, {channels} channels)."
            ));
        }

        let (error_tx, error_rx) = mpsc::sync_channel(1);
        let err_fn = move |err| {
            let _ = error_tx.try_send(err);
        };

        let emit_chunk = move |samples: &[f32],
                               ring: &mut SpectrumRing,
                               vad: &mut LiveUtteranceDetector,
                               cb: &Arc<dyn Fn(AudioMetrics) + Send + Sync>,
                               tx: &Sender<Vec<u8>>| {
            let mut metrics = ring.push_interleaved_and_analyze(samples, channels, src_rate);
            let utterance = vad.push_interleaved(samples, channels);
            metrics.speaking = vad.is_speaking();
            cb(metrics);
            if let Some(mut mono_utt) = utterance {
                // Boost quiet speech only after detection, with headroom for peaks.
                let peak = mono_utt.iter().copied().map(f32::abs).fold(0.0, f32::max);
                let gain = (0.8 / peak).clamp(1.0, 8.0);
                for sample in &mut mono_utt {
                    *sample *= gain;
                }
                let pcm16 = downsample_to_16k_mono(&mono_utt, src_rate, 1);
                if !pcm16.is_empty() {
                    if let Ok(wav) = encode_wav_16k_mono(&pcm16) {
                        let _ = tx.send(wav);
                    }
                }
            }
        };

        let stream = match sample_format {
            SampleFormat::F32 => {
                let cb = Arc::clone(&metrics_callback);
                let tx = utterance_tx.clone();
                let mut ring = SpectrumRing::new(ANALYSIS_WINDOW_LEN);
                let mut vad = LiveUtteranceDetector::new(src_rate, LiveVadConfig::default());
                device.build_input_stream(
                    &stream_config,
                    move |data: &[f32], _| emit_chunk(data, &mut ring, &mut vad, &cb, &tx),
                    err_fn,
                    None,
                )
            }
            SampleFormat::I16 => {
                let cb = Arc::clone(&metrics_callback);
                let tx = utterance_tx.clone();
                let mut ring = SpectrumRing::new(ANALYSIS_WINDOW_LEN);
                let mut vad = LiveUtteranceDetector::new(src_rate, LiveVadConfig::default());
                device.build_input_stream(
                    &stream_config,
                    move |data: &[i16], _| {
                        let converted: Vec<f32> = data
                            .iter()
                            .map(|&s| (s as f32 / 32768.0).clamp(-1.0, 1.0))
                            .collect();
                        emit_chunk(&converted, &mut ring, &mut vad, &cb, &tx);
                    },
                    err_fn,
                    None,
                )
            }
            SampleFormat::U16 => {
                let cb = Arc::clone(&metrics_callback);
                let tx = utterance_tx.clone();
                let mut ring = SpectrumRing::new(ANALYSIS_WINDOW_LEN);
                let mut vad = LiveUtteranceDetector::new(src_rate, LiveVadConfig::default());
                device.build_input_stream(
                    &stream_config,
                    move |data: &[u16], _| {
                        let converted: Vec<f32> = data
                            .iter()
                            .map(|&s| ((s as f32 - 32768.0) / 32768.0).clamp(-1.0, 1.0))
                            .collect();
                        emit_chunk(&converted, &mut ring, &mut vad, &cb, &tx);
                    },
                    err_fn,
                    None,
                )
            }
            other => {
                return Err(format!(
                    "Unsupported microphone sample format: {other:?}. Expected F32, I16, or U16."
                ));
            }
        }
        .map_err(|e| format!("Failed to open microphone input stream: {e}"))?;

        stream
            .play()
            .map_err(|e| format!("Failed to start microphone capture: {e}"))?;

        Ok((stream, error_rx))
    })();

    let (stream, error_rx) = match setup {
        Ok(parts) => parts,
        Err(err) => {
            let _ = ready_tx.send(Err(err.clone()));
            return Err(err);
        }
    };
    let _ = ready_tx.send(Ok(()));
    while let Err(mpsc::RecvTimeoutError::Timeout) =
        stop_rx.recv_timeout(std::time::Duration::from_millis(100))
    {
        if let Ok(err) = error_rx.try_recv() {
            return Err(format!("Live microphone disconnected: {err}. Reconnect and start voice again."));
        }
    }
    drop(stream);
    Ok(Vec::new())
}

fn append_capped(buf: &mut Vec<f32>, data: &[f32], max_samples: usize) {
    let remaining = max_samples.saturating_sub(buf.len());
    if remaining > 0 {
        buf.extend_from_slice(&data[..data.len().min(remaining)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_capped_respects_limit() {
        let mut buf = vec![0.1, 0.2];
        append_capped(&mut buf, &[0.3, 0.4, 0.5], 4);
        assert_eq!(buf.len(), 4);
        assert_eq!(buf, vec![0.1, 0.2, 0.3, 0.4]);
        append_capped(&mut buf, &[0.6], 4);
        assert_eq!(buf.len(), 4);
    }

    #[test]
    fn boxcar_downsampling_averages_impulse_instead_of_dropping_it() {
        // At 48 kHz -> 16 kHz (ratio 3), point-sampling would miss sample index 1.
        let src = vec![0.0, 0.9, 0.0, 0.0, 0.0, 0.0];
        let out = downsample_to_16k_mono(&src, 48_000, 1);
        assert_eq!(out.len(), 2);
        let expected = (0.3 * i16::MAX as f32).round() as i16;
        assert!((out[0] - expected).abs() <= 2);
        assert_eq!(out[1], 0);
    }

    #[test]
    fn spectrum_bands_detect_low_mid_and_high_sine_frequencies() {
        let sr = 48_000u32;
        let sine = |freq: f32| -> Vec<f32> {
            (0..ANALYSIS_WINDOW_LEN)
                .map(|i| (std::f32::consts::TAU * freq * i as f32 / sr as f32).sin() * 0.4)
                .collect()
        };
        let peak_idx = |bands: &[f32; SPECTRUM_BANDS]| -> usize {
            bands
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(i, _)| i)
                .unwrap()
        };

        let low = compute_spectrum_bands(&sine(110.0), sr);
        assert_eq!(peak_idx(&low), 0, "110 Hz should peak at band 0: {low:?}");
        assert!(low[0] > 0.7);

        let mid = compute_spectrum_bands(&sine(1500.0), sr);
        assert_eq!(peak_idx(&mid), 4, "1500 Hz should peak at band 4: {mid:?}");
        assert!(mid[4] > 0.7);

        let high = compute_spectrum_bands(&sine(4800.0), sr);
        assert_eq!(peak_idx(&high), 6, "4800 Hz should peak at band 6: {high:?}");
        assert!(high[6] > 0.7);

        assert_eq!(compute_spectrum_bands(&[], sr), [0.0; SPECTRUM_BANDS]);
        assert_eq!(compute_spectrum_bands(&[0.0; 1024], sr), [0.0; SPECTRUM_BANDS]);
        assert_eq!(compute_spectrum_bands(&[0.5; 8], sr), [0.0; SPECTRUM_BANDS]);
        assert_eq!(compute_spectrum_bands(&[f32::NAN; 256], sr), [0.0; SPECTRUM_BANDS]);
        assert_eq!(compute_spectrum_bands(&sine(440.0), 0), [0.0; SPECTRUM_BANDS]);
    }

    #[test]
    fn quiet_speech_at_mic_start_survives_a_short_pause_and_ends_promptly() {
        let mut vad = LiveUtteranceDetector::new(48_000, LiveVadConfig::default());
        let speech: Vec<f32> = (0..480).map(|i| (i as f32 * 0.08).sin() * 0.018).collect();
        let quiet = [0.001; 480];
        for block in 0..120 {
            let samples = if (40..75).contains(&block) { &quiet[..] } else { &speech };
            assert!(vad.push_mono(samples).is_none());
        }
        assert!(vad.is_speaking());
        assert!((0..60).any(|_| vad.push_mono(&quiet).is_some()));
        assert!(!vad.is_speaking());
    }

    #[test]
    fn live_vad_filters_silence_and_clicks_preserves_preroll_and_segments_two_utterances() {
        let sr = 16_000u32;
        let chunk = 320usize; // 20 ms
        let mut vad = LiveUtteranceDetector::new(sr, LiveVadConfig::default());
        let quiet = vec![0.002f32; chunk];
        let loud = vec![0.18f32; chunk];

        // 1. Pure silence never emits.
        for _ in 0..40 {
            assert!(vad.push_mono(&quiet).is_none());
        }
        assert!(!vad.is_speaking());

        // 2. Short 40 ms click is ignored.
        assert!(vad.push_mono(&loud).is_none());
        assert!(vad.push_mono(&loud).is_none());
        assert!(vad.push_mono(&quiet).is_none());
        assert!(!vad.is_speaking());

        // 3. First utterance: 500 ms speech -> 560 ms trailing silence -> emits with pre-roll.
        let mut first = None;
        for _ in 0..25 {
            assert!(vad.push_mono(&loud).is_none());
        }
        assert!(vad.is_speaking());
        for _ in 0..42 {
            if let Some(u) = vad.push_mono(&quiet) {
                first = Some(u);
                break;
            }
        }
        let u1 = first.expect("first utterance should finalize");
        // Includes pre-roll (> 25 * 320) plus speech and trailing silence.
        assert!(u1.len() > 25 * chunk, "expected pre-roll in len={}", u1.len());
        assert!(!vad.is_speaking());

        // 4. Second utterance in the same session finalizes cleanly.
        let mut second = None;
        for _ in 0..25 {
            assert!(vad.push_mono(&loud).is_none());
        }
        for _ in 0..42 {
            if let Some(u) = vad.push_mono(&quiet) {
                second = Some(u);
                break;
            }
        }
        assert!(second.is_some(), "second utterance should finalize");

        // 5. Max-duration cap forces finalization without trailing silence.
        let mut forced = None;
        let max_chunks = (12_000 / 20) + 5;
        for _ in 0..max_chunks {
            if let Some(u) = vad.push_mono(&loud) {
                forced = Some(u);
                break;
            }
        }
        assert!(forced.is_some(), "max duration should force finalization");
    }
}
