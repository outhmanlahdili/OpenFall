use std::io::Cursor;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use hound::{SampleFormat as HoundSampleFormat, WavSpec, WavWriter};

/// Target audio sample rate in Hz for speech-to-text encoding (16 kHz mono 16-bit PCM).
pub const TARGET_SAMPLE_RATE: u32 = 16_000;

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
    /// `level_callback` is invoked from the audio callback thread with the RMS level (`0.0..=1.0`)
    /// of each captured chunk.
    pub fn start(&mut self, level_callback: Arc<dyn Fn(f32) + Send + Sync>) -> Result<(), String> {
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
            .spawn(move || run_capture_thread(level_callback, ready_tx, stop_rx))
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
    level_callback: Arc<dyn Fn(f32) + Send + Sync>,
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
                let cb = Arc::clone(&level_callback);
                device.build_input_stream(
                    &stream_config,
                    move |data: &[f32], _| {
                        let level = compute_rms_level(data);
                        cb(level);
                        let mut guard = buf.lock().unwrap_or_else(|e| e.into_inner());
                        append_capped(&mut guard, data, max_samples);
                    },
                    err_fn,
                    None,
                )
            }
            SampleFormat::I16 => {
                let buf = Arc::clone(&buffer);
                let cb = Arc::clone(&level_callback);
                device.build_input_stream(
                    &stream_config,
                    move |data: &[i16], _| {
                        let converted: Vec<f32> = data
                            .iter()
                            .map(|&s| (s as f32 / 32768.0).clamp(-1.0, 1.0))
                            .collect();
                        let level = compute_rms_level(&converted);
                        cb(level);
                        let mut guard = buf.lock().unwrap_or_else(|e| e.into_inner());
                        append_capped(&mut guard, &converted, max_samples);
                    },
                    err_fn,
                    None,
                )
            }
            SampleFormat::U16 => {
                let buf = Arc::clone(&buffer);
                let cb = Arc::clone(&level_callback);
                device.build_input_stream(
                    &stream_config,
                    move |data: &[u16], _| {
                        let converted: Vec<f32> = data
                            .iter()
                            .map(|&s| ((s as f32 - 32768.0) / 32768.0).clamp(-1.0, 1.0))
                            .collect();
                        let level = compute_rms_level(&converted);
                        cb(level);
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
}
