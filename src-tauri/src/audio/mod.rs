pub mod recorder;
pub mod stt;

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

pub use recorder::{
    compute_rms_level, compute_spectrum_bands, downsample_to_16k_mono, encode_wav_16k_mono,
    AudioMetrics, AudioRecorder, LiveUtteranceDetector, LiveVadConfig, SPECTRUM_BANDS,
    SPECTRUM_CENTER_HZ, TARGET_SAMPLE_RATE,
};
pub use stt::{SttClient, SttProvider, DEFAULT_GEMINI_BASE_URL, DEFAULT_GROQ_BASE_URL, DEFAULT_GROQ_MODEL};

/// Current lifecycle state of push-to-talk voice capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceState {
    Idle,
    Recording,
    Transcribing,
}

/// High-level intent derived from a transcribed voice command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceIntent {
    NewTask(String),
    Stop,
    Pause,
    Resume,
    Steer(String),
}

/// Returns `false` for empty strings, pure punctuation, or common Whisper
/// ambient-silence hallucinations so Live Voice only triggers on clear speech.
pub fn is_clear_voice_instruction(transcript: &str) -> bool {
    let normalized = normalize_command_phrase(transcript);
    if normalized.is_empty() {
        return false;
    }
    !matches!(
        normalized.as_str(),
        "you"
            | "thank you"
            | "thanks"
            | "thanks for watching"
            | "thank you for watching"
            | "bye"
            | "bye bye"
            | "goodbye"
            | "um"
            | "uh"
            | "hmm"
            | "ah"
            | "oh"
            | "okay"
            | "ok"
            | "yeah"
            | "yes"
            | "no"
            | "huh"
            | "subtitles"
    )
}

/// Classifies a voice transcript into a control intent, steering message, or new task prompt.
pub fn classify_voice_intent(transcript: &str, agent_busy: bool) -> VoiceIntent {
    let trimmed = transcript.trim();
    if trimmed.is_empty() {
        return VoiceIntent::NewTask(String::new());
    }

    let normalized = normalize_command_phrase(trimmed);
    match normalized.as_str() {
        "stop" | "cancel" | "abort" | "halt" | "stop now" | "stop it" | "stop task"
        | "cancel task" | "never mind" | "nevermind" => VoiceIntent::Stop,
        "pause" | "wait" | "hold on" | "pause task" => VoiceIntent::Pause,
        "resume" | "continue" | "go on" | "keep going" => VoiceIntent::Resume,
        _ if agent_busy => VoiceIntent::Steer(trimmed.to_string()),
        _ => VoiceIntent::NewTask(trimmed.to_string()),
    }
}

fn normalize_command_phrase(input: &str) -> String {
    input
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// RAII guard ensuring `VoiceController` returns to `Idle` once transcription finishes or aborts.
struct TranscribingGuard<'a> {
    state: &'a Mutex<VoiceState>,
}

impl Drop for TranscribingGuard<'_> {
    fn drop(&mut self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if *guard == VoiceState::Transcribing {
            *guard = VoiceState::Idle;
        }
    }
}

/// Thread-safe coordinator combining microphone recording, voice state tracking, and STT calls.
///
/// Lock ordering invariant: whenever both mutexes are held, always lock `state` before `recorder`.
pub struct VoiceController {
    state: Mutex<VoiceState>,
    recorder: Mutex<AudioRecorder>,
    live_active: Mutex<bool>,
    stt: SttClient,
}

impl VoiceController {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(VoiceState::Idle),
            recorder: Mutex::new(AudioRecorder::new()),
            live_active: Mutex::new(false),
            stt: SttClient::new(),
        }
    }

    pub fn state(&self) -> VoiceState {
        *self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn is_live_active(&self) -> bool {
        *self.live_active.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Starts a hands-free continuous Live Voice session.
    pub fn start_live_session(
        &self,
        metrics_cb: Arc<dyn Fn(AudioMetrics) + Send + Sync>,
        utterance_tx: std::sync::mpsc::Sender<Vec<u8>>,
    ) -> Result<(), String> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match *state {
            VoiceState::Idle => {}
            VoiceState::Recording => {
                return Err("Voice session is already active.".to_string());
            }
            VoiceState::Transcribing => {
                return Err("Previous voice command is still transcribing. Please wait a moment.".to_string());
            }
        }
        let mut recorder = self.recorder.lock().unwrap_or_else(|e| e.into_inner());
        recorder.start_live(metrics_cb, utterance_tx)?;
        *state = VoiceState::Recording;
        *self.live_active.lock().unwrap_or_else(|e| e.into_inner()) = true;
        Ok(())
    }

    /// Ends an active Live Voice session without touching any running desktop task.
    pub fn stop_live_session(&self) -> Result<(), String> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut recorder = self.recorder.lock().unwrap_or_else(|e| e.into_inner());
        let res = recorder.stop_live();
        *self.live_active.lock().unwrap_or_else(|e| e.into_inner()) = false;
        *state = VoiceState::Idle;
        res
    }

    /// Transcribes one segmented WAV utterance while keeping the Live Voice mic open.
    pub async fn transcribe_wav(
        &self,
        provider: &SttProvider,
        wav_bytes: Vec<u8>,
    ) -> Result<String, String> {
        self.stt.transcribe(provider, wav_bytes).await
    }

    /// Starts push-to-talk recording if currently `Idle`.
    pub fn start_recording(
        &self,
        metrics_cb: Arc<dyn Fn(AudioMetrics) + Send + Sync>,
    ) -> Result<(), String> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match *state {
            VoiceState::Idle => {}
            VoiceState::Recording => {
                return Err("Voice recording is already in progress.".to_string());
            }
            VoiceState::Transcribing => {
                return Err(
                    "Previous voice command is still transcribing. Please wait a moment."
                        .to_string(),
                );
            }
        }

        let mut recorder = self.recorder.lock().unwrap_or_else(|e| e.into_inner());
        recorder.start(metrics_cb)?;
        *state = VoiceState::Recording;
        Ok(())
    }

    /// Stops recording, transitions to `Transcribing`, calls the STT provider, and resets to `Idle`.
    pub async fn stop_and_transcribe(&self, provider: &SttProvider) -> Result<String, String> {
        let wav_bytes = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if *state != VoiceState::Recording {
                return Err("Cannot transcribe: voice recording is not active.".to_string());
            }

            let mut recorder = self.recorder.lock().unwrap_or_else(|e| e.into_inner());
            match recorder.stop() {
                Ok(bytes) => {
                    *state = VoiceState::Transcribing;
                    bytes
                }
                Err(err) => {
                    *state = VoiceState::Idle;
                    return Err(err);
                }
            }
        };

        // Ensures state always returns to Idle even if the awaiting future is cancelled.
        let _guard = TranscribingGuard { state: &self.state };
        self.stt.transcribe(provider, wav_bytes).await
    }

    /// Cancels an active recording session and discards any buffered audio.
    pub fn cancel_recording(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut recorder = self.recorder.lock().unwrap_or_else(|e| e.into_inner());

        if recorder.is_recording() {
            let _ = recorder.stop();
        }
        if *state == VoiceState::Recording {
            *state = VoiceState::Idle;
        }
    }
}

impl Default for VoiceController {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hound::{SampleFormat as HoundSampleFormat, WavReader};
    use std::io::Cursor;

    #[test]
    fn rms_level_handles_empty_silence_signal_and_clamping() {
        assert_eq!(compute_rms_level(&[]), 0.0);
        assert_eq!(compute_rms_level(&[0.0; 128]), 0.0);
        assert!((compute_rms_level(&[0.5; 64]) - 0.5).abs() < 1e-5);
        assert!((compute_rms_level(&[-1.0, 1.0, -1.0, 1.0]) - 1.0).abs() < 1e-5);
        assert_eq!(compute_rms_level(&[2.5, -3.0]), 1.0);
        assert_eq!(compute_rms_level(&[f32::NAN, f32::INFINITY, 0.0]), 0.0);
    }

    #[test]
    fn downsample_handles_empty_and_zero_params() {
        assert!(downsample_to_16k_mono(&[], 48_000, 2).is_empty());
        assert!(downsample_to_16k_mono(&[0.1, 0.2], 0, 2).is_empty());
        assert!(downsample_to_16k_mono(&[0.1, 0.2], 48_000, 0).is_empty());
        assert!(downsample_to_16k_mono(&[0.1], 48_000, 2).is_empty());
    }

    #[test]
    fn downsample_averages_stereo_and_preserves_16k_length() {
        // Stereo: left = 1.0, right = -1.0 cancels out to 0.0
        let canceling: Vec<f32> = vec![1.0, -1.0, 0.5, -0.5, 0.25, -0.25];
        let mono = downsample_to_16k_mono(&canceling, TARGET_SAMPLE_RATE, 2);
        assert_eq!(mono, vec![0, 0, 0]);

        // Stereo: left = 0.0, right = 1.0 averages to 0.5
        let half = downsample_to_16k_mono(&[0.0, 1.0], TARGET_SAMPLE_RATE, 2);
        assert_eq!(half.len(), 1);
        assert!((half[0] as f32 - (0.5 * i16::MAX as f32)).abs() <= 1.0);

        // Out-of-range samples clamp safely to i16 bounds
        let clipped = downsample_to_16k_mono(&[-5.0, 5.0], TARGET_SAMPLE_RATE, 1);
        assert_eq!(clipped, vec![i16::MIN, i16::MAX]);
    }

    #[test]
    fn downsample_48k_stereo_and_44k1_mono_to_16k() {
        // 48 kHz stereo for 1 second -> 16,000 mono samples
        let src_48k_stereo: Vec<f32> = (0..48_000)
            .flat_map(|i| {
                let s = (i as f32 / 48_000.0 * std::f32::consts::TAU * 440.0).sin() * 0.5;
                [s, s]
            })
            .collect();
        let out_48k = downsample_to_16k_mono(&src_48k_stereo, 48_000, 2);
        assert_eq!(out_48k.len(), 16_000);

        // 44.1 kHz mono for 1 second -> 16,000 mono samples
        let src_44k1_mono: Vec<f32> = (0..44_100)
            .map(|i| (i as f32 / 44_100.0 * std::f32::consts::TAU * 440.0).sin() * 0.5)
            .collect();
        let out_44k1 = downsample_to_16k_mono(&src_44k1_mono, 44_100, 1);
        assert_eq!(out_44k1.len(), 16_000);

        // Verify waveform polarity/interpolation on a linear ramp at 32 kHz
        let ramp_32k: Vec<f32> = (0..8).map(|i| i as f32 / 8.0).collect();
        let ramp_16k = downsample_to_16k_mono(&ramp_32k, 32_000, 1);
        assert_eq!(ramp_16k.len(), 4);
        for window in ramp_16k.windows(2) {
            assert!(window[1] > window[0]);
        }
    }

    #[test]
    fn encode_wav_writes_valid_16k_mono_pcm_header_and_samples() {
        let samples: Vec<i16> = vec![0, 1000, -1000, i16::MAX, i16::MIN, 42];
        let wav_bytes = encode_wav_16k_mono(&samples).expect("WAV encoding should succeed");

        assert_eq!(&wav_bytes[0..4], b"RIFF");
        assert_eq!(&wav_bytes[8..12], b"WAVE");
        assert_eq!(wav_bytes.len(), 44 + samples.len() * 2);

        let mut reader = WavReader::new(Cursor::new(wav_bytes)).expect("valid WAV header");
        let spec = reader.spec();
        assert_eq!(spec.channels, 1);
        assert_eq!(spec.sample_rate, TARGET_SAMPLE_RATE);
        assert_eq!(spec.bits_per_sample, 16);
        assert_eq!(spec.sample_format, HoundSampleFormat::Int);

        let decoded: Vec<i16> = reader
            .samples::<i16>()
            .map(|r| r.expect("sample decode ok"))
            .collect();
        assert_eq!(decoded, samples);
    }

    #[test]
    fn classify_voice_intent_covers_commands_busy_and_idle() {
        assert_eq!(classify_voice_intent("", false), VoiceIntent::NewTask(String::new()));
        assert_eq!(classify_voice_intent("   \t\n ", true), VoiceIntent::NewTask(String::new()));

        for phrase in ["stop", "Stop!", "  cancel. ", "ABORT", "halt", "stop   now!", "stop, now!"] {
            assert_eq!(classify_voice_intent(phrase, false), VoiceIntent::Stop);
            assert_eq!(classify_voice_intent(phrase, true), VoiceIntent::Stop);
        }

        for phrase in ["pause", "Wait.", "  Hold on! "] {
            assert_eq!(classify_voice_intent(phrase, false), VoiceIntent::Pause);
            assert_eq!(classify_voice_intent(phrase, true), VoiceIntent::Pause);
        }

        for phrase in ["resume", "Continue!", "go   on."] {
            assert_eq!(classify_voice_intent(phrase, false), VoiceIntent::Resume);
            assert_eq!(classify_voice_intent(phrase, true), VoiceIntent::Resume);
        }

        assert_eq!(
            classify_voice_intent("  Open Notepad and type hello ", false),
            VoiceIntent::NewTask("Open Notepad and type hello".to_string())
        );
        assert_eq!(
            classify_voice_intent("  Scroll down a bit ", true),
            VoiceIntent::Steer("Scroll down a bit".to_string())
        );
        assert_eq!(classify_voice_intent("stop it please", true), VoiceIntent::Steer("stop it please".to_string()));
        assert_eq!(classify_voice_intent("stop it!", true), VoiceIntent::Stop);
        assert_eq!(classify_voice_intent("never mind", true), VoiceIntent::Stop);
        assert_eq!(classify_voice_intent("keep going", true), VoiceIntent::Resume);
    }

    #[test]
    fn clear_voice_instruction_filters_whisper_ambient_hallucinations() {
        for noise in ["", "   ", "...", "you", "Thank you.", "thanks for watching", "um", "hmm"] {
            assert!(!is_clear_voice_instruction(noise), "should filter {noise:?}");
        }
        for cmd in [
            "Open Paint and draw a person.",
            "Open Notepad",
            "scroll down",
            "click back",
            "stop",
            "pause",
            "resume",
            "Actually open Bluetooth instead",
        ] {
            assert!(is_clear_voice_instruction(cmd), "should accept {cmd:?}");
        }
    }
}
