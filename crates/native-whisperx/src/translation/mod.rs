//! Native transcript import and optional segment translation support.

#[cfg(feature = "translation")]
mod legacy_pickle;
#[cfg(feature = "translation")]
mod opus_mt;
#[cfg(feature = "translation")]
mod opus_mt_bundle;
mod planning;
mod result;

#[cfg(feature = "translation")]
pub use legacy_pickle::LegacyPytorchError;
#[cfg(feature = "translation")]
pub use opus_mt::NativeOpusMtTranslationProvider;
#[cfg(feature = "translation")]
pub(crate) use opus_mt_bundle::resolve_translation_bundle;
pub use planning::{
    CuratedLanguage, TranslationLeg, TranslationPlan, TranslationPlanError,
    TranslationPlanProvenance,
};
pub use result::{
    translate_timed_text, translate_timed_text_with_control, translate_transcription,
    translate_transcription_with_control, SegmentTranslationProvider,
    TranslatedTranscriptionOutcome, TranslatedTranscriptionResult, TranslationError,
    TranslationModelError,
};

#[cfg(feature = "translation")]
use std::time::Instant;

use audio_analysis_transcription::{TranscriptionPipelineRequest, TranscriptionPipelineResponse};
#[cfg(feature = "translation")]
use opus_mt::MarianSegmentTranslator;

use crate::config::{NativeWhisperxConfig, NativeWhisperxError};
#[cfg(any(feature = "translation", test))]
use crate::transcript_contract::{translated_segment, TranscriptionContractExt};
use crate::workflow::NativeProgressContext;
#[cfg(feature = "translation")]
use crate::workflow::{
    run_with_phase_observer, run_with_progress_observer, TranscriptionProgressEvent,
    TranscriptionProgressTask,
};

pub fn import_whisperx_json(
    bytes: &[u8],
) -> Result<media_core::TranscriptionContract, NativeWhisperxError> {
    audio_analysis_transcription::import_whisperx_json(bytes)
        .map_err(|error| NativeWhisperxError::Import(error.to_string()))
}

#[cfg(feature = "translation")]
#[allow(dead_code)]
pub(crate) fn run_native_with_translation(
    request: TranscriptionPipelineRequest,
    config: &NativeWhisperxConfig,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    run_native_with_translation_with_progress(request, config, None)
}

#[cfg(feature = "translation")]
pub(crate) fn run_native_with_translation_with_progress(
    request: TranscriptionPipelineRequest,
    config: &NativeWhisperxConfig,
    progress: Option<NativeProgressContext<'_>>,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    let Some(progress) = progress else {
        let mut response = run_with_phase_observer(request, config)?;
        let translation_started = Instant::now();
        let mut translator = MarianSegmentTranslator::from_config(config)?;
        translate_response_segments(&mut response, config, &mut translator)?;
        response.diagnostics.push(format!(
            "phaseTranslationSeconds={:.6}",
            translation_started.elapsed().as_secs_f64()
        ));
        return Ok(response);
    };

    let file_index = progress.file_index;
    let observer = progress.observer;
    let task_tracker = progress.task_tracker;
    let cancellation = progress.cancellation;
    let mut response = run_with_progress_observer(
        request,
        config,
        Some(NativeProgressContext {
            observer,
            file_index,
            task_tracker,
            cancellation,
        }),
    )?;
    ensure_translation_active(cancellation)?;
    task_tracker.set_current(Some(TranscriptionProgressTask::Translation));
    observer.observe(TranscriptionProgressEvent::TaskStart {
        file_index,
        task: TranscriptionProgressTask::Translation,
    });
    ensure_translation_active(cancellation)?;
    let translation_started = Instant::now();
    let model_id = config
        .translation
        .model_id
        .clone()
        .unwrap_or_else(|| "Helsinki-NLP/opus-mt-en-de".to_string());
    observer.observe(TranscriptionProgressEvent::ModelLoadStart {
        file_index,
        task: TranscriptionProgressTask::Translation,
        provider: "marian-candle".to_string(),
        model_id: model_id.clone(),
    });
    ensure_translation_active(cancellation)?;
    let model_started = Instant::now();
    let mut translator = MarianSegmentTranslator::from_config(config)?;
    observer.observe(TranscriptionProgressEvent::ModelLoadEnd {
        file_index,
        task: TranscriptionProgressTask::Translation,
        provider: "marian-candle".to_string(),
        model_id: model_id.clone(),
        duration_seconds: model_started.elapsed().as_secs_f64(),
    });
    ensure_translation_active(cancellation)?;
    let progress_leg = translation_progress_leg(config);
    if let Some((source, target, provenance)) = progress_leg {
        observer.observe(TranscriptionProgressEvent::TranslationLegStart {
            file_index,
            leg_index: 0,
            total_legs: 1,
            provenance,
            source,
            target,
            provider: "marian-candle".to_string(),
            model_id: model_id.clone(),
        });
        ensure_translation_active(cancellation)?;
    }
    let leg_started = Instant::now();
    translate_response_segments(&mut response, config, &mut translator)?;
    ensure_translation_active(cancellation)?;
    if let Some((source, target, provenance)) = progress_leg {
        observer.observe(TranscriptionProgressEvent::TranslationLegEnd {
            file_index,
            leg_index: 0,
            total_legs: 1,
            provenance,
            source,
            target,
            provider: "marian-candle".to_string(),
            model_id,
            duration_seconds: leg_started.elapsed().as_secs_f64(),
        });
        ensure_translation_active(cancellation)?;
    }
    let translation_seconds = translation_started.elapsed().as_secs_f64();
    observer.observe(TranscriptionProgressEvent::TaskEnd {
        file_index,
        task: TranscriptionProgressTask::Translation,
        duration_seconds: translation_seconds,
    });
    ensure_translation_active(cancellation)?;
    task_tracker.set_current(None);
    response
        .diagnostics
        .push(format!("phaseTranslationSeconds={translation_seconds:.6}"));
    Ok(response)
}

#[cfg(feature = "translation")]
fn ensure_translation_active(
    cancellation: &crate::workflow::CancellationHandle,
) -> Result<(), NativeWhisperxError> {
    if cancellation.is_cancelled() {
        return Err(NativeWhisperxError::Transcription(
            "transcription cancelled at a safe translation boundary".to_string(),
        ));
    }
    Ok(())
}

#[cfg(feature = "translation")]
fn translation_progress_leg(
    config: &NativeWhisperxConfig,
) -> Option<(CuratedLanguage, CuratedLanguage, TranslationPlanProvenance)> {
    let options = translation_run_options(config).ok()?;
    let source = options.source_language?.parse().ok()?;
    let target = options.target_language.parse().ok()?;
    Some((source, target, TranslationPlanProvenance::Direct))
}

#[cfg(feature = "translation")]
#[allow(dead_code)]
fn run_native_with_translation_without_progress(
    request: TranscriptionPipelineRequest,
    config: &NativeWhisperxConfig,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    let mut response = run_with_phase_observer(request, config)?;
    let translation_started = Instant::now();
    let mut translator = MarianSegmentTranslator::from_config(config)?;
    translate_response_segments(&mut response, config, &mut translator)?;
    response.diagnostics.push(format!(
        "phaseTranslationSeconds={:.6}",
        translation_started.elapsed().as_secs_f64()
    ));
    Ok(response)
}

#[cfg(not(feature = "translation"))]
#[allow(dead_code)]
pub(crate) fn run_native_with_translation(
    request: TranscriptionPipelineRequest,
    config: &NativeWhisperxConfig,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    run_native_with_translation_with_progress(request, config, None)
}

#[cfg(not(feature = "translation"))]
pub(crate) fn run_native_with_translation_with_progress(
    request: TranscriptionPipelineRequest,
    config: &NativeWhisperxConfig,
    progress: Option<NativeProgressContext<'_>>,
) -> Result<TranscriptionPipelineResponse, NativeWhisperxError> {
    let _ = (request, config, progress);
    Err(NativeWhisperxError::InvalidConfig(
        "native post-ASR translation requires the `translation` feature".to_string(),
    ))
}

#[cfg(any(feature = "translation", test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranslationRunOptions {
    pub(crate) source_language: Option<String>,
    pub(crate) target_language: String,
    pub(crate) max_new_tokens: usize,
}

#[cfg(any(feature = "translation", test))]
pub(crate) trait SegmentTranslator {
    fn model_id(&self) -> &str;
    fn model_source(&self) -> &'static str;
    fn translate_segment(
        &mut self,
        text: &str,
        options: &TranslationRunOptions,
    ) -> Result<String, NativeWhisperxError>;
}

#[cfg(any(feature = "translation", test))]
pub(crate) fn translate_response_segments(
    response: &mut TranscriptionPipelineResponse,
    config: &NativeWhisperxConfig,
    translator: &mut dyn SegmentTranslator,
) -> Result<(), NativeWhisperxError> {
    let options = translation_run_options(config)?;
    let original_source = serde_json::to_string(&response.transcript)?;
    let provenance = serde_json::json!({
        "modelId": translator.model_id(),
        "modelSource": translator.model_source(),
        "sourceLanguage": options.source_language.as_ref().or(response.transcript.language.as_ref()),
        "targetLanguage": options.target_language,
        "maxNewTokens": options.max_new_tokens,
    });
    for segment in &mut response.transcript.segments {
        let source_text = segment.text.trim();
        if source_text.is_empty() {
            continue;
        }
        let text = translator.translate_segment(source_text, &options)?;
        *segment = translated_segment(segment, text, &options.target_language)
            .map_err(|error| NativeWhisperxError::Transcription(error.to_string()))?;
    }
    response.transcript.attributes.insert(
        crate::review::TRANSLATION_SOURCE_ATTRIBUTE.into(),
        original_source,
    );
    response.transcript.attributes.insert(
        crate::review::TRANSLATION_PROVENANCE_ATTRIBUTE.into(),
        provenance.to_string(),
    );
    response.transcript.language = Some(options.target_language.clone());
    response.transcript.text = Some(response.transcript.joined_text());
    response
        .diagnostics
        .push(format!("translationModelId={}", translator.model_id()));
    response.diagnostics.push(format!(
        "translationModelSource={}",
        translator.model_source()
    ));
    if let Some(source_language) = &options.source_language {
        response
            .diagnostics
            .push(format!("translationSourceLanguage={source_language}"));
    }
    response.diagnostics.push(format!(
        "translationTargetLanguage={}",
        options.target_language
    ));
    response.diagnostics.push(format!(
        "translationMaxNewTokens={}",
        options.max_new_tokens
    ));
    Ok(())
}

#[cfg(any(feature = "translation", test))]
fn translation_run_options(
    config: &NativeWhisperxConfig,
) -> Result<TranslationRunOptions, NativeWhisperxError> {
    let model_pair = config
        .translation
        .model_id
        .as_deref()
        .and_then(opus_mt_language_pair);
    let source_language = config
        .translation
        .source_language
        .clone()
        .or_else(|| config.asr.language.clone())
        .or_else(|| model_pair.as_ref().map(|(source, _)| (*source).to_string()));
    let target_language = config
        .translation
        .target_language
        .clone()
        .or_else(|| model_pair.as_ref().map(|(_, target)| (*target).to_string()))
        .unwrap_or_else(|| "en".to_string());

    if let (Some((expected_source, expected_target)), Some(source_language)) =
        (model_pair, source_language.as_deref())
    {
        if source_language != expected_source || target_language != expected_target {
            return Err(NativeWhisperxError::InvalidConfig(format!(
                "translation model expects {expected_source}->{expected_target}, got {source_language}->{target_language}"
            )));
        }
    }

    Ok(TranslationRunOptions {
        source_language,
        target_language,
        max_new_tokens: config.translation.max_new_tokens,
    })
}

#[cfg(any(feature = "translation", test))]
fn opus_mt_language_pair(model_id: &str) -> Option<(&'static str, &'static str)> {
    let suffix = model_id.rsplit('/').next().unwrap_or(model_id);
    match suffix {
        "opus-mt-de-en" => Some(("de", "en")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{
        AlignmentConfig, AsrConfig, DiarizationConfig, InputSource, OutputConfig,
        TranscriptionTask, TranslationConfig, VadConfig,
    };
    use crate::translation_source_transcription;
    use media_core::TranscriptionContract;
    use std::path::PathBuf;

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

    #[test]
    fn imports_whisperx_fixture() {
        const WHISPERX_SAMPLE: &[u8] =
            include_bytes!("../../../../tests/fixtures/whisperx-parity-sample.json");
        let transcript = import_whisperx_json(WHISPERX_SAMPLE).expect("fixture should import");
        assert_eq!(transcript.language.as_deref(), Some("en"));
        assert_eq!(transcript.segments.len(), 2);
        assert_eq!(transcript.text_or_joined(), "hello world second speaker");
    }
}
