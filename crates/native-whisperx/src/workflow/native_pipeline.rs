//! Runs one native pipeline request with the selected providers.

use audio_analysis_transcription::{
    run_transcription_pipeline_with_observer, AudioTranscriptionProvider, CtcForcedAligner,
    ForcedAlignmentProvider, TranscriptDiarizationProvider, TranscriptionPipelineRequest,
    TranscriptionPipelineResponse, VoiceActivityDetector,
};
#[cfg(any(feature = "silero-vad", feature = "pyannote-vad"))]
use audio_analysis_transcription::{
    RequestConfiguredCandleWhisperTranscriber, TranscriptionProviderSelection,
};

use super::pipeline_observer::{NativePipelineProgressObserver, PhaseTimingObserver};
use super::NativeProgressContext;
use crate::config::{NativeWhisperxConfig, NativeWhisperxError, VadMethod};
#[cfg(any(feature = "silero-vad", feature = "pyannote-vad"))]
use crate::config_mapping::build_native_request_config_for_workflow;
#[cfg(any(feature = "silero-vad", feature = "pyannote-vad"))]
use crate::native_diarization_provider;
use crate::native_media::predecode_native_request_input;
#[cfg(feature = "pyannote-vad")]
use crate::native_vad::build_pyannote_vad_provider;
#[cfg(feature = "silero-vad")]
use crate::native_vad::build_silero_vad_provider;

#[allow(dead_code)]
pub(crate) fn run_native_with_selected_vad(
    request: TranscriptionPipelineRequest,
    config: &NativeWhisperxConfig,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    run_native_with_selected_vad_and_progress(request, config, None)
}

pub(crate) fn run_native_with_selected_vad_and_progress(
    request: TranscriptionPipelineRequest,
    config: &NativeWhisperxConfig,
    progress: Option<NativeProgressContext<'_>>,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    match config.vad.method {
        VadMethod::Silero => {
            #[cfg(feature = "silero-vad")]
            {
                let mut vad_provider = build_silero_vad_provider(&config.vad)?;
                run_native_with_custom_vad(request, config, &mut vad_provider, progress)
            }
            #[cfg(not(feature = "silero-vad"))]
            {
                let _ = progress;
                let _ = (request, config);
                Err(NativeWhisperxError::InvalidConfig(
                    "native Silero VAD requires the silero-vad feature".to_string(),
                ))
            }
        }
        VadMethod::Pyannote => {
            #[cfg(feature = "pyannote-vad")]
            {
                let mut vad_provider = build_pyannote_vad_provider(&config.vad)?;
                run_native_with_custom_vad(request, config, &mut vad_provider, progress)
            }
            #[cfg(not(feature = "pyannote-vad"))]
            {
                let _ = progress;
                let _ = (request, config);
                Err(NativeWhisperxError::InvalidConfig(
                    "native pyannote VAD requires the pyannote-vad feature".to_string(),
                ))
            }
        }
        VadMethod::Energy => {
            let _ = (request, progress);
            Err(NativeWhisperxError::InvalidConfig(
                "custom native VAD was requested for energy VAD".to_string(),
            ))
        }
    }
}

#[cfg(any(feature = "silero-vad", feature = "pyannote-vad"))]
fn run_native_with_custom_vad(
    request: TranscriptionPipelineRequest,
    config: &NativeWhisperxConfig,
    vad_provider: &mut dyn VoiceActivityDetector,
    progress: Option<NativeProgressContext<'_>>,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    #[cfg(not(feature = "diarization"))]
    let _ = config;

    let TranscriptionProviderSelection::CandleWhisper(options) = &request.provider else {
        return Err(NativeWhisperxError::InvalidConfig(
            "custom native VAD requires the Candle Whisper native provider".to_string(),
        ));
    };
    let request_config = build_native_request_config_for_workflow(config)?;
    let mut asr_provider =
        RequestConfiguredCandleWhisperTranscriber::new(options.clone(), request_config);

    #[cfg(feature = "diarization")]
    {
        if request.diarization.enabled {
            let mut diarizer = native_diarization_provider(config)?;
            return run_native_with_optional_alignment_and_progress(
                request,
                vad_provider,
                &mut asr_provider,
                Some(&mut diarizer as &mut dyn TranscriptDiarizationProvider),
                progress,
            );
        }
    }

    run_native_with_optional_alignment_and_progress(
        request,
        vad_provider,
        &mut asr_provider,
        None,
        progress,
    )
}

#[allow(dead_code)]
pub(crate) fn run_native_with_optional_alignment(
    request: TranscriptionPipelineRequest,
    vad_provider: &mut dyn VoiceActivityDetector,
    asr_provider: &mut dyn AudioTranscriptionProvider,
    #[cfg_attr(not(feature = "diarization"), allow(unused_variables))] diarization_provider: Option<
        &mut dyn TranscriptDiarizationProvider,
    >,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    run_native_with_optional_alignment_and_progress(
        request,
        vad_provider,
        asr_provider,
        diarization_provider,
        None,
    )
}

pub(crate) fn run_native_with_optional_alignment_and_progress(
    request: TranscriptionPipelineRequest,
    vad_provider: &mut dyn VoiceActivityDetector,
    asr_provider: &mut dyn AudioTranscriptionProvider,
    #[cfg_attr(not(feature = "diarization"), allow(unused_variables))] diarization_provider: Option<
        &mut dyn TranscriptDiarizationProvider,
    >,
    progress: Option<NativeProgressContext<'_>>,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    let (request, mut decode_diagnostics) = predecode_native_request_input(request)?;
    let mut phase_observer = PhaseTimingObserver::default();
    let result = {
        let mut observer = NativePipelineProgressObserver::new(&mut phase_observer, progress);
        if request.alignment.enabled {
            let mut aligner = CtcForcedAligner {
                options: request.alignment.clone(),
            };
            run_transcription_pipeline_with_observer(
                request,
                vad_provider,
                asr_provider,
                Some(&mut aligner as &mut dyn ForcedAlignmentProvider),
                diarization_provider,
                &mut observer,
            )
        } else {
            run_transcription_pipeline_with_observer(
                request,
                vad_provider,
                asr_provider,
                None,
                diarization_provider,
                &mut observer,
            )
        }
    };

    result
        .map(|mut response| {
            response.diagnostics.append(&mut decode_diagnostics);
            phase_observer.append_diagnostics(&mut response.diagnostics);
            response
        })
        .map_err(|error| NativeWhisperxError::Transcription(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "media-decode")]
    use crate::config::{
        resolve_automatic_workflow_selection, AlignmentConfig, AsrConfig, DiarizationConfig,
        InputSource, OutputConfig, SelectedMediaError, SelectedMediaInput, TranslationConfig,
        VadConfig,
    };
    #[cfg(feature = "media-decode")]
    use crate::config_mapping::build_transcription_request;
    #[cfg(feature = "media-decode")]
    use crate::test_support::{
        assert_selected_media_test_runtime, write_two_spoken_audio_track_media,
    };
    use crate::test_support::{CancellingProgressObserver, RecordingProgressObserver};
    use crate::workflow::{
        CancellationHandle, TranscriptionProgressEvent, TranscriptionProgressTask,
    };
    use audio_analysis_transcription::{
        AsrRequest, AsrResponse, LoadedAudio, SpeechSpan, TranscriptionPipelineEvent,
        TranscriptionPipelineObserver, TranscriptionProviderSelection, TranscriptionSource,
        VadOptions, VadResponse,
    };
    #[cfg(feature = "diarization")]
    use audio_analysis_transcription::{DiarizationOptions, SpeakerDiarizationResponse};
    use media_core::TranscriptionContract;
    use std::fs;
    use std::path::Path;
    #[cfg(not(feature = "media-decode"))]
    use std::path::PathBuf;

    #[test]
    fn native_non_wav_decode_failure_happens_before_asr() {
        let temp = tempfile::tempdir().expect("tempdir");
        let input = temp.path().join("corrupted.mp3");
        fs::write(&input, b"not real media").expect("corrupt media");
        let request = native_test_request(TranscriptionSource::Path { path: input });
        let mut vad = RecordingVad::default();
        let mut asr = RecordingAsr::default();

        let error = run_native_with_optional_alignment(request, &mut vad, &mut asr, None)
            .expect_err("corrupt non-WAV media should fail during native decode")
            .to_string();

        assert!(error.contains("native"));
        assert!(
            error.contains("media-decode")
                || error.contains("audio-io-media-decode")
                || error.contains("FFmpeg")
        );
        assert_eq!(vad.calls, 0);
        assert_eq!(asr.calls, 0);
    }

    #[cfg(not(feature = "media-decode"))]
    #[test]
    fn native_non_wav_without_media_decode_names_required_feature() {
        let request = native_test_request(TranscriptionSource::Path {
            path: PathBuf::from("clip.mp4"),
        });
        let mut vad = RecordingVad::default();
        let mut asr = RecordingAsr::default();

        let error = run_native_with_optional_alignment(request, &mut vad, &mut asr, None)
            .expect_err("non-WAV media should require media-decode")
            .to_string();

        assert!(error.contains("media-decode feature"));
        assert!(error.contains("FFmpeg-backed container/video input"));
        assert_eq!(vad.calls, 0);
        assert_eq!(asr.calls, 0);
    }

    #[cfg(feature = "media-decode")]
    #[test]
    #[ignore = "requires RUN_NATIVE_MEDIA_DECODE_TESTS=1 plus local ffmpeg and ffprobe"]
    fn native_media_decode_mp3_normalizes_before_asr(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        if std::env::var("RUN_NATIVE_MEDIA_DECODE_TESTS")
            .ok()
            .as_deref()
            != Some("1")
        {
            return Ok(());
        }
        let temp = tempfile::tempdir()?;
        let wav = temp.path().join("source.wav");
        let mp3 = temp.path().join("source.mp3");
        write_stereo_wav_8khz(&wav)?;
        let output = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(&wav)
            .arg(&mp3)
            .output()?;
        assert!(
            output.status.success(),
            "ffmpeg failed to create mp3 fixture: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let request = native_test_request(TranscriptionSource::Path { path: mp3 });
        let mut vad = RecordingVad::default();
        let mut asr = RecordingAsr::default();

        let response = run_native_with_optional_alignment(request, &mut vad, &mut asr, None)?;

        assert_eq!(vad.calls, 1);
        assert_eq!(asr.calls, 1);
        let audio = asr.audio.expect("ASR should receive decoded media");
        assert_eq!(audio.sample_rate, 16_000);
        assert_eq!(audio.channels, 1);
        assert!(!audio.samples.is_empty());
        assert!(response
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic == "nativeDecodeRoute=audio-io-media-decode"));
        Ok(())
    }

    #[cfg(feature = "media-decode")]
    #[test]
    fn selected_media_decodes_distinguishable_tracks_and_preserves_default(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        assert_selected_media_test_runtime();
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("two-spoken-audio-tracks.mkv");
        write_two_spoken_audio_track_media(&input)?;

        let decode = |audio_track: Option<usize>| -> Result<Vec<f32>, SelectedMediaError> {
            let config = NativeWhisperxConfig {
                input: InputSource::Path {
                    path: input.clone(),
                },
                asr: AsrConfig::default(),
                translation: TranslationConfig::default(),
                vad: VadConfig::default(),
                alignment: AlignmentConfig {
                    enabled: false,
                    ..AlignmentConfig::default()
                },
                diarization: DiarizationConfig::default(),
                output: OutputConfig::default(),
            };
            let request = if let Some(audio_track) = audio_track {
                let resolved = resolve_automatic_workflow_selection(&config)?;
                crate::config_mapping::build_transcription_request_from_resolved_config_with_selected_media(
                    &resolved.config,
                    Some(SelectedMediaInput::new(audio_track)),
                )?
            } else {
                build_transcription_request(&config)?
            };
            let mut vad = RecordingVad::default();
            let mut asr = RecordingAsr::default();
            run_native_with_optional_alignment(request, &mut vad, &mut asr, None)?;
            Ok(asr
                .audio
                .expect("ASR should receive upstream-decoded media")
                .samples)
        };

        let default = decode(None)?;
        let first = decode(Some(0))?;
        let second = decode(Some(1))?;

        assert_eq!(
            default, first,
            "omitting selection must preserve the default track"
        );
        assert_ne!(first, second, "spoken tracks must remain distinguishable");
        Ok(())
    }

    #[test]
    fn native_wav_path_decodes_to_mono_16khz_before_asr(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("stereo-8khz.wav");
        write_stereo_wav_8khz(&input)?;
        let request = native_test_request(TranscriptionSource::Path {
            path: input.clone(),
        });
        let mut vad = RecordingVad::default();
        let mut asr = RecordingAsr::default();

        let response = run_native_with_optional_alignment(request, &mut vad, &mut asr, None)?;

        assert_eq!(vad.calls, 1);
        assert_eq!(asr.calls, 1);
        let audio = asr.audio.expect("ASR should receive predecoded audio");
        assert_eq!(audio.sample_rate, 16_000);
        assert_eq!(audio.channels, 1);
        assert_eq!(audio.samples.len(), 16_000);
        assert_eq!(
            audio.source.as_deref(),
            Some(input.to_string_lossy().as_ref())
        );
        assert!(response
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic == "nativeDecodeRoute=native-wav-reader"));
        assert!(response
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic == "nativeDecodeOutputSampleRate=16000"));
        assert!(response
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic == "nativeDecodeOutputChannels=1"));
        Ok(())
    }

    fn native_test_request(source: TranscriptionSource) -> TranscriptionPipelineRequest {
        TranscriptionPipelineRequest {
            source,
            provider: TranscriptionProviderSelection::CandleWhisper(Default::default()),
            vad: Default::default(),
            alignment: Default::default(),
            diarization: Default::default(),
            output: Default::default(),
        }
    }

    fn write_stereo_wav_8khz(path: &Path) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let channels = 2u16;
        let sample_rate = 8_000u32;
        let bits_per_sample = 16u16;
        let frames = 8_000u32;
        let data_len = frames * channels as u32 * (bits_per_sample as u32 / 8);
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * channels as u32 * 2).to_le_bytes());
        bytes.extend_from_slice(&(channels * 2).to_le_bytes());
        bytes.extend_from_slice(&bits_per_sample.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for _ in 0..8_000 {
            bytes.extend_from_slice(&16_384i16.to_le_bytes());
            bytes.extend_from_slice(&0i16.to_le_bytes());
        }
        fs::write(path, bytes)?;
        Ok(())
    }

    #[derive(Default)]
    struct RecordingVad {
        calls: usize,
    }

    impl VoiceActivityDetector for RecordingVad {
        fn provider_id(&self) -> &str {
            "recording-vad"
        }

        fn detect_speech(
            &mut self,
            audio: &audio_analysis_speakers::SpeakerAudio<'_>,
            _options: &VadOptions,
        ) -> media_core::Result<VadResponse> {
            self.calls += 1;
            Ok(VadResponse {
                segments: vec![SpeechSpan::new(
                    0.0,
                    (audio.samples().len() as f64 / audio.sample_rate() as f64).max(1.0 / 16_000.0),
                    1.0,
                )?],
                diagnostics: Vec::new(),
            })
        }
    }

    #[derive(Default)]
    struct RecordingAsr {
        calls: usize,
        audio: Option<LoadedAudio>,
    }

    impl AudioTranscriptionProvider for RecordingAsr {
        fn provider_id(&self) -> &str {
            "recording-asr"
        }

        fn transcribe(&mut self, request: AsrRequest) -> media_core::Result<AsrResponse> {
            self.calls += 1;
            self.audio = Some(request.audio);
            Ok(AsrResponse {
                model_id: request.model_id,
                language: request.language,
                transcript: TranscriptionContract::new(Vec::new()),
                diagnostics: Vec::new(),
            })
        }

        fn transcribe_with_observer(
            &mut self,
            request: AsrRequest,
            observer: &mut dyn TranscriptionPipelineObserver,
        ) -> media_core::Result<AsrResponse> {
            observer.model_resolution_start("asr", self.provider_id(), &request.model_id);
            observer.model_download_start("asr", "recording-download", &request.model_id);
            observer.model_download_end("asr", "recording-download", &request.model_id, 0.1);
            observer.model_resolution_end(
                "asr",
                self.provider_id(),
                &request.model_id,
                "offline-fixture",
            );
            observer.observe(TranscriptionPipelineEvent::ModelLoadStart {
                stage: "asr".to_string(),
                provider: self.provider_id().to_string(),
                model_id: request.model_id.clone(),
            });
            observer.observe(TranscriptionPipelineEvent::ModelLoadEnd {
                stage: "asr".to_string(),
                provider: self.provider_id().to_string(),
                model_id: request.model_id.clone(),
                duration_seconds: 0.25,
            });
            observer.observe(TranscriptionPipelineEvent::ModelReuse {
                stage: "asr".to_string(),
                provider: self.provider_id().to_string(),
                model_id: request.model_id.clone(),
            });
            self.transcribe(request)
        }
    }

    struct DiagnosticAsr;

    impl AudioTranscriptionProvider for DiagnosticAsr {
        fn provider_id(&self) -> &str {
            "candle-whisper"
        }

        fn transcribe(&mut self, request: AsrRequest) -> media_core::Result<AsrResponse> {
            Ok(AsrResponse {
                model_id: request.model_id,
                language: request.language,
                transcript: TranscriptionContract::new(Vec::new()),
                diagnostics: [
                    "provider=candle-whisper",
                    "requestedComputeType=int8",
                    "resolvedComputeType=int8",
                    "computeType=int8",
                    "modelFormat=gguf-q8_0",
                    "asrModelSource=explicit-bundle",
                    "cacheReuse=miss",
                    "generatedTokenCount=1",
                    "phaseTiming.encoderSeconds=0.100000",
                    "phaseTiming.decoderSeconds=0.200000",
                    "phaseTiming.asrSeconds=0.300000",
                ]
                .into_iter()
                .map(str::to_string)
                .collect(),
            })
        }
    }

    #[cfg(feature = "diarization")]
    #[derive(Default)]
    struct MustNotDiarize {
        calls: usize,
    }

    #[cfg(feature = "diarization")]
    impl TranscriptDiarizationProvider for MustNotDiarize {
        fn provider_id(&self) -> &str {
            "must-not-diarize"
        }

        fn diarize(
            &mut self,
            _audio: LoadedAudio,
            _transcript: &TranscriptionContract,
            _options: &DiarizationOptions,
        ) -> media_core::Result<SpeakerDiarizationResponse> {
            self.calls += 1;
            panic!("diarization must not start after cancellation")
        }
    }

    #[test]
    fn cooperative_cancellation_stops_before_each_native_provider_phase() {
        for (cancel_at, expected_vad_calls, expected_asr_calls) in [
            (TranscriptionProgressTask::Decode, 0, 0),
            (TranscriptionProgressTask::Vad, 0, 0),
            (TranscriptionProgressTask::Asr, 1, 0),
        ] {
            let request = native_test_request(TranscriptionSource::Samples {
                samples: vec![0.1; 16_000],
                sample_rate: 16_000,
                channels: 1,
                source: Some("sample.wav".to_string()),
            });
            let mut vad = RecordingVad::default();
            let mut asr = RecordingAsr::default();
            let cancellation = CancellationHandle::new();
            let mut progress = CancellingProgressObserver {
                cancellation: cancellation.clone(),
                cancel_at,
                after_task: false,
                events: Vec::new(),
            };
            let mut task_tracker = crate::workflow::ProgressTaskTracker::default();

            let error = run_native_with_optional_alignment_and_progress(
                request,
                &mut vad,
                &mut asr,
                None,
                Some(crate::workflow::NativeProgressContext {
                    observer: &mut progress,
                    file_index: 0,
                    task_tracker: &mut task_tracker,
                    cancellation: &cancellation,
                }),
            )
            .expect_err("cancellation should stop before the selected native phase");

            assert!(error.to_string().contains("cancelled"));
            assert_eq!(vad.calls, expected_vad_calls, "cancel_at={cancel_at:?}");
            assert_eq!(asr.calls, expected_asr_calls, "cancel_at={cancel_at:?}");
        }
    }

    #[test]
    fn cancellation_after_asr_prevents_later_finite_phases() {
        let request = native_test_request(TranscriptionSource::Samples {
            samples: vec![0.1; 16_000],
            sample_rate: 16_000,
            channels: 1,
            source: Some("sample.wav".to_string()),
        });
        let mut vad = RecordingVad::default();
        let mut asr = RecordingAsr::default();
        let cancellation = CancellationHandle::new();
        let mut progress = CancellingProgressObserver {
            cancellation: cancellation.clone(),
            cancel_at: TranscriptionProgressTask::Asr,
            after_task: true,
            events: Vec::new(),
        };
        let mut task_tracker = crate::workflow::ProgressTaskTracker::default();

        let error = run_native_with_optional_alignment_and_progress(
            request,
            &mut vad,
            &mut asr,
            None,
            Some(crate::workflow::NativeProgressContext {
                observer: &mut progress,
                file_index: 0,
                task_tracker: &mut task_tracker,
                cancellation: &cancellation,
            }),
        )
        .expect_err("cancellation after ASR should stop before later finite phases");

        assert!(error.to_string().contains("cancelled"));
        assert_eq!(vad.calls, 1);
        assert_eq!(asr.calls, 1);
    }

    #[cfg(feature = "diarization")]
    #[test]
    fn cancellation_at_diarization_start_skips_diarization_provider() {
        let mut request = native_test_request(TranscriptionSource::Samples {
            samples: vec![0.1; 16_000],
            sample_rate: 16_000,
            channels: 1,
            source: Some("sample.wav".to_string()),
        });
        request.diarization.enabled = true;
        let mut vad = RecordingVad::default();
        let mut asr = RecordingAsr::default();
        let mut diarizer = MustNotDiarize::default();
        let cancellation = CancellationHandle::new();
        let mut progress = CancellingProgressObserver {
            cancellation: cancellation.clone(),
            cancel_at: TranscriptionProgressTask::Diarization,
            after_task: false,
            events: Vec::new(),
        };
        let mut task_tracker = crate::workflow::ProgressTaskTracker::default();

        run_native_with_optional_alignment_and_progress(
            request,
            &mut vad,
            &mut asr,
            Some(&mut diarizer),
            Some(crate::workflow::NativeProgressContext {
                observer: &mut progress,
                file_index: 0,
                task_tracker: &mut task_tracker,
                cancellation: &cancellation,
            }),
        )
        .expect_err("cancellation should stop before diarization provider work");

        assert_eq!(diarizer.calls, 0);
    }

    #[test]
    fn native_progress_bridge_forwards_task_and_model_events() {
        let request = native_test_request(TranscriptionSource::Samples {
            samples: vec![0.1; 16_000],
            sample_rate: 16_000,
            channels: 1,
            source: Some("sample.wav".to_string()),
        });
        let mut vad = RecordingVad::default();
        let mut asr = RecordingAsr::default();
        let mut progress = RecordingProgressObserver::default();
        let mut task_tracker = crate::workflow::ProgressTaskTracker::default();
        let cancellation = CancellationHandle::new();

        let response = run_native_with_optional_alignment_and_progress(
            request,
            &mut vad,
            &mut asr,
            None,
            Some(crate::workflow::NativeProgressContext {
                observer: &mut progress,
                file_index: 0,
                task_tracker: &mut task_tracker,
                cancellation: &cancellation,
            }),
        )
        .expect("native pipeline should run with progress observer");

        assert!(response.accepted);
        assert!(response
            .diagnostics
            .contains(&"phaseAsrModelLoadSeconds=0.250000".to_string()));
        assert_eq!(task_tracker.current(), None);
        assert!(progress
            .events
            .contains(&TranscriptionProgressEvent::TaskStart {
                file_index: 0,
                task: TranscriptionProgressTask::Decode,
            }));
        let positions = progress
            .events
            .iter()
            .enumerate()
            .filter_map(|(index, event)| match event {
                TranscriptionProgressEvent::ModelResolutionStart { .. } => Some((0, index)),
                TranscriptionProgressEvent::ModelDownloadStart { .. } => Some((1, index)),
                TranscriptionProgressEvent::ModelDownloadEnd { .. } => Some((2, index)),
                TranscriptionProgressEvent::ModelResolutionEnd { .. } => Some((3, index)),
                TranscriptionProgressEvent::ModelLoadStart { .. } => Some((4, index)),
                TranscriptionProgressEvent::ModelLoadEnd { .. } => Some((5, index)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            positions.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4, 5]
        );
        assert!(positions.windows(2).all(|pair| pair[0].1 < pair[1].1));
        assert!(progress.events.iter().any(|event| matches!(
            event,
            TranscriptionProgressEvent::TaskEnd {
                file_index: 0,
                task: TranscriptionProgressTask::Asr,
                ..
            }
        )));
        assert!(progress
            .events
            .contains(&TranscriptionProgressEvent::ModelLoadStart {
                file_index: 0,
                task: TranscriptionProgressTask::Asr,
                provider: "recording-asr".to_string(),
                model_id: "openai/whisper-large-v3-turbo".to_string(),
            }));
        assert!(progress
            .events
            .contains(&TranscriptionProgressEvent::ModelLoadEnd {
                file_index: 0,
                task: TranscriptionProgressTask::Asr,
                provider: "recording-asr".to_string(),
                model_id: "openai/whisper-large-v3-turbo".to_string(),
                duration_seconds: 0.25,
            }));
        assert!(progress
            .events
            .contains(&TranscriptionProgressEvent::ModelReuse {
                file_index: 0,
                task: TranscriptionProgressTask::Asr,
                provider: "recording-asr".to_string(),
                model_id: "openai/whisper-large-v3-turbo".to_string(),
            }));
    }

    #[test]
    fn native_pipeline_preserves_upstream_q8_diagnostics() {
        let request = native_test_request(TranscriptionSource::Samples {
            samples: vec![0.1; 16_000],
            sample_rate: 16_000,
            channels: 1,
            source: Some("sample.wav".to_string()),
        });
        let mut vad = RecordingVad::default();
        let mut asr = DiagnosticAsr;

        let response = run_native_with_optional_alignment(request, &mut vad, &mut asr, None)
            .expect("native Q8 diagnostic pipeline should run");

        for expected in [
            "provider=candle-whisper",
            "requestedComputeType=int8",
            "resolvedComputeType=int8",
            "computeType=int8",
            "modelFormat=gguf-q8_0",
            "asrModelSource=explicit-bundle",
            "cacheReuse=miss",
            "generatedTokenCount=1",
            "phaseTiming.encoderSeconds=0.100000",
            "phaseTiming.decoderSeconds=0.200000",
            "phaseTiming.asrSeconds=0.300000",
        ] {
            assert!(response.diagnostics.contains(&expected.to_string()));
        }
        assert!(response
            .diagnostics
            .iter()
            .any(|value| value.starts_with("phaseAsrSeconds=")));
    }
}
