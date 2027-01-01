//! Rejects settings that the selected provider cannot honour before any work starts.

use audio_analysis_transcription::CandleWhisperComputeType;

use super::english_only_whisper_model;
use super::native_decode::{build_native_request_config, map_native_compute_type};
use crate::config::{
    ensure_whisperx_compat_enabled, is_pyannote_diarization_model, AsrConfig, AsrProvider,
    ConfigSelection, DevicePreference, DiarizationConfig, NativeWhisperxConfig,
    NativeWhisperxError, TranscriptionTask, VadMethod,
};
use crate::native_vad::{validate_native_pyannote_config, validate_native_silero_config};

/// Returns the product-required filenames for an explicit Q8 Whisper bundle.
pub fn whisper_q8_required_bundle_files() -> &'static [&'static str] {
    CandleWhisperComputeType::Int8.required_bundle_files()
}

pub(crate) fn validate_pre_resolution_support(
    config: &NativeWhisperxConfig,
) -> Result<(), NativeWhisperxError> {
    if config.asr.provider == AsrProvider::Native
        && config
            .asr
            .compute_type
            .as_deref()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("int8"))
    {
        validate_native_q8_support(config)?;
    }
    Ok(())
}

pub(crate) fn validate_request_config(
    config: &NativeWhisperxConfig,
) -> Result<(), NativeWhisperxError> {
    if config.asr.provider == AsrProvider::ExternalWhisperX {
        ensure_whisperx_compat_enabled("external WhisperX provider")?;
        if config.asr.device == DevicePreference::Metal {
            return Err(NativeWhisperxError::InvalidConfig(
                "external WhisperX does not support --device metal; use --device cpu or --device cuda"
                    .to_string(),
            ));
        }
    }
    if config.output.formats.is_empty() {
        return Err(NativeWhisperxError::InvalidConfig(
            "at least one output format is required".to_string(),
        ));
    }

    validate_native_support(config)?;
    Ok(())
}

fn validate_native_support(config: &NativeWhisperxConfig) -> Result<(), NativeWhisperxError> {
    if config.asr.provider != AsrProvider::Native {
        return Ok(());
    }
    let compute_type = map_native_compute_type(config.asr.compute_type.as_deref())?;
    if compute_type == CandleWhisperComputeType::Int8 {
        validate_native_q8_support(config)?;
    }
    if config.asr.task == TranscriptionTask::Translate && !config.translation.enabled {
        return Err(NativeWhisperxError::InvalidConfig(
            "native --task translate requires --translation-model or --translation-bundle; native translation uses an explicit OPUS-MT model after ASR".to_string(),
        ));
    }
    if config.translation.enabled {
        validate_translation_support(config)?;
    }
    validate_english_only_model_language(&config.asr)?;
    validate_native_vad_support(config)?;
    validate_native_diarization_support(&config.diarization)?;
    validate_native_decode_support(&config.asr)?;
    Ok(())
}

/// An English-only Whisper model has no language tokens, and the decoder
/// refuses any other language once the model is loaded. A model named by a
/// registry alias is known before that, so the request fails before audio is
/// read. A model bundle says what it is only when it is loaded.
fn validate_english_only_model_language(asr: &AsrConfig) -> Result<(), NativeWhisperxError> {
    let Some(language) = asr.language.as_deref() else {
        return Ok(());
    };
    if asr.whisper_bundle.is_some()
        || !english_only_whisper_model(&asr.model_id)
        || language.trim().eq_ignore_ascii_case("en")
    {
        return Ok(());
    }
    Err(NativeWhisperxError::InvalidConfig(format!(
        "native --model {model} transcribes English only and cannot take --language {language}; leave --language out or use the multilingual --model {multilingual}",
        model = asr.model_id,
        multilingual = asr.model_id.trim_end_matches(".en"),
    )))
}

fn validate_native_q8_support(config: &NativeWhisperxConfig) -> Result<(), NativeWhisperxError> {
    let mut incompatible = Vec::new();
    match config.asr.device {
        DevicePreference::Cpu => {}
        DevicePreference::Auto => incompatible
            .push("--device cpu is required; --device auto is not supported".to_string()),
        DevicePreference::Cuda => incompatible
            .push("--device cpu is required; --device cuda is not supported".to_string()),
        DevicePreference::Metal => incompatible
            .push("--device cpu is required; --device metal is not supported".to_string()),
    }

    match &config.asr.whisper_bundle {
        Some(bundle) => {
            let missing = CandleWhisperComputeType::Int8
                .required_bundle_files()
                .iter()
                .copied()
                .filter(|name| !bundle.join(name).is_file())
                .collect::<Vec<_>>();
            if !missing.is_empty() {
                incompatible.push(format!(
                    "--whisper-bundle `{}` is missing required regular files: {}",
                    bundle.display(),
                    missing.join(", ")
                ));
            }
        }
        None => incompatible.push(format!(
            "--whisper-bundle is required and must contain these regular files: {}",
            CandleWhisperComputeType::Int8
                .required_bundle_files()
                .join(", ")
        )),
    }

    if config.alignment.enabled {
        incompatible.push("alignment must be disabled with --no-align".to_string());
    }
    if config.asr.task != TranscriptionTask::Transcribe {
        incompatible.push("--task transcribe is required".to_string());
    }
    if config.translation.enabled {
        incompatible.push(
            "post-ASR translation must be disabled; remove --translation-model and --translation-bundle"
                .to_string(),
        );
    }
    if config.diarization.enabled {
        incompatible.push("diarization must be disabled; remove --diarize".to_string());
    }

    if incompatible.is_empty() {
        return Ok(());
    }

    Err(NativeWhisperxError::InvalidConfig(format!(
        "native Q8 (--compute-type int8) configuration is incompatible: {}",
        incompatible.join("; ")
    )))
}

pub(crate) fn validate_native_diarization_support(
    diarization: &DiarizationConfig,
) -> Result<(), NativeWhisperxError> {
    if !diarization.enabled {
        return Ok(());
    }
    let is_pyannote = is_pyannote_diarization_model(&diarization.model_id);
    if diarization.model_bundle.is_some() && !is_pyannote {
        return Err(NativeWhisperxError::InvalidConfig(
            "native diarization modelBundle is only supported for pyannote diarization models"
                .to_string(),
        ));
    }
    if diarization.return_speaker_embeddings && !(is_pyannote && diarization.model_bundle.is_some())
    {
        return Err(NativeWhisperxError::InvalidConfig(
            "native speaker embeddings require a pyannote diarization model with an explicit modelBundle".to_string(),
        ));
    }
    if is_pyannote
        && diarization.model_bundle.is_none()
        && diarization.model_selection != ConfigSelection::Automatic
    {
        return Err(NativeWhisperxError::InvalidConfig(
            "native pyannote diarization requires an explicit modelBundle".to_string(),
        ));
    }
    #[cfg(not(feature = "pyannote-diarization"))]
    if is_pyannote && diarization.model_selection != ConfigSelection::Automatic {
        return Err(NativeWhisperxError::InvalidConfig(
            "native pyannote diarization requires the pyannote-diarization feature".to_string(),
        ));
    }
    Ok(())
}

fn validate_translation_support(config: &NativeWhisperxConfig) -> Result<(), NativeWhisperxError> {
    if config.asr.task != TranscriptionTask::Translate {
        return Err(NativeWhisperxError::InvalidConfig(
            "--translation-model requires --task translate".to_string(),
        ));
    }
    if config.translation.model_id.is_none() && config.translation.model_bundle.is_none() {
        return Err(NativeWhisperxError::InvalidConfig(
            "--translation-model or --translation-bundle is required for post-ASR translation"
                .to_string(),
        ));
    }
    if config.translation.max_new_tokens == 0 {
        return Err(NativeWhisperxError::InvalidConfig(
            "--translation-max-new-tokens must be greater than zero".to_string(),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
struct UnsupportedNativeControl {
    flag: &'static str,
    reason: &'static str,
}

fn validate_native_decode_support(asr: &AsrConfig) -> Result<(), NativeWhisperxError> {
    build_native_request_config(asr)?;
    let mut unsupported = Vec::new();

    let decode = &asr.decode;
    if decode.hotwords.is_some() {
        unsupported.push(UnsupportedNativeControl {
            flag: "--hotwords",
            reason: "hotwords are a faster-whisper prompt biasing feature without a native backend equivalent",
        });
    }
    if decode.fp16.is_some() {
        unsupported.push(UnsupportedNativeControl {
            flag: "--fp16",
            reason: "native precision is selected by the Candle model/device path rather than WhisperX fp16",
        });
    }
    if unsupported.is_empty() {
        return Ok(());
    }

    let details = unsupported
        .iter()
        .map(|control| format!("{} ({})", control.flag, control.reason))
        .collect::<Vec<_>>()
        .join("; ");
    Err(NativeWhisperxError::InvalidConfig(format!(
        "native provider cannot apply decode controls: {details}; remove these intentionally unsupported controls"
    )))
}

fn validate_native_vad_support(config: &NativeWhisperxConfig) -> Result<(), NativeWhisperxError> {
    match config.vad.method {
        VadMethod::Energy => Ok(()),
        VadMethod::Silero => validate_native_silero_config(&config.vad),
        VadMethod::Pyannote => validate_native_pyannote_config(&config.vad),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{
        AlignmentConfig, InputSource, OutputConfig, TranslationConfig, VadConfig,
        WhisperxDecodeConfig,
    };
    use crate::config_mapping::build_transcription_request;
    use audio_analysis_transcription::{NativeDevicePreference, TranscriptionProviderSelection};
    use std::fs;
    use std::path::{Path, PathBuf};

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
    fn native_decode_support_only_rejects_intentionally_unsupported_text_controls() {
        validate_native_decode_support(&AsrConfig {
            decode: WhisperxDecodeConfig {
                suppress_tokens: Some("11".to_string()),
                suppress_numerals: true,
                initial_prompt: Some("prompt".to_string()),
                condition_on_previous_text: Some(true),
                ..WhisperxDecodeConfig::default()
            },
            ..AsrConfig::default()
        })
        .expect("implemented request-scoped controls should be accepted");

        for decode in [
            WhisperxDecodeConfig {
                hotwords: Some("native whisper".to_string()),
                ..WhisperxDecodeConfig::default()
            },
            WhisperxDecodeConfig {
                fp16: Some(true),
                ..WhisperxDecodeConfig::default()
            },
        ] {
            validate_native_decode_support(&AsrConfig {
                decode,
                ..AsrConfig::default()
            })
            .expect_err("hotwords and fp16 remain intentionally unsupported");
        }
    }

    fn request_with(model_id: &str, language: Option<&str>) -> NativeWhisperxConfig {
        NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                model_id: model_id.to_string(),
                language: language.map(str::to_string),
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig::default(),
            output: OutputConfig::default(),
        }
    }

    #[test]
    fn an_english_only_model_rejects_another_language_before_audio_is_read() {
        for model_id in ["tiny.en", "openai/whisper-small.en"] {
            let error = build_transcription_request(&request_with(model_id, Some("de")))
                .expect_err("an English-only model takes no other language");

            assert!(matches!(error, NativeWhisperxError::InvalidConfig(_)));
            let message = error.to_string();
            for expected in [model_id, "--language de", model_id.trim_end_matches(".en")] {
                assert!(
                    message.contains(expected),
                    "error should mention `{expected}`: {message}"
                );
            }
        }
    }

    #[test]
    fn an_english_only_model_takes_english_or_no_language() {
        for language in [None, Some("en"), Some(" EN ")] {
            build_transcription_request(&request_with("tiny.en", language))
                .expect("English is the language of an English-only model");
        }
        build_transcription_request(&request_with("tiny", Some("de")))
            .expect("a multilingual model takes any language");
    }

    #[test]
    fn a_model_bundle_is_not_judged_by_the_model_name() {
        let mut config = request_with("tiny.en", Some("de"));
        config.asr.whisper_bundle = Some(PathBuf::from("models/whisper"));

        validate_english_only_model_language(&config.asr)
            .expect("a bundle says what it is when it is loaded");
    }
}
