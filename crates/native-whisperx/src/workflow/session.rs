//! A transcription session that keeps loaded native models across runs.

use audio_analysis_transcription::{
    CandleWhisperTranscriptionRequestConfig, RequestConfiguredCandleWhisperTranscriber,
    TranscriptionPipelineRequest, TranscriptionPipelineResponse, TranscriptionProviderSelection,
    VoiceActivityDetector,
};

use crate::config::{
    AsrProvider, NativeWhisperxConfig, NativeWhisperxError, NativeWhisperxReport,
    SelectedMediaError, VadConfig,
};
use crate::config_mapping::build_native_request_config_for_workflow;
use crate::native_vad::build_native_vad_provider;

use super::execution::run_with_native_providers;
use super::{
    run_one_with_control_selected, validate_product_provider, CancellationHandle,
    FiniteTranscriptionOutcome, NativeProgressContext, NoopTranscriptionProgressObserver,
    TranscriptionProgressObserver,
};

/// Keeps the native ASR model and VAD model loaded across finite runs.
///
/// Each [`TranscriptionSession::run`] call takes a complete
/// [`NativeWhisperxConfig`]. Native runs without translation reuse the loaded
/// Whisper model while the ASR provider setup (model, device, compute type,
/// bundle) stays the same, and the loaded VAD model while the VAD config stays
/// the same; a change rebuilds only the provider that changed. Other runs
/// (translation) use the ordinary one-shot workflow. Decode options, language,
/// alignment, diarization and outputs may differ per run.
///
/// The session is `Send`, so an async host can keep one behind a `Mutex` and
/// run it from blocking tasks on any thread.
#[derive(Default)]
pub struct TranscriptionSession {
    asr: Option<RequestConfiguredCandleWhisperTranscriber>,
    vad: Option<(VadConfig, Box<dyn VoiceActivityDetector + Send>)>,
}

const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<TranscriptionSession>();
};

impl std::fmt::Debug for TranscriptionSession {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TranscriptionSession")
            .field("asr", &self.asr)
            .field("vad", &self.vad.as_ref().map(|(config, _)| config))
            .finish()
    }
}

impl TranscriptionSession {
    pub fn new() -> Self {
        Self::default()
    }

    /// Runs one finite workflow, reusing loaded models from earlier runs.
    pub fn run(
        &mut self,
        config: NativeWhisperxConfig,
    ) -> Result<NativeWhisperxReport, NativeWhisperxError> {
        let mut observer = NoopTranscriptionProgressObserver;
        self.run_with_observer(config, &mut observer)
    }

    /// Observer-enabled form of [`TranscriptionSession::run`].
    pub fn run_with_observer(
        &mut self,
        config: NativeWhisperxConfig,
        observer: &mut dyn TranscriptionProgressObserver,
    ) -> Result<NativeWhisperxReport, NativeWhisperxError> {
        validate_product_provider(&config)?;
        let cancellation = CancellationHandle::new();
        match run_one_with_control_selected(
            config,
            None,
            0,
            1,
            observer,
            true,
            &cancellation,
            Some(self),
        )
        .map_err(SelectedMediaError::into_native)?
        {
            FiniteTranscriptionOutcome::Completed(report) => Ok(*report),
            FiniteTranscriptionOutcome::Cancelled(_) => {
                unreachable!("a session run uses an uncancelled handle")
            }
        }
    }

    /// Whether this session's providers can run the resolved request.
    pub(crate) fn handles(
        config: &NativeWhisperxConfig,
        request: &TranscriptionPipelineRequest,
    ) -> bool {
        config.asr.provider == AsrProvider::Native
            && !config.translation.enabled
            && matches!(
                request.provider,
                TranscriptionProviderSelection::CandleWhisper(_)
            )
    }

    /// Runs a resolved native request of the finite workflow through the
    /// session-owned providers.
    pub(crate) fn execute(
        &mut self,
        request: TranscriptionPipelineRequest,
        config: &NativeWhisperxConfig,
        progress: Option<NativeProgressContext<'_>>,
    ) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
        let request_config = build_native_request_config_for_workflow(config)?;
        self.execute_with_request_config(request, config, request_config, progress)
    }

    /// Runs a resolved native request through the session-owned providers.
    ///
    /// The caller says how its audio is decoded: the finite workflow and a
    /// Near-Live Window ask the decoder for different things.
    pub(crate) fn execute_with_request_config(
        &mut self,
        request: TranscriptionPipelineRequest,
        config: &NativeWhisperxConfig,
        request_config: CandleWhisperTranscriptionRequestConfig,
        progress: Option<NativeProgressContext<'_>>,
    ) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
        let TranscriptionProviderSelection::CandleWhisper(options) = &request.provider else {
            return Err(NativeWhisperxError::InvalidConfig(
                "transcription session requires the Candle Whisper native provider".to_string(),
            ));
        };
        match self.asr.as_mut() {
            Some(asr) if asr.options() == options => asr.set_request_config(request_config),
            _ => {
                self.asr = Some(RequestConfiguredCandleWhisperTranscriber::reusable(
                    options.clone(),
                    request_config,
                ))
            }
        }
        if self
            .vad
            .as_ref()
            .is_none_or(|(vad_config, _)| vad_config != &config.vad)
        {
            self.vad = Some((config.vad.clone(), build_native_vad_provider(&config.vad)?));
        }
        let asr = self
            .asr
            .as_mut()
            .expect("session ASR provider was just set");
        let (_, vad) = self
            .vad
            .as_mut()
            .expect("session VAD provider was just set");

        run_with_native_providers(request, config, vad.as_mut(), asr, progress)
    }
}
