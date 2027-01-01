//! Where the time of Near-Live Windows goes, beside the finite workflow on the
//! same clip.
//!
//! Ignored by default: it needs a cached model and a speech clip, and wall
//! time depends on the machine. `bash scripts/measure-live-speed.sh` prepares
//! the clip, pins the threads and runs it. Its assertions count work and do
//! not depend on the machine: one model load for all windows, and one decode
//! pass per window.

use std::time::Instant;

use audio_analysis_transcription::TranscriptionPipelineResponse;

use super::{run_live_asr_window_response, TranscriptionSession};
use crate::config::{
    AlignmentConfig, AsrConfig, AsrProvider, InputSource, NativeWhisperxConfig, VadConfig,
    VadMethod,
};
use crate::config_mapping::build_transcription_request;
use crate::{
    LivePcmIngestionSession, LivePcmWindow, LivePcmWindowProcessor, LiveTranscriptEvent,
    LiveTranscriptionProgressObserver, LiveWindowProcessingError, LiveWindowingConfig,
    LIVE_PCM_SAMPLE_RATE,
};

/// Mono 16 kHz `f32le` PCM, the format `live-transcribe` reads from FFmpeg.
const PCM_VARIABLE: &str = "NATIVE_WHISPERX_LIVE_SPEED_PCM";
const MODEL_VARIABLE: &str = "NATIVE_WHISPERX_LIVE_SPEED_MODEL";

/// The request `live-transcribe` makes for a window, and for the finite run
/// the same request for the whole clip.
fn asr_config(samples: Vec<f32>, model: &str) -> NativeWhisperxConfig {
    NativeWhisperxConfig {
        input: InputSource::Samples {
            samples,
            sample_rate: LIVE_PCM_SAMPLE_RATE,
            channels: 1,
            source: None,
        },
        asr: AsrConfig {
            provider: AsrProvider::Native,
            model_id: model.to_string(),
            model_cache_only: true,
            ..AsrConfig::default()
        },
        translation: Default::default(),
        vad: VadConfig {
            method: VadMethod::Energy,
            ..VadConfig::default()
        },
        alignment: AlignmentConfig {
            enabled: false,
            ..AlignmentConfig::default()
        },
        diarization: Default::default(),
        output: Default::default(),
    }
}

/// One ASR call, split by the diagnostics of its response.
struct TimeSplit {
    label: String,
    audio_seconds: f64,
    wall_seconds: f64,
    model_load_seconds: f64,
    vad_seconds: f64,
    encoder_seconds: f64,
    decoder_seconds: f64,
    /// Inside the ASR provider and neither encoder nor decoder: log-mel
    /// features, logits and token choice.
    other_asr_seconds: f64,
    generated_tokens: usize,
    temperatures: usize,
    /// Pieces of audio the encoder saw and the decoder then decoded: the
    /// speech chunks of the call and, with timestamp tokens, every tail the
    /// model had left unread.
    encoded_windows: usize,
    /// One per encoded window, and one more for each reason a timestamp
    /// decode was discarded and the window decoded again as plain text. The
    /// response names a reason once, so this is a lower bound for a call with
    /// several speech chunks.
    decode_passes: usize,
    model_loaded: bool,
    timestamp_tokens_requested: bool,
    text: String,
}

impl TimeSplit {
    fn new(
        label: String,
        audio_seconds: f64,
        wall_seconds: f64,
        response: &TranscriptionPipelineResponse,
    ) -> Self {
        let value = |key: &str| {
            response
                .diagnostics
                .iter()
                .find_map(|entry| entry.strip_prefix(key)?.strip_prefix('='))
        };
        let seconds = |key: &str| value(key).and_then(|raw| raw.parse().ok()).unwrap_or(0.0);
        let count = |key: &str| {
            value(key)
                .and_then(|raw| raw.parse::<usize>().ok())
                .unwrap_or(0)
        };
        let encoder_seconds = seconds("phaseTiming.encoderSeconds");
        let decoder_seconds = seconds("phaseTiming.decoderSeconds");
        // The window that only detects the language is encoded and not decoded.
        let encoded_windows = count("encodedWindowCount")
            .saturating_sub(usize::from(value("languageDetection").is_some()));
        let timing_fallbacks = response
            .diagnostics
            .iter()
            .filter(|entry| entry.starts_with("timingFallback="))
            .count();
        Self {
            label,
            audio_seconds,
            wall_seconds,
            model_load_seconds: seconds("phaseAsrModelLoadSeconds"),
            vad_seconds: seconds("phaseVadSeconds"),
            encoder_seconds,
            decoder_seconds,
            other_asr_seconds: seconds("phaseTiming.asrSeconds")
                - encoder_seconds
                - decoder_seconds,
            generated_tokens: count("generatedTokenCount"),
            temperatures: value("temperatureFallbackAttempts")
                .map_or(0, |raw| raw.split(',').count()),
            encoded_windows,
            decode_passes: encoded_windows + timing_fallbacks,
            model_loaded: value("asrModelSession") == Some("loaded"),
            timestamp_tokens_requested: value("timestampTokensRequested") == Some("true"),
            text: response
                .transcript
                .segments
                .iter()
                .map(|segment| segment.text.trim())
                .collect::<Vec<_>>()
                .join(" "),
        }
    }

    /// Outside VAD, model load and the ASR provider: building the request,
    /// copying samples, resolving the model in the cache.
    fn around_seconds(&self) -> f64 {
        self.wall_seconds
            - self.model_load_seconds
            - self.vad_seconds
            - self.encoder_seconds
            - self.decoder_seconds
            - self.other_asr_seconds
    }

    fn print(&self) {
        println!(
            "{:<12} {:>6.2} {:>7.2} {:>6.2} {:>6.3} {:>7.2} {:>7.2} {:>6.2} {:>6.2} {:>6} {:>5} {:>7} {:>6}  {}",
            self.label,
            self.audio_seconds,
            self.wall_seconds,
            self.model_load_seconds,
            self.vad_seconds,
            self.encoder_seconds,
            self.decoder_seconds,
            self.other_asr_seconds,
            self.around_seconds(),
            self.generated_tokens,
            self.temperatures,
            self.encoded_windows,
            self.decode_passes,
            self.text
        );
    }
}

struct TimedWindows {
    models: TranscriptionSession,
    model: String,
    splits: Vec<TimeSplit>,
}

impl LivePcmWindowProcessor for TimedWindows {
    fn process_window(
        &mut self,
        window: LivePcmWindow,
        progress: &mut dyn LiveTranscriptionProgressObserver,
    ) -> Result<Vec<LiveTranscriptEvent>, LiveWindowProcessingError> {
        let audio_seconds = window.end_seconds - window.start_seconds;
        let label = format!("{:.1}-{:.1}", window.start_seconds, window.end_seconds);
        let config = asr_config(window.samples, &self.model);
        let started = Instant::now();
        let response = run_live_asr_window_response(
            &mut self.models,
            &config,
            "live-speed",
            window.window_index,
            progress,
        )
        .map_err(|error| LiveWindowProcessingError::new(error.to_string()))?;
        self.splits.push(TimeSplit::new(
            label,
            audio_seconds,
            started.elapsed().as_secs_f64(),
            &response,
        ));
        Ok(Vec::new())
    }
}

fn load_average() -> String {
    std::fs::read_to_string("/proc/loadavg").map_or_else(
        |_| "unavailable".to_string(),
        |load| load.trim().to_string(),
    )
}

#[test]
#[ignore = "needs a cached model and a speech clip; run `bash scripts/measure-live-speed.sh`"]
fn live_windows_load_the_model_once_and_decode_each_window_once() {
    let pcm_path = std::env::var(PCM_VARIABLE)
        .unwrap_or_else(|_| panic!("set {PCM_VARIABLE} to mono 16 kHz f32le PCM"));
    let model = std::env::var(MODEL_VARIABLE).unwrap_or_else(|_| "tiny.en".to_string());
    let pcm = std::fs::read(&pcm_path).expect("the PCM clip should be readable");
    let samples = pcm
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect::<Vec<_>>();
    let clip_seconds = samples.len() as f64 / f64::from(LIVE_PCM_SAMPLE_RATE);
    let windowing = LiveWindowingConfig::default();

    println!("model {model}, clip {clip_seconds:.2} s, {pcm_path}");
    println!(
        "threads: {} available, RAYON_NUM_THREADS={}",
        std::thread::available_parallelism().map_or(0, usize::from),
        std::env::var("RAYON_NUM_THREADS").unwrap_or_else(|_| "unset".to_string())
    );
    println!("load before: {}", load_average());
    println!(
        "{:<12} {:>6} {:>7} {:>6} {:>6} {:>7} {:>7} {:>6} {:>6} {:>6} {:>5} {:>7} {:>6}  text",
        "seconds",
        "audio",
        "wall",
        "load",
        "vad",
        "encoder",
        "decoder",
        "other",
        "around",
        "tokens",
        "temps",
        "encoded",
        "passes"
    );

    let mut windows = TimedWindows {
        models: TranscriptionSession::new(),
        model: model.clone(),
        splits: Vec::new(),
    };
    let live_started = Instant::now();
    let report = LivePcmIngestionSession::new("live-speed", windowing)
        .expect("the default windowing should be valid")
        .ingest_reader(&mut pcm.as_slice(), &mut windows);
    let live_seconds = live_started.elapsed().as_secs_f64();
    assert!(!report.failed(), "live ingestion failed: {report:?}");
    for split in &windows.splits {
        split.print();
    }

    let config = asr_config(samples, &model);
    let request = build_transcription_request(&config).expect("the finite request should map");
    let finite_started = Instant::now();
    let response = TranscriptionSession::new()
        .execute(request, &config, None)
        .expect("the finite run should transcribe the clip");
    let finite = TimeSplit::new(
        "finite".to_string(),
        clip_seconds,
        finite_started.elapsed().as_secs_f64(),
        &response,
    );
    finite.print();
    println!("load after: {}", load_average());

    let mut walls = windows
        .splits
        .iter()
        .map(|split| split.wall_seconds)
        .collect::<Vec<_>>();
    walls.sort_by(f64::total_cmp);
    let window_seconds = walls.iter().sum::<f64>();
    println!(
        "live: {} windows in {live_seconds:.2} s ({:.2} s outside the windows), real-time factor {:.2}",
        walls.len(),
        live_seconds - window_seconds,
        live_seconds / clip_seconds
    );
    println!(
        "live window: median {:.2} s, range {:.2} to {:.2} s, {} of {} within the {:.1} s hop",
        walls[walls.len() / 2],
        walls[0],
        walls[walls.len() - 1],
        walls
            .iter()
            .filter(|wall| **wall < windowing.hop_seconds)
            .count(),
        walls.len(),
        windowing.hop_seconds
    );
    println!(
        "finite: {:.2} s, real-time factor {:.2}",
        finite.wall_seconds,
        finite.wall_seconds / clip_seconds
    );

    assert_eq!(
        windows
            .splits
            .iter()
            .filter(|split| split.model_loaded)
            .count(),
        1,
        "a live session loads its model once for all windows"
    );
    assert!(
        windows.splits[0].model_loaded,
        "the first window loads the model"
    );
    for split in &windows.splits {
        assert_eq!(
            (split.decode_passes, split.timestamp_tokens_requested),
            (split.encoded_windows, false),
            "the speech of window {} is encoded and decoded once, as plain text",
            split.label
        );
    }
}
