//! Single-input transcription execution against native or delegated providers.

#[cfg(feature = "diarization")]
use audio_analysis_transcription::TranscriptDiarizationProvider;
use audio_analysis_transcription::{
    transcribe, EnergyVoiceActivityDetector, RequestConfiguredCandleWhisperTranscriber,
    TranscriptionPipelineRequest, TranscriptionPipelineResponse, TranscriptionProviderSelection,
};

use crate::config::{AsrProvider, NativeWhisperxConfig, NativeWhisperxError, VadMethod};
use crate::config_mapping::build_native_request_config_for_workflow;
use crate::workflow::native_pipeline::{
    run_native_with_optional_alignment_and_progress, run_native_with_selected_vad_and_progress,
};
use crate::workflow::NativeProgressContext;

#[allow(dead_code)]
pub(crate) fn run_with_reusable_asr(
    request: TranscriptionPipelineRequest,
    config: &NativeWhisperxConfig,
    vad_provider: &mut EnergyVoiceActivityDetector,
    asr_provider: &mut RequestConfiguredCandleWhisperTranscriber,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    run_with_reusable_asr_and_progress(request, config, vad_provider, asr_provider, None)
}

pub(crate) fn run_with_reusable_asr_and_progress(
    request: TranscriptionPipelineRequest,
    config: &NativeWhisperxConfig,
    vad_provider: &mut EnergyVoiceActivityDetector,
    asr_provider: &mut RequestConfiguredCandleWhisperTranscriber,
    progress: Option<NativeProgressContext<'_>>,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    #[cfg(feature = "diarization")]
    {
        let mut diarizer = crate::native_diarization_provider(config)?;
        let diarization_provider = request
            .diarization
            .enabled
            .then_some(&mut diarizer as &mut dyn TranscriptDiarizationProvider);
        run_native_with_optional_alignment_and_progress(
            request,
            vad_provider,
            asr_provider,
            diarization_provider,
            progress,
        )
    }

    #[cfg(not(feature = "diarization"))]
    {
        let _ = config;
        run_native_with_optional_alignment_and_progress(
            request,
            vad_provider,
            asr_provider,
            None,
            progress,
        )
    }
}

pub(crate) fn run_with_phase_observer(
    request: TranscriptionPipelineRequest,
    config: &NativeWhisperxConfig,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    run_with_progress_observer(request, config, None)
}

pub(crate) fn run_with_progress_observer(
    request: TranscriptionPipelineRequest,
    config: &NativeWhisperxConfig,
    progress: Option<NativeProgressContext<'_>>,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    if config.asr.provider != AsrProvider::Native {
        return transcribe(request)
            .map_err(|error| NativeWhisperxError::Transcription(error.to_string()));
    }

    match config.vad.method {
        VadMethod::Silero | VadMethod::Pyannote => {
            return run_native_with_selected_vad_and_progress(request, config, progress);
        }
        VadMethod::Energy => {}
    }

    let TranscriptionProviderSelection::CandleWhisper(options) = &request.provider else {
        return transcribe(request)
            .map_err(|error| NativeWhisperxError::Transcription(error.to_string()));
    };
    let mut vad = EnergyVoiceActivityDetector;
    let request_config = build_native_request_config_for_workflow(config)?;
    let mut asr_provider =
        RequestConfiguredCandleWhisperTranscriber::new(options.clone(), request_config);

    #[cfg(feature = "diarization")]
    {
        let mut diarizer = crate::native_diarization_provider(config)?;
        let diarization_provider = request
            .diarization
            .enabled
            .then_some(&mut diarizer as &mut dyn TranscriptDiarizationProvider);
        run_native_with_optional_alignment_and_progress(
            request,
            &mut vad,
            &mut asr_provider,
            diarization_provider,
            progress,
        )
    }

    #[cfg(not(feature = "diarization"))]
    {
        run_native_with_optional_alignment_and_progress(
            request,
            &mut vad,
            &mut asr_provider,
            None,
            progress,
        )
    }
}
