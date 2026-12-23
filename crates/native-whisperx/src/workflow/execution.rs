//! Sets up the providers for one request and runs it.

#[cfg(feature = "diarization")]
use audio_analysis_transcription::TranscriptDiarizationProvider;
use audio_analysis_transcription::{
    transcribe, AudioTranscriptionProvider, RequestConfiguredCandleWhisperTranscriber,
    TranscriptionPipelineRequest, TranscriptionPipelineResponse, TranscriptionProviderSelection,
    VoiceActivityDetector,
};

use super::native_pipeline::run_native_pipeline;
use super::NativeProgressContext;
use crate::config::{NativeWhisperxConfig, NativeWhisperxError};
use crate::config_mapping::build_native_request_config_for_workflow;
use crate::native_vad::build_native_vad_provider;

/// Runs one request with providers that live only for this call.
///
/// [`super::TranscriptionSession`] is the counterpart that keeps them loaded.
pub(crate) fn run_with_progress_observer(
    request: TranscriptionPipelineRequest,
    config: &NativeWhisperxConfig,
    progress: Option<NativeProgressContext<'_>>,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    let TranscriptionProviderSelection::CandleWhisper(options) = &request.provider else {
        return transcribe(request)
            .map_err(|error| NativeWhisperxError::Transcription(error.to_string()));
    };
    let mut vad = build_native_vad_provider(&config.vad)?;
    let mut asr = RequestConfiguredCandleWhisperTranscriber::new(
        options.clone(),
        build_native_request_config_for_workflow(config)?,
    );
    run_with_native_providers(request, config, vad.as_mut(), &mut asr, progress)
}

/// Adds the configured diarization provider and runs the native pipeline.
pub(super) fn run_with_native_providers(
    request: TranscriptionPipelineRequest,
    #[cfg_attr(not(feature = "diarization"), allow(unused_variables))]
    config: &NativeWhisperxConfig,
    vad: &mut dyn VoiceActivityDetector,
    asr: &mut dyn AudioTranscriptionProvider,
    progress: Option<NativeProgressContext<'_>>,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    #[cfg(feature = "diarization")]
    let mut diarizer = request
        .diarization
        .enabled
        .then(|| crate::native_diarization_provider(config))
        .transpose()?;
    #[cfg(feature = "diarization")]
    let diarizer = diarizer
        .as_mut()
        .map(|diarizer| diarizer as &mut dyn TranscriptDiarizationProvider);
    #[cfg(not(feature = "diarization"))]
    let diarizer = None;

    run_native_pipeline(request, vad, asr, diarizer, progress)
}
