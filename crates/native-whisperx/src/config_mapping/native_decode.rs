//! Maps WhisperX decode, precision and window settings onto the native Whisper decoder.

use audio_analysis_transcription::{
    CandleWhisperComputeType, CandleWhisperDecodeConfig, CandleWhisperDecodeRequestConfig,
    CandleWhisperDecodeRuntime, CandleWhisperNoSpeechGate, CandleWhisperRuntimeControls,
    CandleWhisperTimingMode, CandleWhisperTranscriptionRequestConfig, CandleWhisperWindowControls,
};

use crate::config::{AsrConfig, DevicePreference, NativeWhisperxConfig, NativeWhisperxError};

pub(crate) fn build_native_runtime_controls(
    asr: &AsrConfig,
) -> Result<CandleWhisperRuntimeControls, NativeWhisperxError> {
    if asr.decode.threads == Some(0) {
        return Err(NativeWhisperxError::InvalidConfig(
            "native --threads must be greater than zero".to_string(),
        ));
    }
    let cuda_device_index = match asr.device_index.as_deref() {
        Some(raw) if raw.contains(',') => {
            return Err(NativeWhisperxError::InvalidConfig(
                "native --device-index accepts one non-negative integer; WhisperX accepts comma-separated device lists, so use one native-whisperx process per CUDA device"
                    .to_string(),
            ));
        }
        Some(raw) => raw.trim().parse::<usize>().map_err(|_| {
            NativeWhisperxError::InvalidConfig(format!(
                "native --device-index must be one non-negative integer, got `{raw}`"
            ))
        })?,
        None => 0,
    };
    if asr.device == DevicePreference::Cpu && cuda_device_index != 0 {
        return Err(NativeWhisperxError::InvalidConfig(format!(
            "native --device-index {cuda_device_index} cannot be used with --device cpu; use --device-index 0 for CPU execution or select --device cuda"
        )));
    }

    Ok(CandleWhisperRuntimeControls {
        cuda_device_index,
        decoder_threads: asr.decode.threads,
    })
}

/// Maps the WhisperX decode flags onto the native decoder. Unset flags keep
/// the decoder's faster-whisper defaults; `--beam_size` applies to the
/// temperature-0 attempt and `--best_of` to the positive fallback temperatures.
fn build_native_decode_config(
    asr: &AsrConfig,
) -> Result<CandleWhisperDecodeConfig, NativeWhisperxError> {
    let defaults = CandleWhisperDecodeConfig::default();
    let temperature_schedule = if asr.decode.temperature.is_empty() {
        defaults.temperature_schedule
    } else {
        asr.decode
            .temperature
            .iter()
            .copied()
            .map(f64::from)
            .collect()
    };

    if temperature_schedule
        .iter()
        .any(|temperature| !temperature.is_finite() || *temperature < 0.0)
    {
        return Err(NativeWhisperxError::InvalidConfig(
            "native --temperature values must be finite and greater than or equal to zero"
                .to_string(),
        ));
    }

    let best_of = asr.decode.best_of.unwrap_or(defaults.best_of);
    if best_of == 0 {
        return Err(NativeWhisperxError::InvalidConfig(
            "native --best_of must be greater than zero".to_string(),
        ));
    }

    let beam_size = asr.decode.beam_size.unwrap_or(defaults.beam_size);
    if beam_size == 0 {
        return Err(NativeWhisperxError::InvalidConfig(
            "native --beam_size must be greater than zero".to_string(),
        ));
    }

    let patience = asr.decode.patience.map(f64::from).unwrap_or(1.0);
    if !patience.is_finite() || patience <= 0.0 {
        return Err(NativeWhisperxError::InvalidConfig(
            "native --patience must be finite and greater than zero".to_string(),
        ));
    }
    let length_penalty = asr.decode.length_penalty.map(f64::from).unwrap_or(1.0);
    if !length_penalty.is_finite() || length_penalty < 0.0 {
        return Err(NativeWhisperxError::InvalidConfig(
            "native --length_penalty must be finite and greater than or equal to zero".to_string(),
        ));
    }
    if beam_size == 1 && patience != 1.0 {
        return Err(NativeWhisperxError::InvalidConfig(
            "native --patience only applies when --beam_size is greater than 1".to_string(),
        ));
    }
    if beam_size == 1 && length_penalty != 1.0 {
        return Err(NativeWhisperxError::InvalidConfig(
            "native --length_penalty only applies when --beam_size is greater than 1".to_string(),
        ));
    }

    Ok(CandleWhisperDecodeConfig {
        temperature_schedule,
        best_of,
        beam_size,
        patience,
        length_penalty,
        seed: 0,
    })
}

fn parse_native_suppressed_token_ids(raw: Option<&str>) -> Result<Vec<u32>, NativeWhisperxError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let raw = raw.trim();
    if raw == "-1" {
        return Ok(Vec::new());
    }
    if raw.is_empty() {
        return Err(NativeWhisperxError::InvalidConfig(
            "native --suppress-tokens requires a comma-separated list of tokenizer IDs or -1"
                .to_string(),
        ));
    }

    raw.split(',')
        .map(|part| {
            let part = part.trim();
            part.parse::<u32>().map_err(|_| {
                NativeWhisperxError::InvalidConfig(format!(
                    "native --suppress-tokens entry `{part}` must be a non-negative tokenizer ID; use -1 alone for the model defaults"
                ))
            })
        })
        .collect()
}

pub(crate) fn build_native_request_config(
    asr: &AsrConfig,
) -> Result<CandleWhisperTranscriptionRequestConfig, NativeWhisperxError> {
    // Unset thresholds keep the decoder's faster-whisper defaults
    // (-1.0 / 0.6 / 2.4), whatever the temperature schedule.
    let defaults = CandleWhisperDecodeRequestConfig::default();
    let search = build_native_decode_config(asr)?;
    let min_average_log_probability = asr
        .decode
        .logprob_threshold
        .map(f64::from)
        .or(defaults.min_average_log_probability);
    if min_average_log_probability.is_some_and(|value| !value.is_finite()) {
        return Err(NativeWhisperxError::InvalidConfig(
            "native --logprob_threshold must be finite".to_string(),
        ));
    }

    let max_no_speech_probability = asr
        .decode
        .no_speech_threshold
        .map(f64::from)
        .or(defaults.max_no_speech_probability);
    if max_no_speech_probability
        .is_some_and(|value| !value.is_finite() || !(0.0..=1.0).contains(&value))
    {
        return Err(NativeWhisperxError::InvalidConfig(
            "native --no_speech_threshold must be finite and between zero and one".to_string(),
        ));
    }

    let max_compression_ratio = asr
        .decode
        .compression_ratio_threshold
        .map(f64::from)
        .or(defaults.max_compression_ratio);
    if max_compression_ratio.is_some_and(|value| !value.is_finite() || value <= 0.0) {
        return Err(NativeWhisperxError::InvalidConfig(
            "native --compression_ratio_threshold must be finite and greater than zero".to_string(),
        ));
    }

    Ok(CandleWhisperTranscriptionRequestConfig {
        runtime: build_native_runtime_controls(asr)?,
        decode: CandleWhisperDecodeRequestConfig {
            search,
            initial_prompt: asr.decode.initial_prompt.clone(),
            suppressed_token_ids: parse_native_suppressed_token_ids(
                asr.decode.suppress_tokens.as_deref(),
            )?,
            suppress_numerals: asr.decode.suppress_numerals,
            condition_on_previous_text: asr.decode.condition_on_previous_text == Some(true),
            min_average_log_probability,
            max_no_speech_probability,
            max_compression_ratio,
            // Beyond WhisperX parity (#428): without a speech model VAD, a
            // confident decode does not override a high no-speech probability,
            // so music- or silence-only windows do not yield fabricated words.
            no_speech_gate: CandleWhisperNoSpeechGate::RequireModelVadSpeech,
            ..defaults
        },
        ..CandleWhisperTranscriptionRequestConfig::default()
    })
}

pub(crate) fn build_native_request_config_for_workflow(
    config: &NativeWhisperxConfig,
) -> Result<CandleWhisperTranscriptionRequestConfig, NativeWhisperxError> {
    let mut request_config = build_native_request_config(&config.asr)?;
    request_config.window = build_native_window_controls(config);
    Ok(request_config)
}

/// Request config for one Near-Live Window: plain text, decoded once.
///
/// The live workflow places words by their share of a segment, and a plain
/// text window is one segment over the speech the VAD found. The finite
/// workflow's timing mode asks for Whisper timestamp tokens first. Measured for
/// #529, that costs a live window a resumed tail or a second decode now and
/// then, and the merged transcript is no better for the segment times.
pub(crate) fn build_native_request_config_for_live_window(
    config: &NativeWhisperxConfig,
) -> Result<CandleWhisperTranscriptionRequestConfig, NativeWhisperxError> {
    let mut request_config = build_native_request_config_for_workflow(config)?;
    request_config.window.timing_mode = CandleWhisperTimingMode::NoTimestamps;
    Ok(request_config)
}

fn build_native_window_controls(config: &NativeWhisperxConfig) -> CandleWhisperWindowControls {
    let explicit_multilingual_no_align = !config.alignment.enabled
        && config
            .asr
            .language
            .as_deref()
            .is_some_and(|language| !language.trim().eq_ignore_ascii_case("en"));

    if explicit_multilingual_no_align {
        return CandleWhisperWindowControls {
            timing_mode: CandleWhisperTimingMode::NoTimestamps,
            leading_context_seconds: 0.0,
            trailing_context_seconds: 0.0,
        };
    }

    CandleWhisperWindowControls::default()
}

pub(crate) fn map_native_compute_type(
    compute_type: Option<&str>,
) -> Result<CandleWhisperComputeType, NativeWhisperxError> {
    let Some(raw) = compute_type else {
        return Ok(CandleWhisperComputeType::Automatic);
    };
    let normalized = raw.trim().to_ascii_lowercase().replace('-', "_");
    match normalized.as_str() {
        "" | "auto" | "automatic" => Ok(CandleWhisperComputeType::Automatic),
        "float16" | "fp16" => Ok(CandleWhisperComputeType::Fp16),
        "float32" | "fp32" => Ok(CandleWhisperComputeType::Fp32),
        "int8" => Ok(CandleWhisperComputeType::Int8),
        "int8_float16" | "float16_int8" => Err(
            NativeWhisperxError::InvalidConfig(format!(
                "native provider does not support quantized alias --compute_type `{raw}`; use exact --compute-type int8 for the native CPU Q8 workflow"
            )),
        ),
        _ => Err(NativeWhisperxError::InvalidConfig(format!(
            "native provider supports --compute_type auto, float16/fp16, float32/fp32, or exact int8, got `{raw}`"
        ))),
    }
}

pub(crate) fn map_candle_decode_runtime(asr: &AsrConfig) -> CandleWhisperDecodeRuntime {
    if asr.decode.condition_on_previous_text != Some(true)
        && asr.batch_chunks
        && asr.max_batch_size != Some(1)
    {
        return CandleWhisperDecodeRuntime::ActiveRowTensorBatch;
    }
    CandleWhisperDecodeRuntime::AutoregressiveKvCache
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WhisperxDecodeConfig;

    #[test]
    fn native_temperature_fallback_schedule_uses_whisperx_threshold_defaults() {
        let request = build_native_request_config(&AsrConfig {
            decode: WhisperxDecodeConfig {
                temperature: vec![0.0, 0.2],
                ..WhisperxDecodeConfig::default()
            },
            ..AsrConfig::default()
        })
        .expect("temperature fallback schedule should map");

        assert_eq!(
            request.decode.search.temperature_schedule,
            [0.0, f64::from(0.2_f32)]
        );
        assert_eq!(request.decode.min_average_log_probability, Some(-1.0));
        assert_eq!(request.decode.max_no_speech_probability, Some(0.6));
        assert_eq!(request.decode.max_compression_ratio, Some(2.4));
    }

    #[test]
    fn native_no_speech_gate_requires_model_vad_speech_support() {
        let request = build_native_request_config(&AsrConfig::default())
            .expect("default ASR config should map");

        assert_eq!(
            request.decode.no_speech_gate,
            CandleWhisperNoSpeechGate::RequireModelVadSpeech
        );
    }

    #[test]
    fn native_decode_thresholds_map_to_request_scoped_fallback_controls() {
        let request = build_native_request_config(&AsrConfig {
            decode: WhisperxDecodeConfig {
                compression_ratio_threshold: Some(2.4),
                logprob_threshold: Some(-1.0),
                no_speech_threshold: Some(0.6),
                ..WhisperxDecodeConfig::default()
            },
            ..AsrConfig::default()
        })
        .expect("fallback thresholds should map");

        assert_eq!(
            request.decode.min_average_log_probability,
            Some(f64::from(-1.0_f32))
        );
        assert_eq!(
            request.decode.max_no_speech_probability,
            Some(f64::from(0.6_f32))
        );
        assert_eq!(
            request.decode.max_compression_ratio,
            Some(f64::from(2.4_f32))
        );
    }

    #[test]
    fn native_text_controls_map_to_request_scoped_decode_config() {
        let request = build_native_request_config(&AsrConfig {
            decode: WhisperxDecodeConfig {
                suppress_tokens: Some("11, 29".to_string()),
                suppress_numerals: true,
                initial_prompt: Some("project vocabulary".to_string()),
                condition_on_previous_text: Some(true),
                ..WhisperxDecodeConfig::default()
            },
            ..AsrConfig::default()
        })
        .expect("native text controls should map");

        assert_eq!(
            request.decode.initial_prompt.as_deref(),
            Some("project vocabulary")
        );
        assert_eq!(request.decode.suppressed_token_ids, [11, 29]);
        assert!(request.decode.suppress_numerals);
        assert!(request.decode.condition_on_previous_text);
    }

    #[test]
    fn native_suppress_tokens_validates_ids_before_model_loading() {
        assert_eq!(
            parse_native_suppressed_token_ids(Some("-1")).expect("model defaults"),
            Vec::<u32>::new()
        );
        assert_eq!(
            parse_native_suppressed_token_ids(Some("3, 7,11")).expect("explicit ids"),
            vec![3, 7, 11]
        );

        let error = parse_native_suppressed_token_ids(Some("3,nope"))
            .expect_err("invalid token ids should be rejected");
        assert!(error.to_string().contains("non-negative tokenizer ID"));
    }

    #[test]
    fn default_native_decode_request_uses_faster_whisper_temperature_fallback() {
        // native-whisperx#419: without these defaults a repetition loop on
        // noisy speech was never re-decoded.
        let request = build_native_request_config(&AsrConfig::default())
            .expect("default native decode request should map");

        assert_eq!(
            request.decode.search.temperature_schedule,
            [0.0, 0.2, 0.4, 0.6, 0.8, 1.0]
        );
        assert_eq!(request.decode.search.best_of, 5);
        assert_eq!(request.decode.search.beam_size, 1);
        assert_eq!(request.decode.min_average_log_probability, Some(-1.0));
        assert_eq!(request.decode.max_no_speech_probability, Some(0.6));
        assert_eq!(request.decode.max_compression_ratio, Some(2.4));
        assert_eq!(request.decode.initial_prompt, None);
        assert!(request.decode.suppressed_token_ids.is_empty());
        assert!(!request.decode.suppress_numerals);
        assert!(!request.decode.condition_on_previous_text);
    }

    #[test]
    fn a_live_window_asks_for_plain_text_and_otherwise_the_finite_request() {
        // native-whisperx#529: asking for timestamp tokens made every live
        // window run the encoder and the decoder twice.
        for language in [None, Some("en"), Some("de")] {
            let config = NativeWhisperxConfig {
                input: crate::config::InputSource::Samples {
                    samples: Vec::new(),
                    sample_rate: 16_000,
                    channels: 1,
                    source: None,
                },
                asr: AsrConfig {
                    language: language.map(str::to_string),
                    ..AsrConfig::default()
                },
                translation: Default::default(),
                vad: Default::default(),
                alignment: crate::config::AlignmentConfig {
                    enabled: false,
                    ..Default::default()
                },
                diarization: Default::default(),
                output: Default::default(),
            };
            let finite = build_native_request_config_for_workflow(&config)
                .expect("finite request config should map");
            let live = build_native_request_config_for_live_window(&config)
                .expect("live window request config should map");

            assert_eq!(
                live.window.timing_mode,
                CandleWhisperTimingMode::NoTimestamps,
                "language {language:?}"
            );
            let mut live_with_finite_timing = live;
            live_with_finite_timing.window.timing_mode = finite.window.timing_mode;
            assert_eq!(live_with_finite_timing, finite, "language {language:?}");
        }
    }

    #[test]
    fn native_decode_thresholds_are_validated_before_model_loading() {
        for (decode, expected) in [
            (
                WhisperxDecodeConfig {
                    compression_ratio_threshold: Some(0.0),
                    ..WhisperxDecodeConfig::default()
                },
                "--compression_ratio_threshold",
            ),
            (
                WhisperxDecodeConfig {
                    logprob_threshold: Some(f32::NAN),
                    ..WhisperxDecodeConfig::default()
                },
                "--logprob_threshold",
            ),
            (
                WhisperxDecodeConfig {
                    no_speech_threshold: Some(1.1),
                    ..WhisperxDecodeConfig::default()
                },
                "--no_speech_threshold",
            ),
        ] {
            let error = build_native_request_config(&AsrConfig {
                decode,
                ..AsrConfig::default()
            })
            .expect_err("invalid fallback threshold should be rejected");

            assert!(error.to_string().contains(expected));
        }
    }
}
