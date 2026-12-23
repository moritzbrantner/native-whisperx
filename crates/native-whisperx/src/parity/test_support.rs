//! Transcript and fixture builders shared by the Parity Harness tests.

use std::path::PathBuf;

use audio_analysis_transcription::TranscriptionPipelineResponse;
use media_core::TranscriptionContract;

use crate::config::{
    AlignmentConfig, AsrConfig, DiarizationConfig, ExpectedTranscriptTarget, NativeWhisperxReport,
    OutputConfig, ParityComparison, ParityComparisonConfig, ParityFixtureCase, ParityReport,
    ParityTolerance, TranslationConfig, VadConfig, WhisperxOracleConfig,
};
use crate::import_whisperx_json;

pub(crate) const WHISPERX_SAMPLE: &[u8] =
    include_bytes!("../../../../tests/fixtures/whisperx-parity-sample.json");

pub(crate) fn mutate_transcript(
    transcript: &TranscriptionContract,
    mutate: impl FnOnce(&mut serde_json::Value),
) -> TranscriptionContract {
    let mut value = serde_json::to_value(transcript).expect("transcript should serialize");
    mutate(&mut value);
    serde_json::from_value(value).expect("mutated transcript should remain valid")
}

pub(crate) fn minimal_fixture(name: &str, gating: bool, input: &str) -> ParityFixtureCase {
    ParityFixtureCase {
        name: name.to_string(),
        gating,
        input: PathBuf::from(input),
        clip_seconds: None,
        timeout_seconds: None,
        expected_json: None,
        expected_target: ExpectedTranscriptTarget::Native,
        comparison: ParityComparisonConfig::default(),
        expected_outputs: Vec::new(),
        native_asr: AsrConfig::default(),
        translation: TranslationConfig::default(),
        vad: VadConfig::default(),
        alignment: AlignmentConfig::default(),
        diarization: DiarizationConfig::default(),
        whisperx_diarization: None,
        whisperx: WhisperxOracleConfig::default(),
        language: None,
        output: OutputConfig::default(),
        required_diagnostics: Vec::new(),
        benchmark_gate: crate::config::ParityBenchmarkGate::default(),
    }
}

pub(crate) fn fixture_parity_report() -> ParityReport {
    let native_report = NativeWhisperxReport::from_pipeline_response(
        fixture_response_with_chars(),
        Vec::new(),
        Default::default(),
    );
    let whisperx_report = native_report.clone();
    ParityReport {
        native_report,
        whisperx_report,
        expected: None,
        expected_target: ExpectedTranscriptTarget::Native,
        comparison: ParityComparison {
            text_matches: true,
            language_matches: Some(true),
            segment_text_matches: Some(true),
            word_text_matches: Some(true),
            char_count_matches: Some(true),
            char_content_matches: Some(true),
            segment_count_matches: true,
            word_count_matches: true,
            segment_timing_matches: true,
            word_timing_matches: true,
            speaker_turns_match: true,
            vad_segment_count_matches: None,
            vad_segment_timing_matches: None,
            confidence_compared: true,
            passed: true,
            tolerance: ParityTolerance::default(),
            differences: Vec::new(),
            diagnostic_differences: Vec::new(),
        },
        expected_segment_count_matches: None,
        expected_text_matches: None,
    }
}

pub(crate) fn fixture_response_with_chars() -> TranscriptionPipelineResponse {
    let mut transcript = import_whisperx_json(WHISPERX_SAMPLE).expect("fixture should import");
    transcript = mutate_transcript(&transcript, |value| {
        value["segments"][0]["chars"] = serde_json::json!([{
            "char": "h",
            "start": 0.0,
            "end": 0.1,
            "score": 0.9
        }]);
    });
    TranscriptionPipelineResponse {
        accepted: true,
        operation: "audio.transcription.transcribe".to_string(),
        provider: "fixture".to_string(),
        model_id: "fixture".to_string(),
        transcript,
        vad_segments: Vec::new(),
        alignment: None,
        diarization: None,
        artifacts: Vec::new(),
        diagnostics: Vec::new(),
    }
}
