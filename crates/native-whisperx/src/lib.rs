#![doc = include_str!("../README.md")]

#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::path::{Path, PathBuf};

mod review;
mod speaker_directory;
pub use review::{
    export_reviewed_transcription, export_reviewed_transcription_layer,
    import_review_transcription, review_transcription, review_translation_source,
    translation_source_transcription, ReviewExportLayer, ReviewedTranscription, SegmentCorrection,
};

#[cfg(all(test, feature = "diarization"))]
use audio_analysis_speakers::{SpeakerAudio, SpeakerLibrary, SpectralSpeakerEmbedder};
#[cfg(all(test, feature = "diarization"))]
use audio_analysis_transcription::SpeakerDiarizationOptions;
#[cfg(all(test, feature = "whisperx-compat"))]
use audio_analysis_transcription::WhisperXDevice;
#[cfg(test)]
use audio_analysis_transcription::{
    AlignmentInterpolationMethod as UpstreamAlignmentInterpolationMethod, AsrRequest, AsrResponse,
    AudioTranscriptionProvider, CandleWhisperComputeType, CandleWhisperDecodeRuntime, LoadedAudio,
    NativeDevicePreference, SpeakerAssignmentPolicy, SpeechSpan, TranscriptionPipelineEvent,
    TranscriptionPipelineObserver, TranscriptionPipelineRequest, TranscriptionPipelineResponse,
    TranscriptionProviderSelection, TranscriptionSource,
    TranscriptionTask as UpstreamTranscriptionTask, VadOptions, VadResponse, VoiceActivityDetector,
};
#[cfg(all(test, feature = "diarization"))]
use audio_analysis_transcription::{
    DiarizationOptions, SpeakerDiarizationResponse, TranscriptDiarizationProvider,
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
mod output;
mod parity;
mod report;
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
    LiveWindowTranscriptObservation, LiveWindowingConfig, LiveWindowingError,
    NoopLiveTranscriptionProgressObserver, LIVE_PCM_SAMPLE_RATE,
};
pub use output::whisperx_json_value;
pub use parity::{
    compare_with_whisperx, run_parity_fixture_suite, run_parity_preflight, run_whisperx_oracle,
};
pub use timed_text::transcription_to_timed_text;
pub use workflow::{
    run, run_live_asr_window, run_live_asr_window_with_observer, run_many, run_many_selected_media,
    run_many_selected_media_with_control, run_many_selected_media_with_observer,
    run_many_with_control, run_many_with_observer, run_selected_media,
    run_selected_media_with_control, run_selected_media_with_observer, run_with_control,
    run_with_observer, CancellationHandle, FiniteCancellation, FiniteTranscriptionOutcome,
    MultiInputTranscriptionOutcome, NoopTranscriptionProgressObserver, TranscriptionProgressEvent,
    TranscriptionProgressObserver, TranscriptionProgressTask, TranscriptionSession,
    UnfinishedTranscription,
};

#[cfg(all(test, feature = "silero-vad"))]
use config_mapping::resolve_silero_model_path;
#[cfg(all(test, feature = "silero-vad"))]
use config_mapping::validate_native_silero_config;
#[cfg(test)]
use config_mapping::{
    build_transcription_request, map_diarization, native_language_hint,
    run_native_with_optional_alignment, run_native_with_optional_alignment_and_progress,
    validate_native_diarization_support,
};
#[cfg(all(test, feature = "diarization"))]
use diarization::{
    runtime_speaker_library_status, ConfiguredNativeDiarizationProvider, RuntimeSpeakerLibrary,
    RuntimeSpeakerLibraryStatus,
};
mod diarization;
mod speaker;
mod translation;

#[cfg(feature = "diarization")]
pub(crate) use diarization::native_diarization_provider;
pub use speaker::correct_speaker;
pub(crate) use speaker::save_draft_speakers_from_response;
pub(crate) use translation::run_native_with_translation_with_progress;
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
#[cfg(all(test, feature = "translation"))]
use translation::{
    resolve_translation_bundle, TranslationWeightFormat, REQUIRED_TRANSLATION_FILES,
};
#[cfg(test)]
use translation::{translate_response_segments, SegmentTranslator, TranslationRunOptions};
#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript_contract::TranscriptionContractExt;

    const WHISPERX_SAMPLE: &[u8] =
        include_bytes!("../../../tests/fixtures/whisperx-parity-sample.json");

    fn q8_bundle_without(missing: &[&str]) -> tempfile::TempDir {
        let bundle = tempfile::tempdir().expect("Q8 bundle tempdir");
        for name in CandleWhisperComputeType::Int8.required_bundle_files() {
            if !missing.contains(name) {
                fs::write(bundle.path().join(name), []).expect("write Q8 bundle member");
            }
        }
        bundle
    }

    fn q8_config(bundle: Option<&Path>) -> NativeWhisperxConfig {
        NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                device: DevicePreference::Cpu,
                compute_type: Some("int8".to_string()),
                whisper_bundle: bundle.map(Path::to_path_buf),
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig {
                enabled: false,
                ..AlignmentConfig::default()
            },
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        }
    }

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

    #[test]
    fn selected_media_input_maps_to_upstream_media_source() {
        let path = PathBuf::from("two-audio-tracks.mkv");
        let config = NativeWhisperxConfig {
            input: InputSource::Path { path: path.clone() },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        };
        let resolved = resolve_automatic_workflow_selection(&config)
            .expect("selected-media workflow should resolve");
        let request = crate::config_mapping::build_transcription_request_from_resolved_config_with_selected_media(
            &resolved.config,
            Some(SelectedMediaInput::new(1)),
        )
        .expect("selected media should map to the upstream media request");

        assert_eq!(
            request.source,
            TranscriptionSource::Media {
                path,
                audio_stream: 1,
            }
        );
    }

    #[test]
    fn legacy_input_source_remains_exhaustively_matchable() {
        fn legacy_source_kind(source: &InputSource) -> &'static str {
            match source {
                InputSource::Path { .. } => "path",
                InputSource::Samples { .. } => "samples",
            }
        }

        assert_eq!(
            legacy_source_kind(&InputSource::Path {
                path: PathBuf::from("sample.wav")
            }),
            "path"
        );
    }

    #[test]
    fn selected_media_api_keeps_legacy_config_input_serialization_unchanged() {
        let config = NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        };

        let serialized = serde_json::to_value(config).expect("legacy config should serialize");
        assert_eq!(
            serialized["input"],
            serde_json::json!({
                "kind": "path",
                "path": "sample.wav"
            })
        );
        assert_eq!(
            serde_json::to_value(SelectedMediaInput::new(1))
                .expect("additive selection should serialize separately"),
            serde_json::json!({
                "audioTrack": 1
            })
        );
    }

    #[test]
    fn external_whisperx_rejects_selected_media_before_decode_or_feature_checks() {
        let error = run_selected_media(
            NativeWhisperxConfig {
                input: InputSource::Path {
                    path: PathBuf::from("missing.mkv"),
                },
                asr: AsrConfig {
                    provider: AsrProvider::ExternalWhisperX,
                    ..AsrConfig::default()
                },
                translation: TranslationConfig::default(),
                vad: VadConfig::default(),
                alignment: AlignmentConfig::default(),
                diarization: DiarizationConfig::default(),
                output: OutputConfig::default(),
            },
            SelectedMediaInput::new(1),
        )
        .expect_err("selected media must remain native-only");

        assert!(matches!(
            &error,
            SelectedMediaError::Workflow(NativeWhisperxError::InvalidConfig(_))
        ));
        let message = error.to_string();
        assert!(message.contains("Python WhisperX product provider is retired"));
        assert!(!message.contains("feature is disabled"));
        assert!(!message.contains("decode"));
    }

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

    #[cfg(feature = "media-decode")]
    #[test]
    fn invalid_audio_track_reports_available_streams_before_provider_work(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        assert_selected_media_test_runtime();
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("two-spoken-audio-tracks.mkv");
        write_two_spoken_audio_track_media(&input)?;
        let mut progress = RecordingProgressObserver::default();
        let provider_marker = temp.path().join("provider-setup.marker");
        crate::workflow::set_provider_setup_marker(provider_marker.clone());

        let error = crate::run_selected_media_with_observer(
            NativeWhisperxConfig {
                input: InputSource::Path { path: input },
                asr: AsrConfig {
                    model_cache_only: true,
                    model_dir: Some(temp.path().join("automatic-model-resolution")),
                    ..AsrConfig::default()
                },
                translation: TranslationConfig::default(),
                vad: VadConfig {
                    selection: ConfigSelection::Automatic,
                    ..VadConfig::default()
                },
                alignment: AlignmentConfig::default(),
                diarization: DiarizationConfig {
                    enabled: true,
                    model_selection: ConfigSelection::Automatic,
                    ..DiarizationConfig::default()
                },
                output: OutputConfig::default(),
            },
            SelectedMediaInput::new(2),
            &mut progress,
        )
        .expect_err("out-of-range audio track should fail before provider work");
        crate::workflow::clear_provider_setup_marker();

        let SelectedMediaError::StreamSelection {
            audio_track,
            reason,
            available_streams,
            ..
        } = &error
        else {
            panic!("expected typed selected-media stream-selection error");
        };
        assert_eq!(*audio_track, 2);
        assert_eq!(*reason, SelectedMediaErrorReason::OutOfRange);
        assert_eq!(available_streams.streams.len(), 3);
        assert_eq!(
            available_streams
                .streams
                .iter()
                .filter(|stream| stream.audio_stream_ordinal.is_some())
                .count(),
            2
        );
        let message = error.to_string();
        assert!(message.contains("invalid zero-based audio track 2"));
        assert!(message.contains("OutOfRange"));
        assert!(message.contains("available streams:"));
        assert!(message.contains("type=Video"));
        assert!(message.contains("audio-track=0"));
        assert!(message.contains("audio-track=1"));
        assert!(message.contains("before model loading"));
        assert!(!provider_marker.exists());
        assert!(!progress.events.iter().any(|event| matches!(
            event,
            TranscriptionProgressEvent::ModelResolutionStart { .. }
                | TranscriptionProgressEvent::ModelLoadStart { .. }
        )));
        Ok(())
    }

    #[cfg(feature = "media-decode")]
    #[test]
    fn selected_audio_ordinal_rejects_video_only_inventory_as_no_audio_streams(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        assert_selected_media_test_runtime();
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("video-only.mkv");
        write_video_only_media(&input)?;
        let mut observer = NoopTranscriptionProgressObserver;
        let cancellation = CancellationHandle::new();

        let error = run_selected_media_with_control(
            NativeWhisperxConfig {
                input: InputSource::Path {
                    path: input.clone(),
                },
                asr: AsrConfig::default(),
                translation: TranslationConfig::default(),
                vad: VadConfig::default(),
                alignment: AlignmentConfig::default(),
                diarization: DiarizationConfig::default(),
                output: OutputConfig::default(),
            },
            SelectedMediaInput::new(0),
            &mut observer,
            &cancellation,
        )
        .expect_err("audio ordinal zero must not select global video stream zero");

        let SelectedMediaError::StreamSelection {
            path,
            audio_track,
            reason,
            available_streams,
            ..
        } = error
        else {
            panic!("expected typed selected-media stream-selection error");
        };
        assert_eq!(path, input);
        assert_eq!(audio_track, 0);
        assert_eq!(reason, SelectedMediaErrorReason::NoAudioStreams);
        assert_eq!(available_streams.streams.len(), 1);
        assert_eq!(
            available_streams.streams[0].media_type,
            SelectedMediaType::Video
        );
        assert_eq!(available_streams.streams[0].index, 0);
        assert_eq!(available_streams.streams[0].audio_stream_ordinal, None);
        Ok(())
    }

    #[cfg(feature = "media-decode")]
    #[test]
    fn reusable_multi_input_validates_selected_media_before_provider_setup(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        assert_selected_media_test_runtime();
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("two-spoken-audio-tracks.mkv");
        write_two_spoken_audio_track_media(&input)?;
        let provider_marker = temp.path().join("reusable-provider-setup.marker");
        crate::workflow::set_provider_setup_marker(provider_marker.clone());
        let mut observer = NoopTranscriptionProgressObserver;
        let cancellation = CancellationHandle::new();
        let config = || NativeWhisperxConfig {
            input: InputSource::Path {
                path: input.clone(),
            },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        };

        let error = run_many_selected_media_with_control(
            vec![config(), config()],
            SelectedMediaInput::new(2),
            &mut observer,
            &cancellation,
        )
        .expect_err("reusable multi-input control must validate selected media first");
        crate::workflow::clear_provider_setup_marker();

        assert!(matches!(
            &error,
            SelectedMediaError::StreamSelection {
                audio_track: 2,
                reason: SelectedMediaErrorReason::OutOfRange,
                ..
            }
        ));
        let message = error.to_string();
        assert!(message.contains("invalid zero-based audio track 2"));
        assert!(message.contains("available streams:"));
        assert!(!provider_marker.exists());
        Ok(())
    }

    #[cfg(all(feature = "media-decode", feature = "pyannote-vad"))]
    #[test]
    fn custom_vad_validates_selected_media_before_provider_setup(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        assert_selected_media_test_runtime();
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("two-spoken-audio-tracks.mkv");
        write_two_spoken_audio_track_media(&input)?;
        let model = temp.path().join("segmentation.onnx");
        fs::write(
            &model,
            b"provider construction must not read this marker model",
        )?;
        let provider_marker = temp.path().join("custom-vad-provider-setup.marker");
        crate::workflow::set_provider_setup_marker(provider_marker.clone());

        let error = run_selected_media(
            NativeWhisperxConfig {
                input: InputSource::Path { path: input },
                asr: AsrConfig::default(),
                translation: TranslationConfig::default(),
                vad: VadConfig {
                    method: VadMethod::Pyannote,
                    selection: ConfigSelection::Explicit,
                    model_bundle: Some(model),
                    ..VadConfig::default()
                },
                alignment: AlignmentConfig::default(),
                diarization: DiarizationConfig::default(),
                output: OutputConfig::default(),
            },
            SelectedMediaInput::new(2),
        )
        .expect_err("custom VAD route must validate selected media first")
        .to_string();
        crate::workflow::clear_provider_setup_marker();

        assert!(error.contains("invalid zero-based audio track 2"));
        assert!(error.contains("available streams:"));
        assert!(!provider_marker.exists());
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

    #[cfg(feature = "media-decode")]
    fn assert_selected_media_test_runtime() {
        let ffmpeg = std::process::Command::new("ffmpeg")
            .arg("-version")
            .output();
        let ffprobe = std::process::Command::new("ffprobe")
            .arg("-version")
            .output();
        let flite = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-h", "filter=flite"])
            .output();
        assert!(
            ffmpeg.is_ok_and(|output| output.status.success()),
            "selected-media tests require ffmpeg on PATH"
        );
        assert!(
            ffprobe.is_ok_and(|output| output.status.success()),
            "selected-media tests require ffprobe on PATH"
        );
        assert!(
            flite.is_ok_and(|output| {
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("Filter flite")
            }),
            "selected-media tests require FFmpeg's deterministic flite speech filter"
        );
    }

    #[cfg(feature = "media-decode")]
    fn write_two_spoken_audio_track_media(
        path: &Path,
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let output = std::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=16x16:d=4:r=10",
                "-f",
                "lavfi",
                "-i",
                "flite=text='the first selected audio track says hello':voice=kal",
                "-f",
                "lavfi",
                "-i",
                "flite=text='the second selected audio track says goodbye now':voice=slt",
                "-map",
                "0:v:0",
                "-map",
                "1:a:0",
                "-map",
                "2:a:0",
                "-c:v",
                "ffv1",
                "-c:a",
                "pcm_s16le",
                "-disposition:a:0",
                "default",
                "-disposition:a:1",
                "0",
                "-t",
                "4",
            ])
            .arg(path)
            .output()?;
        if !output.status.success() {
            return Err(format!(
                "ffmpeg failed to create spoken selected-media fixture: {}",
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        Ok(())
    }

    #[cfg(feature = "media-decode")]
    fn write_video_only_media(path: &Path) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let output = std::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=16x16:d=0.2",
                "-an",
                "-c:v",
                "ffv1",
            ])
            .arg(path)
            .output()?;
        if !output.status.success() {
            return Err(format!(
                "ffmpeg failed to create video-only fixture: {}",
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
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

    #[derive(Default)]
    struct RecordingProgressObserver {
        events: Vec<TranscriptionProgressEvent>,
    }

    impl TranscriptionProgressObserver for RecordingProgressObserver {
        fn observe(&mut self, event: TranscriptionProgressEvent) {
            self.events.push(event);
        }
    }

    struct CancellingProgressObserver {
        cancellation: CancellationHandle,
        cancel_at: TranscriptionProgressTask,
        after_task: bool,
        events: Vec<TranscriptionProgressEvent>,
    }

    impl TranscriptionProgressObserver for CancellingProgressObserver {
        fn observe(&mut self, event: TranscriptionProgressEvent) {
            let should_cancel = if self.after_task {
                matches!(
                    event,
                    TranscriptionProgressEvent::TaskEnd { task, .. } if task == self.cancel_at
                )
            } else {
                matches!(
                    event,
                    TranscriptionProgressEvent::TaskStart { task, .. } if task == self.cancel_at
                )
            };
            if should_cancel {
                self.cancellation.cancel();
            }
            self.events.push(event);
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

    #[test]
    fn cancellation_at_output_start_prevents_output_writing() {
        let temp = tempfile::tempdir().expect("tempdir");
        let response = TranscriptionPipelineResponse {
            accepted: true,
            operation: "audio.transcription.transcribe".to_string(),
            provider: "offline-test".to_string(),
            model_id: "offline-test".to_string(),
            transcript: TranscriptionContract::new(Vec::new()),
            vad_segments: Vec::new(),
            alignment: None,
            diarization: None,
            artifacts: Vec::new(),
            diagnostics: Vec::new(),
        };
        let cancellation = CancellationHandle::new();
        let mut progress = CancellingProgressObserver {
            cancellation: cancellation.clone(),
            cancel_at: TranscriptionProgressTask::Output,
            after_task: false,
            events: Vec::new(),
        };
        let mut task_tracker = crate::workflow::ProgressTaskTracker::default();

        crate::workflow::write_outputs_with_control(
            &response,
            &OutputConfig {
                output_dir: Some(temp.path().to_path_buf()),
                basename: Some("cancelled".to_string()),
                ..OutputConfig::default()
            },
            false,
            0,
            &mut progress,
            &cancellation,
            &mut task_tracker,
        )
        .expect_err("cancellation should win before output writing");

        assert_eq!(
            task_tracker.current(),
            Some(TranscriptionProgressTask::Output)
        );
        assert_eq!(
            std::fs::read_dir(temp.path()).expect("output dir").count(),
            0
        );
        assert!(!progress.events.iter().any(|event| matches!(
            event,
            TranscriptionProgressEvent::TaskEnd {
                task: TranscriptionProgressTask::Output,
                ..
            }
        )));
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

    #[test]
    fn run_with_observer_reports_failure_before_returning_error() {
        let mut progress = RecordingProgressObserver::default();
        let error = crate::workflow::run_with_observer(
            NativeWhisperxConfig {
                input: InputSource::Path {
                    path: PathBuf::from("broken.wav"),
                },
                asr: AsrConfig::default(),
                translation: TranslationConfig::default(),
                vad: VadConfig::default(),
                alignment: AlignmentConfig::default(),
                diarization: DiarizationConfig::default(),
                output: OutputConfig {
                    formats: Vec::new(),
                    ..OutputConfig::default()
                },
            },
            &mut progress,
        )
        .expect_err("invalid output config should fail")
        .to_string();

        assert!(error.contains("at least one output format is required"));
        assert!(progress.events.iter().any(|event| matches!(
            event,
            TranscriptionProgressEvent::Failure {
                file_index: 0,
                input,
                task: None,
                message,
                ..
            } if input == &PathBuf::from("broken.wav")
                && message.contains("at least one output format is required")
        )));
    }

    #[test]
    fn run_one_with_observer_preserves_multi_input_file_index_on_failure() {
        let mut progress = RecordingProgressObserver::default();
        let cancellation = CancellationHandle::new();
        let error = crate::workflow::run_one_with_observer(
            NativeWhisperxConfig {
                input: InputSource::Path {
                    path: PathBuf::from("second.wav"),
                },
                asr: AsrConfig::default(),
                translation: TranslationConfig::default(),
                vad: VadConfig::default(),
                alignment: AlignmentConfig::default(),
                diarization: DiarizationConfig::default(),
                output: OutputConfig {
                    formats: Vec::new(),
                    ..OutputConfig::default()
                },
            },
            1,
            3,
            &mut progress,
            false,
            &cancellation,
        )
        .expect_err("invalid output config should fail")
        .to_string();

        assert!(error.contains("at least one output format is required"));
        assert!(progress.events.iter().any(|event| matches!(
            event,
            TranscriptionProgressEvent::FileStart {
                file_index: 1,
                total_files: 3,
                input,
            } if input == &PathBuf::from("second.wav")
        )));
        assert!(progress.events.iter().any(|event| matches!(
            event,
            TranscriptionProgressEvent::Failure {
                file_index: 1,
                input,
                task: None,
                message,
                ..
            } if input == &PathBuf::from("second.wav")
                && message.contains("at least one output format is required")
        )));
    }

    #[test]
    fn map_diarization_maps_all_assignment_policy_variants() {
        for (input, expected) in [
            (
                AssignmentPolicy::Majority,
                SpeakerAssignmentPolicy::Majority,
            ),
            (
                AssignmentPolicy::NearestStart,
                SpeakerAssignmentPolicy::NearestStart,
            ),
            (
                AssignmentPolicy::StrictContained,
                SpeakerAssignmentPolicy::StrictContained,
            ),
        ] {
            let mapped = map_diarization(&DiarizationConfig {
                enabled: true,
                assignment_policy: input,
                ..DiarizationConfig::default()
            });
            assert_eq!(mapped.assignment_policy, expected);
        }
    }

    #[test]
    fn map_diarization_maps_pyannote_bundle_and_phase_artifacts() {
        let mapped = map_diarization(&DiarizationConfig {
            enabled: true,
            model_id: "pyannote/speaker-diarization-community-1".to_string(),
            model_bundle: Some(PathBuf::from("/models/pyannote-diarization")),
            manifest_file: Some("manifest.json".to_string()),
            segmentation_model_file: Some("segmentation.onnx".to_string()),
            embedding_model_file: Some("embedding.onnx".to_string()),
            plda_transform_file: Some("plda_transform.json".to_string()),
            plda_model_file: Some("plda_model.json".to_string()),
            clustering_config_file: Some("clustering.json".to_string()),
            return_speaker_embeddings: true,
            min_speakers: Some(2),
            max_speakers: Some(2),
            ..DiarizationConfig::default()
        });

        assert_eq!(mapped.model_id, "pyannote/speaker-diarization-community-1");
        assert_eq!(
            mapped.pyannote_model_bundle.as_deref(),
            Some(Path::new("/models/pyannote-diarization"))
        );
        assert_eq!(
            mapped.pyannote_manifest_file.as_deref(),
            Some("manifest.json")
        );
        assert_eq!(
            mapped.pyannote_segmentation_model_file.as_deref(),
            Some("segmentation.onnx")
        );
        assert_eq!(
            mapped.pyannote_embedding_model_file.as_deref(),
            Some("embedding.onnx")
        );
        assert_eq!(
            mapped.pyannote_plda_transform_file.as_deref(),
            Some("plda_transform.json")
        );
        assert_eq!(
            mapped.pyannote_plda_model_file.as_deref(),
            Some("plda_model.json")
        );
        assert_eq!(
            mapped.pyannote_clustering_config_file.as_deref(),
            Some("clustering.json")
        );
        assert!(mapped.return_speaker_embeddings);
        assert_eq!(mapped.min_speakers, Some(2));
        assert_eq!(mapped.max_speakers, Some(2));
    }

    #[cfg(feature = "diarization")]
    #[test]
    fn native_diarization_with_runtime_speaker_library_labels_known_speaker(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let audio = two_speaker_loaded_audio();
        let library = speaker_library_matching_first_span(&audio)?;
        let transcript = timed_transcript(vec![("hello", 0.20, 0.50), ("world", 1.00, 1.40)])?;
        let mut provider = ConfiguredNativeDiarizationProvider {
            speaker_library: RuntimeSpeakerLibraryStatus::Loaded(RuntimeSpeakerLibrary {
                path: PathBuf::from("/project/.native-whisperx/speakers/library.json"),
                profile_count: 1,
                filtered_draft_profiles: 0,
                use_draft_profiles: true,
                library,
            }),
        };

        let response = provider.diarize(
            audio,
            &transcript,
            &DiarizationOptions {
                enabled: true,
                speaker: SpeakerDiarizationOptions {
                    model_id: "native-spectral-speaker-baseline".to_string(),
                    ..SpeakerDiarizationOptions::default()
                },
            },
        )?;

        assert_eq!(response.segments[0].speaker, "known-speaker");
        assert!(response
            .diagnostics
            .contains(&"speakerLibraryStatus=loaded".to_string()));
        assert!(response
            .diagnostics
            .contains(&"speakerLibraryProfiles=1".to_string()));
        Ok(())
    }

    #[cfg(feature = "diarization")]
    #[test]
    fn native_diarization_missing_runtime_speaker_library_keeps_anonymous_labels(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let audio = two_speaker_loaded_audio();
        let transcript = timed_transcript(vec![("hello", 0.20, 0.50), ("world", 1.00, 1.40)])?;
        let mut provider = ConfiguredNativeDiarizationProvider {
            speaker_library: RuntimeSpeakerLibraryStatus::Missing(PathBuf::from(
                "/missing/library.json",
            )),
        };

        let response = provider.diarize(
            audio,
            &transcript,
            &DiarizationOptions {
                enabled: true,
                speaker: SpeakerDiarizationOptions {
                    model_id: "native-spectral-speaker-baseline".to_string(),
                    ..SpeakerDiarizationOptions::default()
                },
            },
        )?;

        assert!(response
            .segments
            .iter()
            .all(|segment| segment.speaker.starts_with("speaker_")));
        assert!(response
            .diagnostics
            .contains(&"speakerLibraryStatus=missing".to_string()));
        Ok(())
    }

    /// Diarizes with a library and without one.
    #[cfg(feature = "diarization")]
    fn diarize_with_and_without_library(
        audio: &LoadedAudio,
        words: Vec<(&str, f64, f64)>,
        library: SpeakerLibrary,
    ) -> std::result::Result<[SpeakerDiarizationResponse; 2], Box<dyn std::error::Error>> {
        let transcript = timed_transcript(words)?;
        let options = DiarizationOptions {
            enabled: true,
            speaker: SpeakerDiarizationOptions {
                model_id: "native-spectral-speaker-baseline".to_string(),
                ..SpeakerDiarizationOptions::default()
            },
        };
        let path = PathBuf::from("library.json");
        let diarize = |speaker_library| {
            ConfiguredNativeDiarizationProvider { speaker_library }.diarize(
                audio.clone(),
                &transcript,
                &options,
            )
        };
        Ok([
            diarize(RuntimeSpeakerLibraryStatus::Loaded(RuntimeSpeakerLibrary {
                path: path.clone(),
                profile_count: library.len(),
                filtered_draft_profiles: 0,
                use_draft_profiles: true,
                library,
            }))?,
            diarize(RuntimeSpeakerLibraryStatus::Missing(path))?,
        ])
    }

    #[cfg(feature = "diarization")]
    #[test]
    fn library_without_a_match_does_not_change_diarization(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let audio = two_speaker_loaded_audio();
        let mut stranger = audio.clone();
        sine_into(&mut stranger.samples, stranger.sample_rate, 0.0, 6_000.0);
        let library = speaker_library_matching_first_span(&stranger)?;

        // Adjacent words, most of them shorter than 0.2 s.
        let [with_library, without_library] = diarize_with_and_without_library(
            &audio,
            vec![
                ("so", 0.20, 0.30),
                ("it", 0.32, 0.40),
                ("is", 0.42, 0.50),
                ("yes", 1.00, 1.12),
                ("indeed", 1.14, 1.40),
            ],
            library,
        )?;

        assert_eq!(without_library.segments.len(), 2);
        assert_eq!(with_library.segments, without_library.segments);
        Ok(())
    }

    #[cfg(feature = "diarization")]
    #[test]
    fn library_from_another_embedding_model_is_skipped(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let [with_library, without_library] = diarize_with_and_without_library(
            &two_speaker_loaded_audio(),
            vec![("hello", 0.20, 0.50), ("world", 1.00, 1.40)],
            other_model_library()?,
        )?;

        assert_eq!(with_library.segments, without_library.segments);
        assert!(with_library.diagnostics.contains(
            &"speakerLibraryIdentification=skipped-embedding-model-mismatch".to_string()
        ));
        Ok(())
    }

    #[cfg(feature = "diarization")]
    #[test]
    fn drafts_are_skipped_for_a_library_from_another_embedding_model(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let audio = two_speaker_loaded_audio();
        let library_path = speaker_library_path(temp.path());
        other_model_library()?.save(&library_path)?;
        let before = fs::read(&library_path)?;

        let response = save_drafts(
            InputSource::Samples {
                samples: audio.samples,
                sample_rate: audio.sample_rate,
                channels: 1,
                source: None,
            },
            None,
            temp.path(),
        )?;

        assert!(response
            .diagnostics
            .contains(&"speakerLibraryDraftProfilesSkipped=embedding-model-mismatch".to_string()));
        assert_eq!(fs::read(&library_path)?, before);
        Ok(())
    }

    #[cfg(all(feature = "diarization", feature = "media-decode"))]
    #[test]
    fn drafts_are_enrolled_from_the_selected_audio_track(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        assert_selected_media_test_runtime();
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("two-spoken-audio-tracks.mkv");
        write_two_spoken_audio_track_media(&input)?;

        for track in [0, 1] {
            let directory = temp.path().join(format!("speakers-{track}"));
            save_drafts(
                InputSource::Path {
                    path: input.clone(),
                },
                Some(SelectedMediaInput::new(track)),
                &directory,
            )?;
            let library = SpeakerLibrary::from_json_str(&fs::read_to_string(
                speaker_library_path(&directory),
            )?)?;
            let enrolled = library.profiles().next().expect("draft").embeddings()[0].clone();

            let audio = LoadedAudio::mono_16khz_from_source(
                &audio_analysis_transcription::TranscriptionSource::Media {
                    path: input.clone(),
                    audio_stream: track,
                },
            )?;
            let expected = audio_analysis_speakers::SpeakerEmbeddingExtractor::embed_speaker(
                &mut SpectralSpeakerEmbedder::default(),
                &SpeakerAudio::mono(&audio.samples[3_200..8_000], audio.sample_rate)?,
            )?;
            assert_eq!(enrolled, expected, "track {track}");
        }
        Ok(())
    }

    /// Saves the draft for one anonymous speaker heard from 0.2 to 0.5 s.
    #[cfg(feature = "diarization")]
    fn save_drafts(
        input: InputSource,
        selected_media: Option<SelectedMediaInput>,
        speaker_directory: &Path,
    ) -> std::result::Result<
        audio_analysis_transcription::TranscriptionPipelineResponse,
        Box<dyn std::error::Error>,
    > {
        let mut response = serde_json::from_value(serde_json::json!({
            "accepted": true,
            "operation": "transcribe",
            "provider": "native",
            "modelId": "fixture",
            "transcript": timed_transcript(vec![("hello", 0.2, 0.5)])?,
            "vadSegments": [],
            "alignment": null,
            "diarization": null,
            "artifacts": [],
            "diagnostics": []
        }))
        .map(
            |mut response: audio_analysis_transcription::TranscriptionPipelineResponse| {
                response.diarization = Some(SpeakerDiarizationResponse {
                    accepted: true,
                    operation: "audio.speakers.diarize".to_string(),
                    model_id: "native-spectral-speaker-baseline".to_string(),
                    runtime: audio_analysis_speakers::AudioRuntime::Heuristic,
                    segments: vec![audio_analysis_speakers::SpeakerSegmentPrediction {
                        speaker: "speaker_0".to_string(),
                        start_seconds: 0.2,
                        end_seconds: 0.5,
                        score: Some(1.0),
                    }],
                    speaker_embeddings: None,
                    diagnostics: Vec::new(),
                });
                response
            },
        )?;
        crate::save_draft_speakers_from_response(
            &mut response,
            &NativeWhisperxConfig {
                input,
                asr: AsrConfig::default(),
                translation: TranslationConfig::default(),
                vad: VadConfig::default(),
                alignment: AlignmentConfig::default(),
                diarization: DiarizationConfig {
                    enabled: true,
                    model_id: "native-spectral-speaker-baseline".to_string(),
                    save_draft_speakers: true,
                    speaker_directory: SpeakerDirectorySelection {
                        explicit_path: Some(speaker_directory.to_path_buf()),
                        ..SpeakerDirectorySelection::default()
                    },
                    ..DiarizationConfig::default()
                },
                output: OutputConfig::default(),
            },
            selected_media,
        )?;
        Ok(response)
    }

    #[cfg(feature = "diarization")]
    fn other_model_library() -> std::result::Result<SpeakerLibrary, Box<dyn std::error::Error>> {
        use audio_analysis_speakers::{
            SpeakerEmbedding, SpeakerEmbeddingModel, SpeakerEmbeddingModelFamily, SpeakerId,
            SpeakerLabel, SpeakerProfile,
        };

        let model = SpeakerEmbeddingModel::new(
            SpeakerEmbeddingModelFamily::Pyannote,
            "pyannote/speaker-diarization-community-1",
            "community-1",
            2,
        )?;
        let mut library = SpeakerLibrary::new();
        library.add_profile(
            SpeakerProfile::new(SpeakerId::new("alice")?, SpeakerLabel::new("Alice")?)
                .with_embedding(SpeakerEmbedding::new(vec![1.0, 0.0], model, 16_000)?)?,
        )?;
        Ok(library)
    }

    #[cfg(feature = "diarization")]
    #[test]
    fn runtime_speaker_library_can_be_disabled_explicitly() {
        let config = NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig {
                enabled: true,
                disable_speaker_library: true,
                speaker_directory: SpeakerDirectorySelection {
                    scope: SpeakerDirectoryScope::Local,
                    explicit_path: Some(PathBuf::from("/ignored")),
                },
                ..DiarizationConfig::default()
            },
            output: OutputConfig::default(),
        };

        assert!(matches!(
            runtime_speaker_library_status(&config).expect("status"),
            RuntimeSpeakerLibraryStatus::Disabled
        ));
    }

    #[cfg(all(feature = "diarization", feature = "whisperx-compat"))]
    #[test]
    fn external_whisperx_ignores_runtime_speaker_library_selection() {
        let config = NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                provider: AsrProvider::ExternalWhisperX,
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig {
                enabled: true,
                speaker_directory: SpeakerDirectorySelection {
                    scope: SpeakerDirectoryScope::Auto,
                    explicit_path: Some(PathBuf::from("/ignored")),
                },
                ..DiarizationConfig::default()
            },
            output: OutputConfig::default(),
        };

        assert!(matches!(
            runtime_speaker_library_status(&config).expect("status"),
            RuntimeSpeakerLibraryStatus::ExternalWhisperX
        ));
        let request = build_transcription_request(&config).expect("external request should build");
        match request.provider {
            TranscriptionProviderSelection::ExternalWhisperX(options) => {
                assert!(!options
                    .extra_args
                    .iter()
                    .any(|arg| arg.contains("speaker-library")
                        || arg.contains("speakerLibrary")
                        || arg.contains("speaker_directory")));
            }
            other => panic!("expected external provider, got {other:?}"),
        }
    }

    #[cfg(feature = "diarization")]
    #[test]
    fn transcription_request_json_does_not_serialize_runtime_speaker_library() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig {
                enabled: true,
                speaker_directory: SpeakerDirectorySelection {
                    scope: SpeakerDirectoryScope::Auto,
                    explicit_path: Some(PathBuf::from("/project/speakers")),
                },
                ..DiarizationConfig::default()
            },
            output: OutputConfig::default(),
        })
        .expect("request should build");

        let json = serde_json::to_string(&request).expect("request JSON");
        assert!(!json.contains("Speaker A"));
        assert!(!json.contains("profiles"));
        assert!(!json.contains("speakerDirectory"));
        assert!(!json.contains("speakerLibrary"));
    }

    #[test]
    fn native_speaker_embeddings_require_pyannote_bundle() {
        let error = validate_native_diarization_support(&DiarizationConfig {
            enabled: true,
            return_speaker_embeddings: true,
            ..DiarizationConfig::default()
        })
        .expect_err("non-pyannote embeddings should be rejected")
        .to_string();

        assert!(error.contains("native speaker embeddings require"));

        let error = validate_native_diarization_support(&DiarizationConfig {
            enabled: true,
            model_id: "pyannote/speaker-diarization-community-1".to_string(),
            return_speaker_embeddings: true,
            ..DiarizationConfig::default()
        })
        .expect_err("pyannote embeddings without a bundle should be rejected")
        .to_string();

        assert!(error.contains("native speaker embeddings require"));
    }

    #[test]
    fn native_diarization_bundle_requires_pyannote_model() {
        let error = validate_native_diarization_support(&DiarizationConfig {
            enabled: true,
            model_bundle: Some(PathBuf::from("/models/pyannote-diarization")),
            ..DiarizationConfig::default()
        })
        .expect_err("bundle without pyannote model should be rejected")
        .to_string();

        assert!(error.contains("modelBundle is only supported for pyannote"));
    }

    #[test]
    fn maps_native_surface_defaults() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("request should build");

        assert!(matches!(request.source, TranscriptionSource::Path { .. }));
        assert!(request.vad.enabled);
        assert!(request.alignment.enabled);
        assert_eq!(request.output.formats, vec!["json"]);
        match request.provider {
            TranscriptionProviderSelection::CandleWhisper(options) => {
                assert_eq!(options.model_id, "openai/whisper-small");
                assert_eq!(
                    options.decode_runtime,
                    CandleWhisperDecodeRuntime::ActiveRowTensorBatch
                );
            }
            other => panic!("expected native provider, got {other:?}"),
        }
    }

    #[test]
    fn maps_native_unbounded_batching_to_active_row_runtime() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                max_batch_size: None,
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("request should build");

        match request.provider {
            TranscriptionProviderSelection::CandleWhisper(options) => {
                assert_eq!(
                    options.decode_runtime,
                    CandleWhisperDecodeRuntime::ActiveRowTensorBatch
                );
            }
            other => panic!("expected native provider, got {other:?}"),
        }
    }

    #[test]
    fn maps_native_single_row_batch_to_kv_cache_runtime() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                max_batch_size: Some(1),
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("request should build");

        match request.provider {
            TranscriptionProviderSelection::CandleWhisper(options) => {
                assert_eq!(
                    options.decode_runtime,
                    CandleWhisperDecodeRuntime::AutoregressiveKvCache
                );
            }
            other => panic!("expected native provider, got {other:?}"),
        }
    }

    #[test]
    fn maps_native_disabled_batching_to_kv_cache_runtime() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                batch_chunks: false,
                max_batch_size: Some(4),
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("request should build");

        match request.provider {
            TranscriptionProviderSelection::CandleWhisper(options) => {
                assert_eq!(
                    options.decode_runtime,
                    CandleWhisperDecodeRuntime::AutoregressiveKvCache
                );
            }
            other => panic!("expected native provider, got {other:?}"),
        }
    }

    #[test]
    fn maps_native_english_only_whisper_alias_to_language_hint() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                model_id: "tiny.en".to_string(),
                language: None,
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("request should build");

        match request.provider {
            TranscriptionProviderSelection::CandleWhisper(options) => {
                assert_eq!(options.language.as_deref(), Some("en"));
            }
            other => panic!("expected native provider, got {other:?}"),
        }
    }

    #[test]
    fn maps_native_multilingual_whisper_model_without_language_hint() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                model_id: "small".to_string(),
                language: None,
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("request should build");

        match request.provider {
            TranscriptionProviderSelection::CandleWhisper(options) => {
                assert_eq!(options.language, None);
            }
            other => panic!("expected native provider, got {other:?}"),
        }
    }

    #[test]
    fn explicit_native_language_overrides_english_only_model_hint() {
        let asr = AsrConfig {
            model_id: "openai/whisper-tiny.en".to_string(),
            language: Some("de".to_string()),
            ..AsrConfig::default()
        };

        assert_eq!(native_language_hint(&asr).as_deref(), Some("de"));
    }

    #[test]
    fn maps_config_to_transcription_request() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                language: Some("en".to_string()),
                whisper_bundle: Some(PathBuf::from("models/whisper")),
                device: DevicePreference::Cpu,
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig {
                enabled: true,
                model_id: "facebook/wav2vec2-base-960h".to_string(),
                model_bundle: Some(PathBuf::from("models/wav2vec2")),
                model_dir: Some(PathBuf::from("models/cache")),
                model_cache_only: true,
                interpolate_method: AlignmentInterpolationMethod::Linear,
                return_char_alignments: true,
            },
            diarization: DiarizationConfig::default(),
            output: OutputConfig {
                formats: vec![OutputFormat::Json, OutputFormat::Srt],
                ..OutputConfig::default()
            },
        })
        .expect("request should build");

        assert!(matches!(request.source, TranscriptionSource::Path { .. }));
        assert!(request.alignment.enabled);
        assert_eq!(
            request.alignment.model_dir,
            Some(PathBuf::from("models/cache"))
        );
        assert!(request.alignment.model_cache_only);
        assert_eq!(
            request.alignment.interpolate_method,
            UpstreamAlignmentInterpolationMethod::Linear
        );
        assert_eq!(request.alignment.device, NativeDevicePreference::Cpu);
        assert!(request.alignment.return_char_alignments);
        assert_eq!(request.output.formats, vec!["json", "srt"]);
        match request.provider {
            TranscriptionProviderSelection::CandleWhisper(options) => {
                assert_eq!(options.language.as_deref(), Some("en"));
                assert_eq!(options.device, NativeDevicePreference::Cpu);
                assert_eq!(options.model_bundle, Some(PathBuf::from("models/whisper")));
            }
            other => panic!("expected native provider, got {other:?}"),
        }
    }

    #[test]
    fn maps_native_asr_cuda_device_to_alignment_options() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                device: DevicePreference::Cuda,
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig {
                enabled: true,
                ..AlignmentConfig::default()
            },
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("request should build");

        assert_eq!(request.alignment.device, NativeDevicePreference::Cuda);
    }

    #[test]
    fn maps_native_asr_metal_device_to_asr_and_alignment_options() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                device: DevicePreference::Metal,
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig {
                enabled: true,
                ..AlignmentConfig::default()
            },
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("request should build");

        assert_eq!(request.alignment.device, NativeDevicePreference::Metal);
        match request.provider {
            TranscriptionProviderSelection::CandleWhisper(options) => {
                assert_eq!(options.device, NativeDevicePreference::Metal);
            }
            other => panic!("expected native provider, got {other:?}"),
        }
    }

    #[test]
    fn device_preference_accepts_metal_in_json_config() {
        let asr: AsrConfig =
            serde_json::from_value(serde_json::json!({ "device": "metal" })).unwrap();
        assert_eq!(asr.device, DevicePreference::Metal);
        assert_eq!(
            serde_json::to_value(DevicePreference::Metal).unwrap(),
            serde_json::json!("metal")
        );
    }

    #[test]
    fn maps_native_asr_model_cache_options() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                model_dir: Some(PathBuf::from("models")),
                model_cache_only: true,
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("request should build");

        match request.provider {
            TranscriptionProviderSelection::CandleWhisper(options) => {
                assert_eq!(options.model_dir, Some(PathBuf::from("models")));
                assert!(options.model_cache_only);
            }
            other => panic!("expected native provider, got {other:?}"),
        }
    }

    #[test]
    fn accepts_native_decode_controls_that_match_greedy_defaults() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                decode: WhisperxDecodeConfig {
                    temperature: vec![0.0],
                    condition_on_previous_text: Some(false),
                    ..WhisperxDecodeConfig::default()
                },
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("greedy native decode defaults should build");

        match request.provider {
            TranscriptionProviderSelection::CandleWhisper(_) => {}
            other => panic!("expected native provider, got {other:?}"),
        }
    }

    #[test]
    fn maps_native_compute_type_values_to_provider_options() {
        for (value, expected) in [
            (None, CandleWhisperComputeType::Automatic),
            (Some("auto"), CandleWhisperComputeType::Automatic),
            (Some("float16"), CandleWhisperComputeType::Fp16),
            (Some("fp16"), CandleWhisperComputeType::Fp16),
            (Some("float32"), CandleWhisperComputeType::Fp32),
            (Some("fp32"), CandleWhisperComputeType::Fp32),
        ] {
            let request = build_transcription_request(&NativeWhisperxConfig {
                input: InputSource::Path {
                    path: PathBuf::from("sample.wav"),
                },
                asr: AsrConfig {
                    compute_type: value.map(str::to_string),
                    ..AsrConfig::default()
                },
                translation: TranslationConfig::default(),
                vad: VadConfig::default(),
                alignment: AlignmentConfig::default(),
                diarization: DiarizationConfig::default(),
                output: OutputConfig::default(),
            })
            .expect("supported native compute type should build");

            match request.provider {
                TranscriptionProviderSelection::CandleWhisper(options) => {
                    assert_eq!(options.compute_type, expected);
                }
                other => panic!("expected native provider, got {other:?}"),
            }
        }
    }

    #[test]
    fn maps_explicit_cpu_int8_bundle_to_native_provider() {
        let bundle = q8_bundle_without(&[]);
        let request = build_transcription_request(&q8_config(Some(bundle.path())))
            .expect("explicit CPU Q8 bundle should build");

        match request.provider {
            TranscriptionProviderSelection::CandleWhisper(options) => {
                assert_eq!(options.device, NativeDevicePreference::Cpu);
                assert_eq!(options.compute_type, CandleWhisperComputeType::Int8);
                assert_eq!(options.model_bundle.as_deref(), Some(bundle.path()));
            }
            other => panic!("expected native provider, got {other:?}"),
        }
    }

    #[test]
    fn rejects_native_int8_auto_and_gpu_devices() {
        let bundle = q8_bundle_without(&[]);
        for (device, expected) in [
            (DevicePreference::Auto, "--device auto is not supported"),
            (DevicePreference::Cuda, "--device cuda is not supported"),
            (DevicePreference::Metal, "--device metal is not supported"),
        ] {
            let mut config = q8_config(Some(bundle.path()));
            config.asr.device = device;

            let message = build_transcription_request(&config)
                .expect_err("Q8 should require explicit CPU")
                .to_string();

            assert!(message.contains("--device cpu is required"));
            assert!(message.contains(expected));
        }
    }

    #[test]
    fn native_int8_requires_explicit_complete_regular_file_bundle() {
        let message = build_transcription_request(&q8_config(None))
            .expect_err("Q8 should require an explicit bundle")
            .to_string();
        assert!(message.contains("--whisper-bundle is required"));
        for name in CandleWhisperComputeType::Int8.required_bundle_files() {
            assert!(message.contains(name), "missing required filename {name}");
        }

        let missing = ["generation_config.json", "preprocessor_config.json"];
        let bundle = q8_bundle_without(&missing);
        fs::remove_file(bundle.path().join("tokenizer.json")).expect("remove tokenizer file");
        fs::create_dir(bundle.path().join("tokenizer.json")).expect("create non-file tokenizer");

        let message = build_transcription_request(&q8_config(Some(bundle.path())))
            .expect_err("Q8 should reject partial and non-file bundle members")
            .to_string();
        for name in [
            "generation_config.json",
            "tokenizer.json",
            "preprocessor_config.json",
        ] {
            assert!(message.contains(name), "missing required filename {name}");
        }
        assert!(message.contains(
            "missing required regular files: generation_config.json, tokenizer.json, preprocessor_config.json"
        ));
        assert!(!message.contains("model.q8_0.gguf"));
    }

    #[test]
    fn native_int8_aggregates_alignment_translation_and_diarization_errors() {
        let bundle = q8_bundle_without(&[]);
        let mut config = q8_config(Some(bundle.path()));
        config.alignment.enabled = true;
        config.asr.task = TranscriptionTask::Translate;
        config.translation = TranslationConfig {
            enabled: true,
            model_id: Some("Helsinki-NLP/opus-mt-de-en".to_string()),
            ..TranslationConfig::default()
        };
        config.diarization.enabled = true;

        let message = build_transcription_request(&config)
            .expect_err("Q8 should reject incompatible workflow phases together")
            .to_string();

        assert!(message.contains("alignment must be disabled with --no-align"));
        assert!(message.contains("--task transcribe is required"));
        assert!(message.contains("post-ASR translation must be disabled"));
        assert!(message.contains("diarization must be disabled"));
    }

    #[test]
    fn rejects_native_quantized_compute_type_aliases_with_native_guidance() {
        for compute_type in ["int8_float16", "float16_int8"] {
            let error = build_transcription_request(&NativeWhisperxConfig {
                input: InputSource::Path {
                    path: PathBuf::from("sample.wav"),
                },
                asr: AsrConfig {
                    compute_type: Some(compute_type.to_string()),
                    ..AsrConfig::default()
                },
                translation: TranslationConfig::default(),
                vad: VadConfig::default(),
                alignment: AlignmentConfig::default(),
                diarization: DiarizationConfig::default(),
                output: OutputConfig::default(),
            })
            .expect_err("native quantized compute type alias should be rejected");

            let message = error.to_string();
            assert!(message.contains(&format!("quantized alias --compute_type `{compute_type}`")));
            assert!(message.contains("exact --compute-type int8"));
            assert!(!message.contains("--provider external-whisperx"));
        }
    }

    #[test]
    fn rejects_native_unknown_compute_type_with_supported_values() {
        let error = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                compute_type: Some("bf16".to_string()),
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect_err("unknown native compute type should be rejected");

        let message = error.to_string();
        assert!(message.contains("auto, float16/fp16, float32/fp32, or exact int8"));
        assert!(message.contains("`bf16`"));
        assert!(!message.contains("--provider external-whisperx"));
    }

    #[test]
    fn rejects_only_native_decode_controls_without_native_semantics() {
        let error = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                device_index: Some("0".to_string()),
                decode: WhisperxDecodeConfig {
                    suppress_tokens: Some("-1".to_string()),
                    suppress_numerals: true,
                    initial_prompt: Some("domain prompt".to_string()),
                    hotwords: Some("proper nouns".to_string()),
                    condition_on_previous_text: Some(true),
                    fp16: Some(false),
                    compression_ratio_threshold: Some(2.4),
                    logprob_threshold: Some(-1.0),
                    no_speech_threshold: Some(0.6),
                    threads: Some(4),
                    ..WhisperxDecodeConfig::default()
                },
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect_err("native unsupported controls should be rejected");

        let message = error.to_string();
        for expected in ["--hotwords", "--fp16"] {
            assert!(
                message.contains(expected),
                "error should mention `{expected}`: {message}"
            );
        }
    }

    #[cfg(feature = "pyannote-vad")]
    #[test]
    fn rejects_native_pyannote_vad_without_model_bundle() {
        let error = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig {
                method: VadMethod::Pyannote,
                ..VadConfig::default()
            },
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect_err("native pyannote VAD should be rejected");

        assert!(matches!(error, NativeWhisperxError::InvalidConfig(_)));
        assert!(error.to_string().contains("--vad-model-bundle"));
    }

    #[cfg(not(feature = "pyannote-vad"))]
    #[test]
    fn rejects_native_pyannote_vad_without_feature() {
        let error = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig {
                method: VadMethod::Pyannote,
                ..VadConfig::default()
            },
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect_err("native pyannote VAD should require a feature");

        assert!(matches!(error, NativeWhisperxError::InvalidConfig(_)));
        assert!(error.to_string().contains("pyannote-vad feature"));
    }

    #[cfg(feature = "pyannote-vad")]
    #[test]
    fn accepts_native_pyannote_vad_with_local_onnx_bundle() {
        let temp = tempfile::tempdir().expect("tempdir");
        let model = temp.path().join("pyannote_vad.onnx");
        fs::write(&model, b"fixture").expect("model file");

        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig {
                method: VadMethod::Pyannote,
                model_bundle: Some(temp.path().to_path_buf()),
                model_file: Some("pyannote_vad.onnx".to_string()),
                ..VadConfig::default()
            },
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("native pyannote VAD should accept an explicit local ONNX bundle");

        assert!(request.vad.enabled);
        assert_eq!(request.vad.detection.rms_threshold, 0.01);
    }

    #[cfg(not(feature = "silero-vad"))]
    #[test]
    fn rejects_native_silero_without_feature() {
        let error = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig {
                method: VadMethod::Silero,
                ..VadConfig::default()
            },
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect_err("native silero VAD should be rejected");

        assert!(matches!(error, NativeWhisperxError::InvalidConfig(_)));
        assert!(error.to_string().contains("silero-vad feature"));
    }

    #[cfg(feature = "silero-vad")]
    #[test]
    fn silero_requires_model_bundle_with_feature() {
        let error = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig {
                method: VadMethod::Silero,
                ..VadConfig::default()
            },
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect_err("native silero VAD should require a model bundle");

        assert!(matches!(error, NativeWhisperxError::InvalidConfig(_)));
        assert!(error.to_string().contains("--vad-model-bundle"));
    }

    #[cfg(feature = "silero-vad")]
    #[test]
    fn maps_native_silero_vad_config_to_request_options() {
        let temp = tempfile::tempdir().expect("tempdir");
        let model = temp.path().join("silero_vad.onnx");
        fs::write(&model, b"fixture").expect("model file");

        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig {
                method: VadMethod::Silero,
                onset: Some(0.42),
                chunk_size: Some(12.5),
                model_bundle: Some(temp.path().to_path_buf()),
                ..VadConfig::default()
            },
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("native Silero VAD config should build with an explicit local bundle");

        assert!(request.vad.enabled);
        assert_eq!(request.vad.detection.rms_threshold, 0.42);
        assert_eq!(request.vad.detection.max_chunk_seconds, Some(12.5));
    }

    #[cfg(feature = "silero-vad")]
    #[test]
    fn resolves_silero_direct_onnx_path() {
        let temp = tempfile::tempdir().expect("tempdir");
        let model = temp.path().join("silero.onnx");
        fs::write(&model, b"fixture").expect("model file");
        let vad = VadConfig {
            model_bundle: Some(model.clone()),
            ..VadConfig::default()
        };

        assert_eq!(resolve_silero_model_path(&vad).expect("path"), model);
    }

    #[cfg(feature = "silero-vad")]
    #[test]
    fn resolves_silero_bundle_directory() {
        let temp = tempfile::tempdir().expect("tempdir");
        let model = temp.path().join("silero_vad.onnx");
        fs::write(&model, b"fixture").expect("model file");
        let vad = VadConfig {
            model_bundle: Some(temp.path().to_path_buf()),
            ..VadConfig::default()
        };

        assert_eq!(resolve_silero_model_path(&vad).expect("path"), model);
    }

    #[cfg(feature = "silero-vad")]
    #[test]
    fn resolves_silero_custom_model_file() {
        let temp = tempfile::tempdir().expect("tempdir");
        let model = temp.path().join("model.onnx");
        fs::write(&model, b"fixture").expect("model file");
        let vad = VadConfig {
            model_bundle: Some(temp.path().to_path_buf()),
            model_file: Some("model.onnx".to_string()),
            ..VadConfig::default()
        };

        assert_eq!(resolve_silero_model_path(&vad).expect("path"), model);
    }

    #[cfg(feature = "silero-vad")]
    #[test]
    fn rejects_invalid_silero_onset_before_model_resolution() {
        let error = validate_native_silero_config(&VadConfig {
            method: VadMethod::Silero,
            onset: Some(0.0),
            ..VadConfig::default()
        })
        .expect_err("invalid onset should fail");

        assert!(error.to_string().contains("vad_onset"));
    }

    #[cfg(feature = "silero-vad")]
    #[test]
    fn rejects_invalid_silero_chunk_size_before_model_resolution() {
        let error = validate_native_silero_config(&VadConfig {
            method: VadMethod::Silero,
            chunk_size: Some(0.0),
            ..VadConfig::default()
        })
        .expect_err("invalid chunk size should fail");

        assert!(error.to_string().contains("chunk_size"));
    }

    #[test]
    fn rejects_native_translate_with_alignment() {
        let error = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                task: TranscriptionTask::Translate,
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect_err("native translate should be rejected");

        assert!(matches!(error, NativeWhisperxError::InvalidConfig(_)));
        assert!(error.to_string().contains(
            "native --task translate requires --translation-model or --translation-bundle"
        ));
    }

    #[test]
    fn rejects_native_translate_without_alignment() {
        let error = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                task: TranscriptionTask::Translate,
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig {
                enabled: false,
                ..AlignmentConfig::default()
            },
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect_err("native translate should require a translation model");

        assert!(matches!(error, NativeWhisperxError::InvalidConfig(_)));
        assert!(error.to_string().contains(
            "native --task translate requires --translation-model or --translation-bundle"
        ));
    }

    #[test]
    fn maps_native_translate_with_translation_model_to_post_asr_transcribe_request() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                task: TranscriptionTask::Translate,
                language: Some("de".to_string()),
                ..AsrConfig::default()
            },
            translation: TranslationConfig {
                enabled: true,
                model_id: Some("Helsinki-NLP/opus-mt-de-en".to_string()),
                target_language: Some("en".to_string()),
                ..TranslationConfig::default()
            },
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("native post-ASR translation should build with alignment");

        assert!(request.alignment.enabled);
        match request.provider {
            TranscriptionProviderSelection::CandleWhisper(options) => {
                assert_eq!(options.language.as_deref(), Some("de"));
                assert_eq!(options.task, UpstreamTranscriptionTask::Transcribe);
            }
            other => panic!("expected native provider, got {other:?}"),
        }
    }

    #[test]
    fn translates_segments_with_configured_languages_and_max_tokens() {
        #[derive(Default)]
        struct FakeTranslator {
            seen: Vec<TranslationRunOptions>,
        }

        impl SegmentTranslator for FakeTranslator {
            fn model_id(&self) -> &str {
                "Helsinki-NLP/opus-mt-de-en"
            }

            fn model_source(&self) -> &'static str {
                "hugging-face-cache"
            }

            fn translate_segment(
                &mut self,
                text: &str,
                options: &TranslationRunOptions,
            ) -> Result<String, NativeWhisperxError> {
                self.seen.push(options.clone());
                Ok(format!("{text} translated"))
            }
        }

        let config = NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                task: TranscriptionTask::Translate,
                language: Some("de".to_string()),
                ..AsrConfig::default()
            },
            translation: TranslationConfig {
                enabled: true,
                model_id: Some("Helsinki-NLP/opus-mt-de-en".to_string()),
                source_language: Some("de".to_string()),
                target_language: Some("en".to_string()),
                max_new_tokens: 7,
                ..TranslationConfig::default()
            },
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        };
        let mut segment = media_core::TranscriptSegmentContract::new(0, "Guten Tag");
        segment
            .push_word(
                media_core::TranscriptWordContract::new("Guten")
                    .with_time_range(Some(0.0), Some(0.2))
                    .expect("valid word timing"),
            )
            .expect("word should fit segment");
        let mut response = TranscriptionPipelineResponse {
            accepted: true,
            operation: "transcribe".to_string(),
            provider: "native".to_string(),
            model_id: "small".to_string(),
            transcript: TranscriptionContract::new(vec![segment]),
            vad_segments: Vec::new(),
            alignment: None,
            diarization: None,
            artifacts: Vec::new(),
            diagnostics: Vec::new(),
        };
        let original_source = response.transcript.clone();
        let mut translator = FakeTranslator::default();

        translate_response_segments(&mut response, &config, &mut translator)
            .expect("translation should update transcript");

        assert_eq!(
            translation_source_transcription(&response.transcript).unwrap(),
            Some(original_source)
        );
        let provenance: serde_json::Value = serde_json::from_str(
            &response.transcript.attributes["nativeWhisperx.translation.provenance"],
        )
        .unwrap();
        assert_eq!(provenance["modelId"], "Helsinki-NLP/opus-mt-de-en");
        assert_eq!(provenance["sourceLanguage"], "de");
        assert_eq!(provenance["targetLanguage"], "en");
        assert_eq!(response.transcript.language.as_deref(), Some("en"));
        assert_eq!(
            response.transcript.text.as_deref(),
            Some("Guten Tag translated")
        );
        assert_eq!(response.transcript.segments[0].text, "Guten Tag translated");
        assert_eq!(
            response.transcript.segments[0].language.as_deref(),
            Some("en")
        );
        assert!(response.transcript.segments[0].words().is_empty());
        assert_eq!(
            translator.seen,
            vec![TranslationRunOptions {
                source_language: Some("de".to_string()),
                target_language: "en".to_string(),
                max_new_tokens: 7,
            }]
        );
        assert!(response
            .diagnostics
            .contains(&"translationModelSource=hugging-face-cache".to_string()));
        assert!(response
            .diagnostics
            .contains(&"translationMaxNewTokens=7".to_string()));
    }

    #[cfg(feature = "translation")]
    #[test]
    fn translation_cache_only_resolves_fake_hugging_face_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let snapshot = temp
            .path()
            .join("models--Helsinki-NLP--opus-mt-de-en/snapshots/abc123");
        fs::create_dir_all(&snapshot).unwrap();
        for file in REQUIRED_TRANSLATION_FILES {
            fs::write(snapshot.join(file), "{}").unwrap();
        }
        fs::write(snapshot.join("model.safetensors"), "").unwrap();

        let resolved = resolve_translation_bundle(&TranslationConfig {
            enabled: true,
            model_id: Some("Helsinki-NLP/opus-mt-de-en".to_string()),
            model_dir: Some(temp.path().to_path_buf()),
            model_cache_only: true,
            ..TranslationConfig::default()
        })
        .expect("cache snapshot should resolve");

        assert_eq!(resolved.root, snapshot);
        assert_eq!(resolved.source, "hugging-face-cache");
        assert_eq!(resolved.weight_format, TranslationWeightFormat::Safetensors);
    }

    #[cfg(feature = "whisperx-compat")]
    #[test]
    fn maps_external_whisperx_all_surface_args() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                provider: AsrProvider::ExternalWhisperX,
                task: TranscriptionTask::Translate,
                model_id: "small".to_string(),
                language: Some("en".to_string()),
                device: DevicePreference::Cuda,
                device_index: Some("0".to_string()),
                compute_type: Some("int8".to_string()),
                max_batch_size: Some(8),
                decode: WhisperxDecodeConfig {
                    temperature: vec![0.0, 0.2],
                    best_of: Some(3),
                    beam_size: Some(5),
                    patience: Some(1.2),
                    length_penalty: Some(1.1),
                    suppress_tokens: Some("-1".to_string()),
                    suppress_numerals: true,
                    initial_prompt: Some("domain prompt".to_string()),
                    hotwords: Some("proper nouns".to_string()),
                    condition_on_previous_text: Some(false),
                    fp16: Some(false),
                    compression_ratio_threshold: Some(2.4),
                    logprob_threshold: Some(-1.0),
                    no_speech_threshold: Some(0.6),
                    threads: Some(4),
                },
                external_whisperx: WhisperxOracleConfig {
                    model: "small".to_string(),
                    align_model: Some("external-align".to_string()),
                    ..WhisperxOracleConfig::default()
                },
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig {
                method: VadMethod::Silero,
                onset: Some(0.5),
                offset: Some(0.363),
                chunk_size: Some(20.0),
                ..VadConfig::default()
            },
            alignment: AlignmentConfig {
                enabled: false,
                model_id: "fallback-align".to_string(),
                model_dir: Some(PathBuf::from("model-cache")),
                model_cache_only: true,
                return_char_alignments: true,
                ..AlignmentConfig::default()
            },
            diarization: DiarizationConfig {
                enabled: true,
                model_id: "pyannote/speaker-diarization-community-1".to_string(),
                hf_token: Some("token".to_string()),
                return_speaker_embeddings: true,
                min_speakers: Some(1),
                max_speakers: Some(2),
                ..DiarizationConfig::default()
            },
            output: OutputConfig {
                formats: vec![OutputFormat::All],
                subtitles: SubtitleConfig {
                    max_line_width: Some(42),
                    max_line_count: Some(2),
                    highlight_words: true,
                    segment_resolution: SegmentResolution::Chunk,
                },
                ..OutputConfig::default()
            },
        })
        .expect("request should build");

        assert_eq!(
            request.output.formats,
            vec!["txt", "vtt", "srt", "tsv", "aud", "json"]
        );
        match request.provider {
            TranscriptionProviderSelection::ExternalWhisperX(options) => {
                assert_eq!(options.model, "small");
                assert_eq!(options.task, UpstreamTranscriptionTask::Translate);
                assert_eq!(options.language.as_deref(), Some("en"));
                assert_eq!(options.device, WhisperXDevice::Cuda);
                assert_eq!(options.compute_type.as_deref(), Some("int8"));
                assert_eq!(options.batch_size, Some(8));
                assert!(options.no_align);
                assert_eq!(options.align_model.as_deref(), Some("external-align"));
                assert_eq!(options.model_dir, Some(PathBuf::from("model-cache")));
                assert!(!options.model_cache_only);
                assert!(options.return_char_alignments);
                assert!(!options.diarize);
                assert!(contains_pair(
                    &options.extra_args,
                    "--model_cache_only",
                    "True"
                ));
                assert!(contains_pair(&options.extra_args, "--device_index", "0"));
                assert!(contains_pair(&options.extra_args, "--vad_method", "silero"));
                assert!(contains_pair(&options.extra_args, "--vad_onset", "0.5"));
                assert!(contains_pair(&options.extra_args, "--vad_offset", "0.363"));
                assert!(contains_pair(&options.extra_args, "--chunk_size", "20"));
                assert!(contains_pair(&options.extra_args, "--temperature", "0,0.2"));
                assert!(contains_pair(&options.extra_args, "--best_of", "3"));
                assert!(contains_pair(&options.extra_args, "--beam_size", "5"));
                assert!(contains_pair(&options.extra_args, "--patience", "1.2"));
                assert!(contains_pair(
                    &options.extra_args,
                    "--length_penalty",
                    "1.1"
                ));
                assert!(contains_pair(
                    &options.extra_args,
                    "--suppress_tokens",
                    "-1"
                ));
                assert!(options
                    .extra_args
                    .contains(&"--suppress_numerals".to_string()));
                assert!(contains_pair(
                    &options.extra_args,
                    "--initial_prompt",
                    "domain prompt"
                ));
                assert!(contains_pair(
                    &options.extra_args,
                    "--hotwords",
                    "proper nouns"
                ));
                assert!(contains_pair(
                    &options.extra_args,
                    "--condition_on_previous_text",
                    "false"
                ));
                assert!(contains_pair(&options.extra_args, "--fp16", "false"));
                assert!(contains_pair(
                    &options.extra_args,
                    "--compression_ratio_threshold",
                    "2.4"
                ));
                assert!(contains_pair(
                    &options.extra_args,
                    "--logprob_threshold",
                    "-1"
                ));
                assert!(contains_pair(
                    &options.extra_args,
                    "--no_speech_threshold",
                    "0.6"
                ));
                assert!(contains_pair(&options.extra_args, "--threads", "4"));
                assert!(options.extra_args.contains(&"--diarize".to_string()));
                assert!(contains_pair(
                    &options.extra_args,
                    "--diarize_model",
                    "pyannote/speaker-diarization-community-1"
                ));
                assert!(contains_pair(&options.extra_args, "--hf_token", "token"));
                assert!(options
                    .extra_args
                    .contains(&"--speaker_embeddings".to_string()));
                assert!(contains_pair(&options.extra_args, "--max_line_width", "42"));
                assert!(contains_pair(&options.extra_args, "--max_line_count", "2"));
                assert!(contains_pair(
                    &options.extra_args,
                    "--highlight_words",
                    "True"
                ));
                assert!(contains_pair(
                    &options.extra_args,
                    "--segment_resolution",
                    "chunk"
                ));
            }
            other => panic!("expected external provider, got {other:?}"),
        }
    }

    #[cfg(feature = "whisperx-compat")]
    #[test]
    fn maps_external_silero_still_delegated() {
        let request = build_transcription_request(&NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                provider: AsrProvider::ExternalWhisperX,
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig {
                method: VadMethod::Silero,
                model_bundle: Some(PathBuf::from("native-only/silero_vad.onnx")),
                model_file: Some("ignored.onnx".to_string()),
                ..VadConfig::default()
            },
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        })
        .expect("external silero should build");

        match request.provider {
            TranscriptionProviderSelection::ExternalWhisperX(options) => {
                assert!(contains_pair(&options.extra_args, "--vad_method", "silero"));
                assert!(!options
                    .extra_args
                    .iter()
                    .any(|arg| arg.contains("vad_model")));
            }
            other => panic!("expected external provider, got {other:?}"),
        }
    }

    #[test]
    fn imports_whisperx_fixture() {
        let transcript = import_whisperx_json(WHISPERX_SAMPLE).expect("fixture should import");
        assert_eq!(transcript.language.as_deref(), Some("en"));
        assert_eq!(transcript.segments.len(), 2);
        assert_eq!(transcript.text_or_joined(), "hello world second speaker");
    }

    #[test]
    fn correct_speaker_persists_confirmed_profile_and_writes_corrected_output() {
        let temp = tempfile::tempdir().expect("tempdir");
        let speaker_directory = temp.path().join("speakers");
        let output_dir = temp.path().join("out");

        let report = correct_speaker(SpeakerCorrectionRequest {
            transcript: correction_transcript(),
            audio: InputSource::Samples {
                samples: correction_samples(),
                sample_rate: 16_000,
                channels: 1,
                source: Some("sample.wav".to_string()),
            },
            from_speaker: "speaker_0".to_string(),
            to_label: "Alice".to_string(),
            speaker_id: Some("alice".to_string()),
            ranges: Vec::new(),
            speaker_directory: SpeakerDirectorySelection {
                scope: SpeakerDirectoryScope::Auto,
                explicit_path: Some(speaker_directory.clone()),
            },
            output: OutputConfig {
                output_dir: Some(output_dir.clone()),
                basename: Some("sample.corrected".to_string()),
                formats: vec![OutputFormat::Json],
                ..OutputConfig::default()
            },
        })
        .expect("correction should succeed");

        assert_eq!(report.profile_id, "alice");
        assert_eq!(report.label, "Alice");
        assert_eq!(report.corrected_from, "speaker_0");
        assert!(!report.updated_existing_profile);
        assert!(report.enrolled_seconds > 0.9);
        assert_eq!(
            report.transcript.segments[0].speaker.as_deref(),
            Some("Alice")
        );
        assert_eq!(
            report.transcript.segments[1].speaker.as_deref(),
            Some("speaker_1")
        );
        assert!(speaker_library_path(&speaker_directory).is_file());
        let library =
            fs::read_to_string(speaker_library_path(&speaker_directory)).expect("library");
        assert!(library.contains(r#""id": "alice""#));
        assert!(library.contains(r#""status": "confirmed""#));
        let corrected = output_dir.join("sample.corrected.json");
        assert!(corrected.is_file());
        assert!(fs::read_to_string(corrected)
            .expect("corrected")
            .contains("Alice"));
    }

    #[test]
    fn correct_speaker_range_limits_relabeling() {
        let temp = tempfile::tempdir().expect("tempdir");
        let speaker_directory = temp.path().join("speakers");
        let mut transcript = correction_transcript();
        transcript.segments[1].speaker = Some("speaker_0".to_string());

        let report = correct_speaker(SpeakerCorrectionRequest {
            transcript,
            audio: InputSource::Samples {
                samples: correction_samples(),
                sample_rate: 16_000,
                channels: 1,
                source: Some("sample.wav".to_string()),
            },
            from_speaker: "speaker_0".to_string(),
            to_label: "Alice".to_string(),
            speaker_id: Some("alice".to_string()),
            ranges: vec![SpeakerCorrectionRange {
                start_seconds: 0.0,
                end_seconds: 1.0,
            }],
            speaker_directory: SpeakerDirectorySelection {
                scope: SpeakerDirectoryScope::Auto,
                explicit_path: Some(speaker_directory),
            },
            output: OutputConfig::default(),
        })
        .expect("correction should succeed");

        assert_eq!(
            report.transcript.segments[0].speaker.as_deref(),
            Some("Alice")
        );
        assert_eq!(
            report.transcript.segments[1].speaker.as_deref(),
            Some("speaker_0")
        );
    }

    #[test]
    fn correct_speaker_rejects_empty_selected_audio() {
        let temp = tempfile::tempdir().expect("tempdir");
        let error = correct_speaker(SpeakerCorrectionRequest {
            transcript: correction_transcript(),
            audio: InputSource::Samples {
                samples: correction_samples(),
                sample_rate: 16_000,
                channels: 1,
                source: Some("sample.wav".to_string()),
            },
            from_speaker: "missing".to_string(),
            to_label: "Alice".to_string(),
            speaker_id: Some("alice".to_string()),
            ranges: Vec::new(),
            speaker_directory: SpeakerDirectorySelection {
                scope: SpeakerDirectoryScope::Auto,
                explicit_path: Some(temp.path().join("speakers")),
            },
            output: OutputConfig::default(),
        })
        .expect_err("missing source speaker should fail");

        assert!(error
            .to_string()
            .contains("found no timed transcript segments"));
    }

    fn correction_transcript() -> TranscriptionContract {
        let mut first = media_core::TranscriptSegmentContract::new(0, "hello")
            .with_time_range(Some(0.0), Some(1.0))
            .expect("valid first segment timing");
        first.speaker = Some("speaker_0".to_string());
        let mut word = media_core::TranscriptWordContract::new("hello")
            .with_time_range(Some(0.1), Some(0.9))
            .expect("valid word timing")
            .with_confidence(Some(0.9))
            .expect("valid word confidence");
        word.speaker = Some("speaker_0".to_string());
        first.push_word(word).expect("word should fit segment");
        let mut second = media_core::TranscriptSegmentContract::new(1, "world")
            .with_time_range(Some(1.0), Some(2.0))
            .expect("valid second segment timing");
        second.speaker = Some("speaker_1".to_string());
        TranscriptionContract::new(vec![first, second])
    }

    fn correction_samples() -> Vec<f32> {
        let sample_rate = 16_000;
        let mut samples = vec![0.0_f32; sample_rate as usize * 2];
        sine_into(
            &mut samples[0..sample_rate as usize],
            sample_rate,
            0.0,
            220.0,
        );
        sine_into(
            &mut samples[sample_rate as usize..sample_rate as usize * 2],
            sample_rate,
            1.0,
            440.0,
        );
        samples
    }

    #[cfg(feature = "diarization")]
    fn two_speaker_loaded_audio() -> LoadedAudio {
        let sample_rate = 16_000;
        let mut samples = vec![0.0_f32; sample_rate as usize * 2];
        let first_start = (0.20 * sample_rate as f32) as usize;
        let first_end = (0.50 * sample_rate as f32) as usize;
        let second_start = (1.00 * sample_rate as f32) as usize;
        let second_end = (1.40 * sample_rate as f32) as usize;
        sine_into(
            &mut samples[first_start..first_end],
            sample_rate,
            0.20,
            220.0,
        );
        sine_into(
            &mut samples[second_start..second_end],
            sample_rate,
            1.00,
            1_200.0,
        );
        LoadedAudio {
            samples,
            sample_rate,
            channels: 1,
            source: Some("synthetic-two-speaker".to_string()),
        }
    }

    fn sine_into(samples: &mut [f32], sample_rate: u32, start_seconds: f32, freq_hz: f32) {
        for (offset, sample) in samples.iter_mut().enumerate() {
            let t = start_seconds + offset as f32 / sample_rate as f32;
            *sample = (2.0 * std::f32::consts::PI * freq_hz * t).sin() * 0.5;
        }
    }

    #[cfg(feature = "diarization")]
    fn speaker_library_matching_first_span(
        audio: &LoadedAudio,
    ) -> std::result::Result<SpeakerLibrary, Box<dyn std::error::Error>> {
        use audio_analysis_speakers::{
            SpeakerEmbeddingExtractor, SpeakerId, SpeakerLabel, SpeakerProfile,
        };

        let start = (0.20 * audio.sample_rate as f32) as usize;
        let end = (0.50 * audio.sample_rate as f32) as usize;
        let speaker_audio = SpeakerAudio::mono(&audio.samples[start..end], audio.sample_rate)?;
        let mut embedder = SpectralSpeakerEmbedder::default();
        let embedding = embedder.embed_speaker(&speaker_audio)?;
        let mut library = SpeakerLibrary::new();
        library.add_profile(
            SpeakerProfile::new(
                SpeakerId::new("known-speaker")?,
                SpeakerLabel::new("Known Speaker")?,
            )
            .with_embedding(embedding)?,
        )?;
        Ok(library)
    }

    #[cfg(feature = "diarization")]
    fn timed_transcript(
        words: Vec<(&str, f64, f64)>,
    ) -> std::result::Result<TranscriptionContract, Box<dyn std::error::Error>> {
        let mut segment = media_core::TranscriptSegmentContract::new(
            0,
            words
                .iter()
                .map(|(word, _, _)| *word)
                .collect::<Vec<_>>()
                .join(" "),
        )
        .with_time_range(Some(0.0), Some(2.0))?;
        for (text, start_seconds, end_seconds) in words {
            segment.push_word(
                media_core::TranscriptWordContract::new(text)
                    .with_time_range(Some(start_seconds), Some(end_seconds))?,
            )?;
        }
        let mut transcript = TranscriptionContract::new(vec![segment]);
        transcript.language = Some("en".to_string());
        Ok(transcript)
    }

    #[cfg(feature = "whisperx-compat")]
    fn contains_pair(args: &[String], flag: &str, value: &str) -> bool {
        args.windows(2)
            .any(|pair| pair[0] == flag && pair[1] == value)
    }
}
