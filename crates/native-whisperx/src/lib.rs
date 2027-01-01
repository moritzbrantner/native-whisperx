#![doc = include_str!("../README.md")]

mod review;
mod speaker_directory;
pub use review::{
    export_reviewed_transcription, export_reviewed_transcription_layer,
    import_review_transcription, review_transcription, review_translation_source,
    translation_source_transcription, ReviewExportLayer, ReviewedTranscription, SegmentCorrection,
};

pub use media_core::{TranscriptSegmentContract, TranscriptionContract};
pub use speaker_directory::{
    create_speaker_library, delete_speaker_profile, global_speaker_directory,
    list_speaker_profiles, local_speaker_directory, prepare_speaker_library_export,
    prepare_speaker_library_import, read_speaker_directory_state, rebuild_speaker_trace,
    reject_draft_speaker_profile_creation, resolve_speaker_directory, speaker_library_path,
    speaker_trace_path, update_speaker_profile, validate_speaker_library,
    validate_speaker_library_file, ResolvedSpeakerDirectory, ResolvedSpeakerDirectoryScope,
    SpeakerCorrectionRange, SpeakerDirectoryScope, SpeakerDirectorySelection,
    SpeakerDirectoryState, SpeakerDirectoryStateScope, SpeakerLibraryExportPreview,
    SpeakerLibraryExportSummary, SpeakerLibraryImportMode, SpeakerLibraryImportPreview,
    SpeakerLibraryImportSummary, SpeakerLibraryState, SpeakerLibraryTransferReceipt,
    SpeakerLibraryValidation, SpeakerLibraryValidationStatus, SpeakerProfileEdit,
    SpeakerProfileState, SpeakerProfileSummary, SpeakerTrace, SpeakerTraceError, SpeakerTraceFile,
    SpeakerTraceRebuildReport, SpeakerTraceRebuildStats, SpeakerTraceSpan, SpeakerTraceSpeaker,
    SpeakerTraceSpeakerKind, SpeakerTraceState, SpeakerTraceStateStatus,
    GLOBAL_SPEAKER_DIRECTORY_APP, GLOBAL_SPEAKER_DIRECTORY_NAME, LOCAL_SPEAKER_DIRECTORY,
    SPEAKER_LIBRARY_FILE, SPEAKER_TRACE_FILE,
};

mod config;
mod config_mapping;
mod live;
mod model_cache;
mod native_media;
mod native_vad;
mod output;
mod parity;
mod report;
#[cfg(test)]
mod test_support;
mod timed_text;
mod transcript_contract;
mod workbench;
mod workflow;
pub use workbench::{
    preflight_workbench, prepare_workbench, PreparedWorkbench, WorkbenchPreflight, WorkbenchPreset,
    WorkbenchRequest, WorkbenchResourceCheck, WorkbenchSettings, WorkbenchStage,
    WorkbenchTranslation,
};

pub use config::*;
pub use config_mapping::{inspect_workflow_mapping, whisper_q8_required_bundle_files};
pub use live::{
    live_transcript_events_to_jsonl, LiveAsrSegmentCandidate, LiveFinalTranscriptSegment,
    LivePartialSegment, LivePartialTranscript, LivePcmIngestionReport, LivePcmIngestionSession,
    LivePcmWindow, LivePcmWindowProcessor, LiveSessionEndReason, LiveSessionEnded,
    LiveSessionStarted, LiveTranscriptError, LiveTranscriptEvent, LiveTranscriptionProgressEvent,
    LiveTranscriptionProgressObserver, LiveWindowProcessingError, LiveWindowState,
    LiveWindowTranscriptObservation, LiveWindowingConfig, LiveWindowingError, LocalIngestClock,
    NoopLiveTranscriptionProgressObserver, LIVE_PCM_SAMPLE_RATE,
};
pub use output::whisperx_json_value;
pub use parity::{
    compare_with_whisperx, run_parity_fixture_suite, run_parity_preflight, run_whisperx_oracle,
};
pub use timed_text::transcription_to_timed_text;
pub use workflow::{
    run, run_live_asr_window_with_observer, run_many, run_many_selected_media,
    run_many_selected_media_with_control, run_many_selected_media_with_observer,
    run_many_with_control, run_many_with_observer, run_selected_media,
    run_selected_media_with_control, run_selected_media_with_observer, run_with_control,
    run_with_observer, validate_live_asr_config, CancellationHandle, FiniteCancellation,
    FiniteTranscriptionOutcome, MultiInputTranscriptionOutcome, NoopTranscriptionProgressObserver,
    TranscriptionProgressEvent, TranscriptionProgressObserver, TranscriptionProgressTask,
    TranscriptionSession, UnfinishedTranscription,
};

mod diarization;
mod speaker;
mod translation;

#[cfg(feature = "diarization")]
pub(crate) use diarization::native_diarization_provider;
pub use speaker::correct_speaker;
pub(crate) use speaker::save_draft_speakers_from_response;
pub(crate) use translation::run_native_with_translation;
#[cfg(feature = "translation")]
pub use translation::LegacyPytorchError;
#[cfg(feature = "translation")]
pub use translation::NativeOpusMtTranslationProvider;
pub use translation::{
    import_whisperx_json, translate_timed_text, translate_timed_text_with_control,
    translate_transcription, translate_transcription_with_control, CuratedLanguage,
    SegmentTranslationProvider, TranslatedTranscriptionOutcome, TranslatedTranscriptionResult,
    TranslationError, TranslationLeg, TranslationModelError, TranslationPlan, TranslationPlanError,
    TranslationPlanProvenance,
};

#[cfg(test)]
mod tests {
    #[test]
    fn crate_root_exposes_curated_product_contracts() {
        fn assert_type<T>() {}

        assert_type::<crate::TranscriptionContract>();
        assert_type::<crate::NativeWhisperxConfig>();
        assert_type::<crate::InputSource>();
        assert_type::<crate::AsrConfig>();
        assert_type::<crate::WhisperxOracleConfig>();
        assert_type::<crate::WhisperxDecodeConfig>();
        assert_type::<crate::TranslationConfig>();
        assert_type::<crate::VadConfig>();
        assert_type::<crate::AlignmentConfig>();
        assert_type::<crate::DiarizationConfig>();
        assert_type::<crate::OutputConfig>();
        assert_type::<crate::SubtitleConfig>();
        assert_type::<crate::ParityConfig>();
        assert_type::<crate::NativeWhisperxReport>();
        assert_type::<crate::NativeTranscriptionProvenance>();
        assert_type::<crate::NativePerformanceReport>();
        assert_type::<crate::ParityReport>();
        assert_type::<crate::NoopTranscriptionProgressObserver>();
        assert_type::<crate::TranscriptionProgressEvent>();
        assert_type::<crate::TranscriptionProgressTask>();
        assert_type::<crate::ParityFixtureSuiteReport>();
        assert_type::<crate::ParityPreflightReport>();
        assert_type::<crate::SpeakerCorrectionRequest>();
        assert_type::<crate::SpeakerCorrectionReport>();
        assert_type::<crate::SpeakerDirectoryState>();
        assert_type::<crate::SpeakerTraceState>();
        assert_type::<crate::NativeWhisperxError>();
    }
}
