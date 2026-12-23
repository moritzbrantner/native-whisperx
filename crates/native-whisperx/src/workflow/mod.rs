//! User-facing transcription workflow orchestration and output reporting.

use std::time::Instant;

#[cfg(all(test, feature = "media-decode"))]
thread_local! {
    static PROVIDER_SETUP_MARKER: std::cell::RefCell<Option<std::path::PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

mod execution;
mod multi_input;
mod progress;
mod session;

use crate::config::{
    resolve_automatic_workflow_selection, AsrProvider, NativeWhisperxConfig, NativeWhisperxError,
    NativeWhisperxReport, NativeWorkflowSelectionReport, SelectedMediaError, SelectedMediaInput,
    VadMethod,
};
use crate::config_mapping::{
    build_transcription_request,
    build_transcription_request_from_resolved_config_with_selected_media,
    run_native_with_selected_vad_and_progress, validate_pre_resolution_support,
    validate_request_config, validate_selected_media_source,
};
use crate::output::write_outputs_with_options;
use crate::report::{
    append_automatic_workflow_selection_diagnostics, append_native_alignment_diagnostics,
    append_native_diarization_diagnostics,
};

pub(crate) use execution::{run_with_phase_observer, run_with_progress_observer};
pub use multi_input::{
    run_many, run_many_selected_media, run_many_selected_media_with_control,
    run_many_selected_media_with_observer, run_many_with_control, run_many_with_observer,
};
pub use progress::{
    CancellationHandle, FiniteCancellation, FiniteTranscriptionOutcome,
    MultiInputTranscriptionOutcome, NoopTranscriptionProgressObserver, TranscriptionProgressEvent,
    TranscriptionProgressObserver, TranscriptionProgressTask, UnfinishedTranscription,
};
pub(crate) use progress::{NativeProgressContext, ProgressTaskTracker};
pub use session::TranscriptionSession;

#[cfg(all(test, feature = "media-decode"))]
pub(crate) fn set_provider_setup_marker(path: std::path::PathBuf) {
    PROVIDER_SETUP_MARKER.with(|marker| *marker.borrow_mut() = Some(path));
}

#[cfg(all(test, feature = "media-decode"))]
pub(crate) fn clear_provider_setup_marker() {
    PROVIDER_SETUP_MARKER.with(|marker| *marker.borrow_mut() = None);
}

#[cfg(all(test, feature = "media-decode"))]
pub(crate) fn mark_provider_setup() {
    PROVIDER_SETUP_MARKER.with(|marker| {
        if let Some(path) = marker.borrow().as_ref() {
            std::fs::write(path, b"provider setup reached")
                .expect("provider setup marker should be writable");
        }
    });
}

#[cfg(not(all(test, feature = "media-decode")))]
pub(crate) fn mark_provider_setup() {}

pub fn run_live_asr_window(
    config: NativeWhisperxConfig,
) -> Result<crate::TranscriptionContract, NativeWhisperxError> {
    validate_live_asr_window_config(&config)?;
    let request = build_transcription_request(&config)?;
    run_with_phase_observer(request, &config).map(|response| response.transcript)
}

/// Runs one bounded native ASR Near-Live Window with operational progress.
///
/// Cancellation belongs to the surrounding live session so a cancellation
/// request cannot interrupt this bounded model operation. The session observes
/// the shared handle again after this function reaches its safe boundary.
///
/// Pass the same `models` for every window of a live session: only the first
/// window then loads the model.
pub fn run_live_asr_window_with_observer(
    models: &mut TranscriptionSession,
    config: NativeWhisperxConfig,
    session_id: &str,
    window_index: usize,
    observer: &mut dyn crate::LiveTranscriptionProgressObserver,
) -> Result<crate::TranscriptionContract, NativeWhisperxError> {
    validate_live_asr_window_config(&config)?;
    let request = build_transcription_request(&config)?;
    let cancellation = CancellationHandle::new();
    let mut task_tracker = ProgressTaskTracker::default();
    let mut bridge = LiveProgressBridge {
        session_id,
        window_index,
        observer,
    };
    models
        .execute(
            request,
            &config,
            Some(NativeProgressContext {
                observer: &mut bridge,
                file_index: window_index,
                task_tracker: &mut task_tracker,
                cancellation: &cancellation,
            }),
        )
        .map(|response| response.transcript)
}

fn validate_live_asr_window_config(
    config: &NativeWhisperxConfig,
) -> Result<(), NativeWhisperxError> {
    if config.asr.provider != AsrProvider::Native {
        return Err(NativeWhisperxError::InvalidConfig(
            "live-transcribe supports native ASR only".to_string(),
        ));
    }
    if config.translation.enabled {
        return Err(NativeWhisperxError::InvalidConfig(
            "live-transcribe does not support translation in the first live workflow".to_string(),
        ));
    }
    if config.alignment.enabled {
        return Err(NativeWhisperxError::InvalidConfig(
            "live-transcribe does not support alignment in the first live workflow".to_string(),
        ));
    }
    if config.diarization.enabled {
        return Err(NativeWhisperxError::InvalidConfig(
            "live-transcribe does not support diarization in the first live workflow".to_string(),
        ));
    }
    Ok(())
}

struct LiveProgressBridge<'a> {
    session_id: &'a str,
    window_index: usize,
    observer: &'a mut dyn crate::LiveTranscriptionProgressObserver,
}

impl TranscriptionProgressObserver for LiveProgressBridge<'_> {
    fn observe(&mut self, event: TranscriptionProgressEvent) {
        let event = match event {
            TranscriptionProgressEvent::ModelResolutionStart {
                provider, model_id, ..
            } => crate::LiveTranscriptionProgressEvent::ModelResolutionStart {
                session_id: self.session_id.to_string(),
                window_index: self.window_index,
                provider,
                model_id,
            },
            TranscriptionProgressEvent::ModelResolutionEnd {
                provider,
                model_id,
                source,
                ..
            } => crate::LiveTranscriptionProgressEvent::ModelResolutionEnd {
                session_id: self.session_id.to_string(),
                window_index: self.window_index,
                provider,
                model_id,
                source,
            },
            TranscriptionProgressEvent::ModelDownloadStart {
                provider, model_id, ..
            } => crate::LiveTranscriptionProgressEvent::ModelDownloadStart {
                session_id: self.session_id.to_string(),
                window_index: self.window_index,
                provider,
                model_id,
            },
            TranscriptionProgressEvent::ModelDownloadEnd {
                provider,
                model_id,
                duration_seconds,
                ..
            } => crate::LiveTranscriptionProgressEvent::ModelDownloadEnd {
                session_id: self.session_id.to_string(),
                window_index: self.window_index,
                provider,
                model_id,
                duration_seconds,
            },
            TranscriptionProgressEvent::ModelLoadStart {
                provider, model_id, ..
            } => crate::LiveTranscriptionProgressEvent::ModelLoadStart {
                session_id: self.session_id.to_string(),
                window_index: self.window_index,
                provider,
                model_id,
            },
            TranscriptionProgressEvent::ModelLoadEnd {
                provider,
                model_id,
                duration_seconds,
                ..
            } => crate::LiveTranscriptionProgressEvent::ModelLoadEnd {
                session_id: self.session_id.to_string(),
                window_index: self.window_index,
                provider,
                model_id,
                duration_seconds,
            },
            TranscriptionProgressEvent::ModelReuse {
                provider, model_id, ..
            } => crate::LiveTranscriptionProgressEvent::ModelReuse {
                session_id: self.session_id.to_string(),
                window_index: self.window_index,
                provider,
                model_id,
            },
            _ => return,
        };
        self.observer.observe(event);
    }
}

fn validate_product_provider(config: &NativeWhisperxConfig) -> Result<(), NativeWhisperxError> {
    if config.asr.provider != AsrProvider::Native {
        return Err(NativeWhisperxError::InvalidConfig(
            "Python WhisperX product provider is retired; use AsrProvider::Native for product workflows or run_whisperx_oracle for explicit parity evidence with whisperx-compat. See docs/python-oracle-migration.md.".to_string(),
        ));
    }
    Ok(())
}

/// Runs native product Workflow Composition.
///
/// Legacy external-provider configurations are rejected in every feature set.
/// Use [`crate::run_whisperx_oracle`] explicitly for parity oracle evidence.
pub fn run(config: NativeWhisperxConfig) -> Result<NativeWhisperxReport, NativeWhisperxError> {
    let mut observer = NoopTranscriptionProgressObserver;
    run_with_observer(config, &mut observer)
}

/// Transcribes a finite path input using an explicit zero-based audio-stream ordinal.
///
/// `config.input` must be [`crate::InputSource::Path`]. This additive entrypoint
/// keeps [`run`] and the legacy [`crate::InputSource`] variants unchanged.
/// Typed stream-selection failures are returned through
/// [`crate::SelectedMediaError`] without adding variants to
/// [`crate::NativeWhisperxError`].
pub fn run_selected_media(
    config: NativeWhisperxConfig,
    selected_media: SelectedMediaInput,
) -> Result<NativeWhisperxReport, SelectedMediaError> {
    let mut observer = NoopTranscriptionProgressObserver;
    run_selected_media_with_observer(config, selected_media, &mut observer)
}

pub fn run_with_observer(
    config: NativeWhisperxConfig,
    observer: &mut dyn TranscriptionProgressObserver,
) -> Result<NativeWhisperxReport, NativeWhisperxError> {
    validate_product_provider(&config)?;
    run_with_optional_selected_media(config, None, observer)
        .map_err(SelectedMediaError::into_native)
}

/// Observer-enabled form of [`run_selected_media`].
pub fn run_selected_media_with_observer(
    config: NativeWhisperxConfig,
    selected_media: SelectedMediaInput,
    observer: &mut dyn TranscriptionProgressObserver,
) -> Result<NativeWhisperxReport, SelectedMediaError> {
    validate_product_provider(&config)?;
    run_with_optional_selected_media(config, Some(selected_media), observer)
}

pub(crate) fn run_whisperx_oracle_workflow(
    config: NativeWhisperxConfig,
) -> Result<NativeWhisperxReport, NativeWhisperxError> {
    let mut observer = NoopTranscriptionProgressObserver;
    run_with_optional_selected_media(config, None, &mut observer)
        .map_err(SelectedMediaError::into_native)
}

fn run_with_optional_selected_media(
    config: NativeWhisperxConfig,
    selected_media: Option<SelectedMediaInput>,
    observer: &mut dyn TranscriptionProgressObserver,
) -> Result<NativeWhisperxReport, SelectedMediaError> {
    let cancellation = CancellationHandle::new();
    run_one_with_control_selected(
        config,
        selected_media,
        0,
        1,
        observer,
        true,
        &cancellation,
        None,
    )
    .map(|outcome| match outcome {
        FiniteTranscriptionOutcome::Completed(report) => *report,
        FiniteTranscriptionOutcome::Cancelled(_) => {
            unreachable!("the compatibility finite entry point uses an uncancelled handle")
        }
    })
}

#[cfg(test)]
pub(crate) fn run_one_with_observer(
    config: NativeWhisperxConfig,
    file_index: usize,
    total_files: usize,
    observer: &mut dyn TranscriptionProgressObserver,
    emit_run_events: bool,
    cancellation: &CancellationHandle,
) -> Result<NativeWhisperxReport, NativeWhisperxError> {
    match run_one_with_control_selected(
        config,
        None,
        file_index,
        total_files,
        observer,
        emit_run_events,
        cancellation,
        None,
    )
    .map_err(SelectedMediaError::into_native)?
    {
        FiniteTranscriptionOutcome::Completed(report) => Ok(*report),
        FiniteTranscriptionOutcome::Cancelled(_) => {
            unreachable!("the compatibility finite entry point uses an uncancelled handle")
        }
    }
}

/// Runs one finite Workflow Composition with progress and cooperative control.
pub fn run_with_control(
    config: NativeWhisperxConfig,
    observer: &mut dyn TranscriptionProgressObserver,
    cancellation: &CancellationHandle,
) -> Result<FiniteTranscriptionOutcome, NativeWhisperxError> {
    validate_product_provider(&config)?;
    run_one_with_control_selected(config, None, 0, 1, observer, true, cancellation, None)
        .map_err(SelectedMediaError::into_native)
}

/// Runs selected-media Workflow Composition with progress and cooperative control.
///
/// Cancellation is checked before selected-media decode and at the same safe
/// workflow boundaries as [`run_with_control`].
pub fn run_selected_media_with_control(
    config: NativeWhisperxConfig,
    selected_media: SelectedMediaInput,
    observer: &mut dyn TranscriptionProgressObserver,
    cancellation: &CancellationHandle,
) -> Result<FiniteTranscriptionOutcome, SelectedMediaError> {
    validate_product_provider(&config)?;
    run_one_with_control_selected(
        config,
        Some(selected_media),
        0,
        1,
        observer,
        true,
        cancellation,
        None,
    )
}

/// Runs one finite workflow. With a `session`, native runs reuse its loaded
/// models; without one, providers live for this run only.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_one_with_control_selected(
    config: NativeWhisperxConfig,
    selected_media: Option<SelectedMediaInput>,
    file_index: usize,
    total_files: usize,
    observer: &mut dyn TranscriptionProgressObserver,
    emit_run_events: bool,
    cancellation: &CancellationHandle,
    session: Option<&mut TranscriptionSession>,
) -> Result<FiniteTranscriptionOutcome, SelectedMediaError> {
    let run_started = Instant::now();
    let input = progress_input_path(&config);
    if emit_run_events {
        observer.observe(TranscriptionProgressEvent::RunStart { total_files });
    }
    observer.observe(TranscriptionProgressEvent::FileStart {
        file_index,
        total_files,
        input: input.clone(),
    });
    let mut task_tracker = ProgressTaskTracker::default();
    let result: Result<NativeWhisperxReport, SelectedMediaError> = (|| {
        ensure_active(cancellation)?;
        validate_pre_resolution_support(&config)?;
        validate_selected_media_config(&config, selected_media)?;
        validate_request_config(&config)?;
        validate_selected_media_source(&config, selected_media)?;
        let selection = resolve_automatic_workflow_selection(&config)?;
        let resolved_config = selection.config.clone();
        ensure_active(cancellation)?;
        let request = build_transcription_request_from_resolved_config_with_selected_media(
            &resolved_config,
            selected_media,
        )?;
        ensure_active(cancellation)?;
        mark_provider_setup();
        let mut response = if let Some(session) =
            session.filter(|_| TranscriptionSession::handles(&resolved_config, &request))
        {
            session.execute(
                request,
                &resolved_config,
                Some(NativeProgressContext {
                    observer,
                    file_index,
                    task_tracker: &mut task_tracker,
                    cancellation,
                }),
            )?
        } else if resolved_config.asr.provider == AsrProvider::Native
            && resolved_config.translation.enabled
        {
            crate::run_native_with_translation_with_progress(
                request,
                &resolved_config,
                Some(NativeProgressContext {
                    observer,
                    file_index,
                    task_tracker: &mut task_tracker,
                    cancellation,
                }),
            )?
        } else if resolved_config.asr.provider == AsrProvider::Native
            && matches!(
                resolved_config.vad.method,
                VadMethod::Silero | VadMethod::Pyannote
            )
        {
            run_native_with_selected_vad_and_progress(
                request,
                &resolved_config,
                Some(NativeProgressContext {
                    observer,
                    file_index,
                    task_tracker: &mut task_tracker,
                    cancellation,
                }),
            )?
        } else {
            run_with_progress_observer(
                request,
                &resolved_config,
                Some(NativeProgressContext {
                    observer,
                    file_index,
                    task_tracker: &mut task_tracker,
                    cancellation,
                }),
            )?
        };
        append_automatic_workflow_selection_diagnostics(&mut response, &selection);
        append_native_alignment_diagnostics(&mut response, &resolved_config);
        append_native_diarization_diagnostics(&mut response, &resolved_config);
        ensure_active(cancellation)?;
        crate::save_draft_speakers_from_response(&mut response, &resolved_config, selected_media)?;
        ensure_active(cancellation)?;
        let (output_files, output_seconds) = write_outputs_with_control(
            &response,
            &resolved_config.output,
            resolved_config.alignment.return_char_alignments,
            file_index,
            observer,
            cancellation,
            &mut task_tracker,
        )?;
        response
            .diagnostics
            .push(format!("phaseOutputSeconds={:.6}", output_seconds));
        let total_seconds = run_started.elapsed().as_secs_f64();
        response
            .diagnostics
            .push(format!("phaseNativeTotalSeconds={:.6}", total_seconds));
        observer.observe(TranscriptionProgressEvent::FileEnd {
            file_index,
            total_files,
            input: input.clone(),
            duration_seconds: total_seconds,
        });
        if emit_run_events {
            observer.observe(TranscriptionProgressEvent::RunEnd {
                total_files,
                duration_seconds: total_seconds,
            });
        }
        Ok(NativeWhisperxReport::from_pipeline_response(
            response,
            output_files,
            NativeWorkflowSelectionReport::from_selection(&selection),
        ))
    })();

    if result.is_err() && cancellation.is_cancelled() {
        let cancelled = FiniteCancellation::new(file_index, input.clone(), task_tracker.current());
        observer.observe(TranscriptionProgressEvent::Cancelled {
            file_index,
            input,
            task: cancelled.task(),
            duration_seconds: run_started.elapsed().as_secs_f64(),
        });
        return Ok(FiniteTranscriptionOutcome::Cancelled(cancelled));
    }

    match result {
        Ok(report) => Ok(FiniteTranscriptionOutcome::Completed(Box::new(report))),
        Err(error) => {
            observer.observe(TranscriptionProgressEvent::Failure {
                file_index,
                input,
                task: task_tracker.current(),
                duration_seconds: run_started.elapsed().as_secs_f64(),
                message: error.to_string(),
            });
            Err(error)
        }
    }
}

pub(crate) fn validate_selected_media_config(
    config: &NativeWhisperxConfig,
    selected_media: Option<SelectedMediaInput>,
) -> Result<(), NativeWhisperxError> {
    if selected_media.is_none() {
        return Ok(());
    }
    if config.asr.provider != AsrProvider::Native {
        return Err(NativeWhisperxError::InvalidConfig(
            "--audio-track is supported only by the native provider; remove --audio-track or use --provider native"
                .to_string(),
        ));
    }
    if !matches!(config.input, crate::config::InputSource::Path { .. }) {
        return Err(NativeWhisperxError::InvalidConfig(
            "selected-media transcription requires InputSource::Path".to_string(),
        ));
    }
    Ok(())
}

pub(crate) fn ensure_active(cancellation: &CancellationHandle) -> Result<(), NativeWhisperxError> {
    if cancellation.is_cancelled() {
        return Err(NativeWhisperxError::Transcription(
            "transcription cancelled at a safe workflow boundary".to_string(),
        ));
    }
    Ok(())
}

pub(crate) fn write_outputs_with_control(
    response: &audio_analysis_transcription::TranscriptionPipelineResponse,
    output: &crate::config::OutputConfig,
    return_char_alignments: bool,
    file_index: usize,
    observer: &mut dyn TranscriptionProgressObserver,
    cancellation: &CancellationHandle,
    task_tracker: &mut ProgressTaskTracker,
) -> Result<(Vec<crate::config::OutputFile>, f64), NativeWhisperxError> {
    let output_started = Instant::now();
    task_tracker.set_current(Some(TranscriptionProgressTask::Output));
    observer.observe(TranscriptionProgressEvent::TaskStart {
        file_index,
        task: TranscriptionProgressTask::Output,
    });
    ensure_active(cancellation)?;
    let output_files = write_outputs_with_options(response, output, return_char_alignments)?;
    let output_seconds = output_started.elapsed().as_secs_f64();
    observer.observe(TranscriptionProgressEvent::TaskEnd {
        file_index,
        task: TranscriptionProgressTask::Output,
        duration_seconds: output_seconds,
    });
    task_tracker.set_current(None);
    Ok((output_files, output_seconds))
}

pub(crate) fn progress_input_path(config: &NativeWhisperxConfig) -> std::path::PathBuf {
    match &config.input {
        crate::config::InputSource::Path { path } => path.clone(),
        crate::config::InputSource::Samples { source, .. } => source
            .as_ref()
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("<samples>")),
    }
}
