//! Parity Harness: runs the Python WhisperX oracle and compares it with a native run.

mod expected_outputs;
mod fixture_suite;
mod preflight;
#[cfg(test)]
mod test_support;
mod transcript_comparison;

pub use fixture_suite::run_parity_fixture_suite;
pub use preflight::run_parity_preflight;

use std::fs;

use expected_outputs::normalize_space;
use media_core::TranscriptionContract;
use transcript_comparison::{compare_diagnostics, compare_transcripts, compare_vad_segments};

use crate::config::{
    ensure_whisperx_compat_enabled, AsrConfig, AsrProvider, ExpectedTranscriptTarget, InputSource,
    NativeWhisperxConfig, NativeWhisperxError, ParityComparisonConfig, ParityConfig, ParityReport,
    ParityTolerance, TranslationConfig, WhisperxOracleConfig,
};
use crate::transcript_contract::TranscriptionContractExt;
use crate::{import_whisperx_json, run, NativeWhisperxReport};

/// Executes the Python WhisperX oracle for explicit parity or golden generation.
///
/// Requires the non-default `whisperx-compat` feature. The oracle uses
/// `config.asr.external_whisperx` and forces the oracle provider; ordinary
/// transcription entrypoints always reject external-provider configurations.
pub fn run_whisperx_oracle(
    mut config: NativeWhisperxConfig,
) -> Result<NativeWhisperxReport, NativeWhisperxError> {
    ensure_whisperx_compat_enabled("Python WhisperX parity oracle")?;
    config.asr.provider = AsrProvider::ExternalWhisperX;
    crate::workflow::run_whisperx_oracle_workflow(config)
}

pub fn compare_with_whisperx(config: ParityConfig) -> Result<ParityReport, NativeWhisperxError> {
    ensure_whisperx_compat_enabled("Python WhisperX parity oracle")?;
    let mut native_asr = config.native_asr;
    native_asr.provider = AsrProvider::Native;
    native_asr.language = config.language.clone();
    let whisperx_asr =
        whisperx_reference_asr_config(&native_asr, config.language.clone(), config.whisperx);
    let translation = config.translation;
    let alignment = config.alignment;
    let vad = config.vad;
    let diarization = config.diarization;
    let whisperx_diarization = config
        .whisperx_diarization
        .unwrap_or_else(|| diarization.clone());

    let native_report = run(NativeWhisperxConfig {
        input: InputSource::Path {
            path: config.input.clone(),
        },
        asr: native_asr,
        translation,
        vad: vad.clone(),
        alignment: alignment.clone(),
        diarization: diarization.clone(),
        output: config.output.clone(),
    })?;

    let whisperx_report = run_whisperx_oracle(NativeWhisperxConfig {
        input: InputSource::Path { path: config.input },
        asr: whisperx_asr,
        translation: TranslationConfig::default(),
        vad,
        alignment,
        diarization: whisperx_diarization,
        output: config.output,
    })?;

    let expected = config
        .expected_json
        .map(|path| fs::read(path).map_err(NativeWhisperxError::Io))
        .transpose()?
        .map(|bytes| import_whisperx_json(&bytes))
        .transpose()?;

    let mut comparison = compare_transcripts(
        &native_report.transcript,
        &whisperx_report.transcript,
        ParityTolerance::default(),
        &config.comparison,
    );
    comparison.diagnostic_differences =
        compare_diagnostics(&native_report.diagnostics, &whisperx_report.diagnostics);
    compare_vad_segments(
        &native_report.vad_segments,
        &whisperx_report.vad_segments,
        ParityTolerance::default(),
        &config.comparison,
        &mut comparison,
    );

    let (expected_segment_count_matches, expected_text_matches) = expected_transcript_matches(
        expected.as_ref(),
        config.expected_target,
        &native_report.transcript,
        &whisperx_report.transcript,
        &config.comparison,
    );

    Ok(ParityReport {
        native_report,
        whisperx_report,
        expected,
        expected_target: config.expected_target,
        comparison,
        expected_segment_count_matches,
        expected_text_matches,
    })
}

fn whisperx_reference_asr_config(
    native_asr: &AsrConfig,
    language: Option<String>,
    external_whisperx: WhisperxOracleConfig,
) -> AsrConfig {
    AsrConfig {
        provider: AsrProvider::ExternalWhisperX,
        task: native_asr.task,
        language,
        device: native_asr.device,
        device_index: native_asr.device_index.clone(),
        compute_type: native_asr.compute_type.clone(),
        external_whisperx,
        ..AsrConfig::default()
    }
}

pub(crate) fn expected_transcript_matches(
    expected: Option<&TranscriptionContract>,
    expected_target: ExpectedTranscriptTarget,
    native_transcript: &TranscriptionContract,
    whisperx_transcript: &TranscriptionContract,
    comparison: &ParityComparisonConfig,
) -> (Option<bool>, Option<bool>) {
    let Some(expected) = expected else {
        return (None, None);
    };
    let comparison_transcript = match expected_target {
        ExpectedTranscriptTarget::Native => native_transcript,
        ExpectedTranscriptTarget::Whisperx => whisperx_transcript,
    };
    (
        comparison
            .segment_count
            .then_some(expected.segments.len() == comparison_transcript.segments.len()),
        comparison.text.then_some(
            normalize_space(&expected.text_or_joined())
                == normalize_space(&comparison_transcript.text_or_joined()),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parity::fixture_suite::parity_fixture_case_passed;
    use crate::parity::test_support::{fixture_parity_report, WHISPERX_SAMPLE};

    #[test]
    fn whisperx_reference_uses_the_native_fixture_device_target() {
        let native = AsrConfig {
            task: crate::TranscriptionTask::Translate,
            device: crate::DevicePreference::Cuda,
            device_index: Some("1".to_string()),
            compute_type: Some("float16".to_string()),
            ..AsrConfig::default()
        };

        let reference = whisperx_reference_asr_config(
            &native,
            Some("de".to_string()),
            WhisperxOracleConfig::default(),
        );

        assert_eq!(reference.provider, AsrProvider::ExternalWhisperX);
        assert_eq!(reference.task, crate::TranscriptionTask::Translate);
        assert_eq!(reference.device, crate::DevicePreference::Cuda);
        assert_eq!(reference.device_index.as_deref(), Some("1"));
        assert_eq!(reference.compute_type.as_deref(), Some("float16"));
        assert_eq!(reference.language.as_deref(), Some("de"));
    }

    #[test]
    fn compare_with_whisperx_expected_target_uses_whisperx_transcript() {
        let expected = import_whisperx_json(WHISPERX_SAMPLE).expect("fixture should import");
        let whisperx = expected.clone();
        let mut native = expected.clone();
        native.segments[0].text = "native transcript mismatch".to_string();
        native.segments.pop();

        let (expected_segment_count_matches, expected_text_matches) = expected_transcript_matches(
            Some(&expected),
            ExpectedTranscriptTarget::Whisperx,
            &native,
            &whisperx,
            &ParityComparisonConfig::default(),
        );

        assert_eq!(expected_text_matches, Some(true));
        assert_eq!(expected_segment_count_matches, Some(true));

        let mut report = fixture_parity_report();
        report.expected_target = ExpectedTranscriptTarget::Whisperx;
        report.expected_text_matches = expected_text_matches;
        report.expected_segment_count_matches = expected_segment_count_matches;
        report.comparison.differences =
            vec!["report-only: native transcript differs from WhisperX transcript".to_string()];

        assert!(parity_fixture_case_passed(&report, &[], &[]));
    }

    #[test]
    fn expected_transcript_checks_are_disabled_for_vad_only_comparison() {
        let expected = import_whisperx_json(WHISPERX_SAMPLE).expect("fixture should import");
        let mut native = expected.clone();
        native.text = Some("different".to_string());
        native.segments.clear();
        let comparison = ParityComparisonConfig {
            text: false,
            segment_count: false,
            ..ParityComparisonConfig::default()
        };

        let matches = expected_transcript_matches(
            Some(&expected),
            ExpectedTranscriptTarget::Native,
            &native,
            &expected,
            &comparison,
        );

        assert_eq!(matches, (None, None));
    }
}
