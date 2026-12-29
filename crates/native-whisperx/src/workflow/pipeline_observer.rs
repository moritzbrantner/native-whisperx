//! Translates upstream pipeline events into product progress and phase timings.

use std::time::Instant;

use audio_analysis_transcription::{TranscriptionPipelineEvent, TranscriptionPipelineObserver};

use super::{NativeProgressContext, TranscriptionProgressEvent, TranscriptionProgressTask};

pub(crate) struct NativePipelineProgressObserver<'phase, 'progress> {
    phase: &'phase mut PhaseTimingObserver,
    progress: Option<NativeProgressContext<'progress>>,
}

impl<'phase, 'progress> NativePipelineProgressObserver<'phase, 'progress> {
    pub(crate) fn new(
        phase: &'phase mut PhaseTimingObserver,
        progress: Option<NativeProgressContext<'progress>>,
    ) -> Self {
        Self { phase, progress }
    }

    fn progress_task(stage: &str) -> Option<TranscriptionProgressTask> {
        match stage {
            "decode" => Some(TranscriptionProgressTask::Decode),
            "vad" => Some(TranscriptionProgressTask::Vad),
            "asr" => Some(TranscriptionProgressTask::Asr),
            "alignment" => Some(TranscriptionProgressTask::Alignment),
            "diarization" => Some(TranscriptionProgressTask::Diarization),
            _ => None,
        }
    }

    fn start_task(&mut self, task: TranscriptionProgressTask) {
        if let Some(progress) = &mut self.progress {
            progress.task_tracker.set_current(Some(task));
            progress
                .observer
                .observe(TranscriptionProgressEvent::TaskStart {
                    file_index: progress.file_index,
                    task,
                });
        }
    }

    fn end_task(&mut self, task: TranscriptionProgressTask, duration_seconds: f64) {
        if let Some(progress) = &mut self.progress {
            progress
                .observer
                .observe(TranscriptionProgressEvent::TaskEnd {
                    file_index: progress.file_index,
                    task,
                    duration_seconds,
                });
            progress.task_tracker.set_current(None);
        }
    }
}

impl TranscriptionPipelineObserver for NativePipelineProgressObserver<'_, '_> {
    fn observe(&mut self, event: TranscriptionPipelineEvent) {
        self.phase.observe(event.clone());
        match event {
            TranscriptionPipelineEvent::ValidationStart => {}
            TranscriptionPipelineEvent::DecodeStart => {
                self.start_task(TranscriptionProgressTask::Decode);
            }
            TranscriptionPipelineEvent::DecodeEnd {
                duration_seconds, ..
            } => {
                self.end_task(TranscriptionProgressTask::Decode, duration_seconds);
            }
            TranscriptionPipelineEvent::VadStart { .. } => {
                self.start_task(TranscriptionProgressTask::Vad);
            }
            TranscriptionPipelineEvent::VadEnd { .. } => {
                let duration_seconds = self.phase.vad_seconds.unwrap_or_default();
                self.end_task(TranscriptionProgressTask::Vad, duration_seconds);
            }
            TranscriptionPipelineEvent::AsrStart { .. } => {
                self.start_task(TranscriptionProgressTask::Asr);
            }
            TranscriptionPipelineEvent::AsrEnd { .. } => {
                let duration_seconds = self.phase.asr_seconds.unwrap_or_default();
                self.end_task(TranscriptionProgressTask::Asr, duration_seconds);
            }
            TranscriptionPipelineEvent::AlignmentStart { .. } => {
                self.start_task(TranscriptionProgressTask::Alignment);
            }
            TranscriptionPipelineEvent::AlignmentEnd { .. } => {
                let duration_seconds = self.phase.alignment_seconds.unwrap_or_default();
                self.end_task(TranscriptionProgressTask::Alignment, duration_seconds);
            }
            TranscriptionPipelineEvent::DiarizationStart { .. } => {
                self.start_task(TranscriptionProgressTask::Diarization);
            }
            TranscriptionPipelineEvent::DiarizationEnd { .. } => {
                let duration_seconds = self.phase.diarization_seconds.unwrap_or_default();
                self.end_task(TranscriptionProgressTask::Diarization, duration_seconds);
            }
            TranscriptionPipelineEvent::ModelLoadStart {
                stage,
                provider,
                model_id,
            } => {
                if let (Some(progress), Some(task)) =
                    (&mut self.progress, Self::progress_task(&stage))
                {
                    progress
                        .observer
                        .observe(TranscriptionProgressEvent::ModelLoadStart {
                            file_index: progress.file_index,
                            task,
                            provider,
                            model_id,
                        });
                }
            }
            TranscriptionPipelineEvent::ModelLoadEnd {
                stage,
                provider,
                model_id,
                duration_seconds,
            } => {
                if let (Some(progress), Some(task)) =
                    (&mut self.progress, Self::progress_task(&stage))
                {
                    progress
                        .observer
                        .observe(TranscriptionProgressEvent::ModelLoadEnd {
                            file_index: progress.file_index,
                            task,
                            provider,
                            model_id,
                            duration_seconds,
                        });
                }
            }
            TranscriptionPipelineEvent::ModelReuse {
                stage,
                provider,
                model_id,
            } => {
                if let (Some(progress), Some(task)) =
                    (&mut self.progress, Self::progress_task(&stage))
                {
                    progress
                        .observer
                        .observe(TranscriptionProgressEvent::ModelReuse {
                            file_index: progress.file_index,
                            task,
                            provider,
                            model_id,
                        });
                }
            }
        }
    }

    fn stage_progress(&mut self, stage: &str, fraction: f64) {
        if let (Some(progress), Some(task)) = (&mut self.progress, Self::progress_task(stage)) {
            progress
                .observer
                .observe(TranscriptionProgressEvent::TaskProgress {
                    file_index: progress.file_index,
                    task,
                    fraction,
                });
        }
    }

    fn cancellation_requested(&self) -> bool {
        self.progress
            .as_ref()
            .is_some_and(|progress| progress.cancellation.is_cancelled())
    }

    fn model_resolution_start(&mut self, stage: &str, provider: &str, model_id: &str) {
        if let (Some(progress), Some(task)) = (&mut self.progress, Self::progress_task(stage)) {
            progress
                .observer
                .observe(TranscriptionProgressEvent::ModelResolutionStart {
                    file_index: progress.file_index,
                    task,
                    provider: provider.to_string(),
                    model_id: model_id.to_string(),
                });
        }
    }

    fn model_resolution_end(&mut self, stage: &str, provider: &str, model_id: &str, source: &str) {
        if let (Some(progress), Some(task)) = (&mut self.progress, Self::progress_task(stage)) {
            progress
                .observer
                .observe(TranscriptionProgressEvent::ModelResolutionEnd {
                    file_index: progress.file_index,
                    task,
                    provider: provider.to_string(),
                    model_id: model_id.to_string(),
                    source: source.to_string(),
                });
        }
    }

    fn model_download_start(&mut self, stage: &str, provider: &str, model_id: &str) {
        if let (Some(progress), Some(task)) = (&mut self.progress, Self::progress_task(stage)) {
            progress
                .observer
                .observe(TranscriptionProgressEvent::ModelDownloadStart {
                    file_index: progress.file_index,
                    task,
                    provider: provider.to_string(),
                    model_id: model_id.to_string(),
                });
        }
    }

    fn model_download_end(
        &mut self,
        stage: &str,
        provider: &str,
        model_id: &str,
        duration_seconds: f64,
    ) {
        if let (Some(progress), Some(task)) = (&mut self.progress, Self::progress_task(stage)) {
            progress
                .observer
                .observe(TranscriptionProgressEvent::ModelDownloadEnd {
                    file_index: progress.file_index,
                    task,
                    provider: provider.to_string(),
                    model_id: model_id.to_string(),
                    duration_seconds,
                });
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct PhaseTimingObserver {
    decode_seconds: Option<f64>,
    decode_samples: Option<usize>,
    vad_started: Option<Instant>,
    vad_seconds: Option<f64>,
    vad_segments: Option<usize>,
    vad_windows: Option<usize>,
    asr_started: Option<Instant>,
    asr_seconds: Option<f64>,
    asr_model_load_seconds: Option<f64>,
    asr_segments: Option<usize>,
    alignment_started: Option<Instant>,
    alignment_seconds: Option<f64>,
    alignment_words: Option<usize>,
    diarization_started: Option<Instant>,
    diarization_seconds: Option<f64>,
    diarization_speakers: Option<usize>,
    diarization_segments: Option<usize>,
}

impl PhaseTimingObserver {
    pub(crate) fn append_diagnostics(&self, diagnostics: &mut Vec<String>) {
        push_optional_seconds(diagnostics, "phaseDecodeSeconds", self.decode_seconds);
        push_optional_usize(diagnostics, "phaseDecodeSamples", self.decode_samples);
        push_optional_seconds(diagnostics, "phaseVadSeconds", self.vad_seconds);
        push_optional_usize(diagnostics, "phaseVadSegments", self.vad_segments);
        push_optional_usize(diagnostics, "phaseVadWindows", self.vad_windows);
        push_optional_seconds(diagnostics, "phaseAsrSeconds", self.asr_seconds);
        push_optional_seconds(
            diagnostics,
            "phaseAsrModelLoadSeconds",
            self.asr_model_load_seconds,
        );
        push_optional_usize(diagnostics, "phaseAsrSegments", self.asr_segments);
        push_optional_seconds(diagnostics, "phaseAlignmentSeconds", self.alignment_seconds);
        push_optional_usize(diagnostics, "phaseAlignmentWords", self.alignment_words);
        push_optional_seconds(
            diagnostics,
            "phaseDiarizationSeconds",
            self.diarization_seconds,
        );
        push_optional_usize(
            diagnostics,
            "phaseDiarizationSpeakers",
            self.diarization_speakers,
        );
        push_optional_usize(
            diagnostics,
            "phaseDiarizationSegments",
            self.diarization_segments,
        );
    }
}

impl TranscriptionPipelineObserver for PhaseTimingObserver {
    fn observe(&mut self, event: TranscriptionPipelineEvent) {
        match event {
            TranscriptionPipelineEvent::ValidationStart => {}
            TranscriptionPipelineEvent::ModelLoadStart { .. }
            | TranscriptionPipelineEvent::ModelReuse { .. } => {}
            TranscriptionPipelineEvent::ModelLoadEnd {
                stage,
                duration_seconds,
                ..
            } => {
                if stage == "asr" {
                    self.asr_model_load_seconds = Some(duration_seconds);
                }
            }
            TranscriptionPipelineEvent::DecodeStart => {}
            TranscriptionPipelineEvent::DecodeEnd {
                duration_seconds,
                samples,
            } => {
                self.decode_seconds = Some(duration_seconds);
                self.decode_samples = Some(samples);
            }
            TranscriptionPipelineEvent::VadStart { .. } => {
                self.vad_started = Some(Instant::now());
            }
            TranscriptionPipelineEvent::VadEnd { segments, windows } => {
                self.vad_seconds = self
                    .vad_started
                    .map(|started| started.elapsed().as_secs_f64());
                self.vad_segments = Some(segments);
                self.vad_windows = windows;
            }
            TranscriptionPipelineEvent::AsrStart { .. } => {
                self.asr_started = Some(Instant::now());
            }
            TranscriptionPipelineEvent::AsrEnd { segments } => {
                self.asr_seconds = self
                    .asr_started
                    .map(|started| started.elapsed().as_secs_f64());
                self.asr_segments = Some(segments);
            }
            TranscriptionPipelineEvent::AlignmentStart { .. } => {
                self.alignment_started = Some(Instant::now());
            }
            TranscriptionPipelineEvent::AlignmentEnd { words } => {
                self.alignment_seconds = self
                    .alignment_started
                    .map(|started| started.elapsed().as_secs_f64());
                self.alignment_words = Some(words);
            }
            TranscriptionPipelineEvent::DiarizationStart { .. } => {
                self.diarization_started = Some(Instant::now());
            }
            TranscriptionPipelineEvent::DiarizationEnd { speakers, segments } => {
                self.diarization_seconds = self
                    .diarization_started
                    .map(|started| started.elapsed().as_secs_f64());
                self.diarization_speakers = Some(speakers);
                self.diarization_segments = Some(segments);
            }
        }
    }
}

fn push_optional_seconds(diagnostics: &mut Vec<String>, key: &str, value: Option<f64>) {
    if let Some(value) = value {
        diagnostics.push(format!("{key}={value:.6}"));
    }
}

fn push_optional_usize(diagnostics: &mut Vec<String>, key: &str, value: Option<usize>) {
    if let Some(value) = value {
        diagnostics.push(format!("{key}={value}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_reuse_does_not_invent_asr_model_load_duration() {
        let mut observer = PhaseTimingObserver::default();
        observer.observe(TranscriptionPipelineEvent::ModelReuse {
            stage: "asr".to_string(),
            provider: "candle-whisper".to_string(),
            model_id: "small".to_string(),
        });
        let mut diagnostics = Vec::new();

        observer.append_diagnostics(&mut diagnostics);

        assert!(!diagnostics
            .iter()
            .any(|value| value.starts_with("phaseAsrModelLoadSeconds=")));
    }
}
