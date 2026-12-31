//! Public configuration types for native-whisperx workflows.

mod alignment;
mod asr;
#[path = "workflow_selection.rs"]
mod automatic_workflow_selection;
mod defaults;
mod diarization;
mod diarization_report;
mod error;
mod output;
mod parity;
mod pyannote_bundle;
mod report;
mod request;
mod selection;
mod speaker;
mod translation;
mod vad;
mod workflow_resolution;

pub use alignment::{AlignmentConfig, AlignmentInterpolationMethod};
#[allow(
    deprecated,
    reason = "Retain the legacy public type alias during the pre-1.0 migration."
)]
pub use asr::ExternalWhisperxConfig;
pub use asr::{
    AsrConfig, AsrProvider, DevicePreference, TranscriptionTask, WhisperxDecodeConfig,
    WhisperxOracleConfig,
};
pub(crate) use defaults::default_whisperx_command;
pub(crate) use diarization::is_pyannote_diarization_model;
pub use diarization::{AssignmentPolicy, DiarizationConfig};
pub use diarization_report::{
    NativeDiarizationReport, NativeSpeakerCountConstraints, NativeSpeakerCountStatus,
    NativeSpeakerCountUncertainty, NativeSpeakerTurn,
};
pub(crate) use error::ensure_whisperx_compat_enabled;
pub use error::{NativeWhisperxError, SelectedMediaError};
#[cfg(feature = "media-decode")]
pub use error::{
    SelectedMediaErrorReason, SelectedMediaStream, SelectedMediaStreamInventory, SelectedMediaType,
};
pub use output::{OutputConfig, OutputFormat, SegmentResolution, SubtitleConfig};
pub use parity::{
    ExpectedOutputComparison, ExpectedOutputFile, ExpectedTranscriptTarget, OutputComparisonMode,
    ParityBenchmarkGate, ParityComparison, ParityComparisonConfig, ParityConfig, ParityFixtureCase,
    ParityFixtureCaseReport, ParityFixtureSuite, ParityFixtureSuiteReport,
    ParityMultiInputFixtureCase, ParityPreflightCaseReport, ParityPreflightReport, ParityReport,
    ParityTolerance,
};
pub use pyannote_bundle::{
    verify_pyannote_diarization_bundle, verify_pyannote_vad_bundle,
    PyannoteDiarizationBundleVerification, PyannoteVadBundleVerification,
};
pub use report::{
    NativePerformanceReport, NativeSpeechEvidenceReport, NativeTranscriptionProvenance,
    NativeVadEvidence, NativeVadSegment, NativeWhisperxReport, NativeWorkflowSelectionReport,
    OutputFile, SelectedDiarizationModelReport, SelectedVadReport,
};
pub use request::{InputSource, NativeWhisperxConfig, SelectedMediaInput};
pub use selection::{
    AutomaticWorkflowSelection, AutomaticWorkflowSelectionDecision,
    AutomaticWorkflowSelectionResource, ConfigSelection, ModelResourceSource,
};
pub use speaker::{OnnxSpeakerEmbeddingModel, SpeakerCorrectionReport, SpeakerCorrectionRequest};
#[cfg(feature = "translation")]
pub use translation::NativeOpusMtTranslationProviderConfig;
pub use translation::TranslationConfig;
pub use vad::{VadConfig, VadMethod};
pub use workflow_resolution::resolve_automatic_workflow_selection;
