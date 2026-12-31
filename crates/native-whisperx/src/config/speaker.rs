//! Speaker correction request and report types for Speaker Directory workflows.

use std::path::PathBuf;

use media_core::TranscriptionContract;
use serde::Serialize;

use crate::speaker_directory::{SpeakerCorrectionRange, SpeakerDirectorySelection};

use super::{InputSource, OutputConfig};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeakerCorrectionReport {
    pub transcript: TranscriptionContract,
    pub speaker_directory_path: PathBuf,
    pub profile_id: String,
    pub label: String,
    pub corrected_from: String,
    pub enrolled_seconds: f64,
    pub updated_existing_profile: bool,
    pub output_files: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeakerCorrectionRequest {
    pub transcript: TranscriptionContract,
    pub audio: InputSource,
    pub from_speaker: String,
    pub to_label: String,
    pub speaker_id: Option<String>,
    pub ranges: Vec<SpeakerCorrectionRange>,
    pub speaker_directory: SpeakerDirectorySelection,
    /// The model the recording was diarized with, which is the model of the
    /// Speaker Library the correction goes into. `None` is the spectral
    /// baseline.
    pub speaker_embedding_model: Option<OnnxSpeakerEmbeddingModel>,
    pub output: OutputConfig,
}

/// An ONNX speaker embedding model, as given to the transcription that
/// diarized with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnnxSpeakerEmbeddingModel {
    /// The `.onnx` file, a directory that holds it, or a model bundle.
    pub bundle: PathBuf,
    /// Name of the model file in `bundle`. Defaults to `model.onnx`.
    pub model_file: Option<String>,
    /// Number of values in one embedding.
    pub dimension: usize,
    /// Sample rate the model expects. Defaults to 16 kHz.
    pub sample_rate: Option<u32>,
}
