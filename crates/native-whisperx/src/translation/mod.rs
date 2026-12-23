//! Native transcript import and optional segment translation support.

#[cfg(feature = "translation")]
mod legacy_pickle;
mod planning;
mod result;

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

/// Typed rejection reasons from the restricted legacy PyTorch weight reader.
#[cfg(feature = "translation")]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LegacyPytorchError {
    #[error("legacy PyTorch weights I/O failed: {detail}")]
    Io { detail: String },
    #[error("legacy PyTorch weights have an invalid serialization magic number")]
    InvalidMagic,
    #[error("unsupported legacy PyTorch serialization protocol {value}")]
    UnsupportedSerializationProtocol { value: i128 },
    #[error("unsupported pickle protocol {version}")]
    UnsupportedPickleProtocol { version: u8 },
    #[error("unsupported pickle opcode 0x{opcode:02x} at byte {offset}")]
    UnsupportedOpcode { offset: u64, opcode: u8 },
    #[error("unsupported pickle global `{module}.{name}`")]
    UnsupportedGlobal { module: String, name: String },
    #[error("malformed pickle at byte {offset}: {detail}")]
    MalformedPickle { offset: u64, detail: String },
    #[error("legacy PyTorch system metadata is unsupported")]
    InvalidSystemInfo,
    #[error("legacy PyTorch object is not a tensor-only state dictionary")]
    InvalidStateDict,
    #[error("legacy PyTorch state-dict metadata is unsupported")]
    InvalidMetadata,
    #[error("invalid Marian parameter name `{name}`")]
    InvalidParameterName { name: String },
    #[error("duplicate Marian parameter `{name}`")]
    DuplicateParameter { name: String },
    #[error("parameter `{parameter}` is not a supported dense tensor")]
    InvalidTensor { parameter: String },
    #[error("parameter `{parameter}` uses an unsupported dtype or storage")]
    UnsupportedDType { parameter: String },
    #[error("parameter `{parameter}` uses an unsupported tensor layout")]
    UnsupportedLayout { parameter: String },
    #[error("invalid legacy PyTorch storage key `{key}`")]
    InvalidStorageKey { key: String },
    #[error("legacy PyTorch storage-key list is invalid")]
    InvalidStorageList,
    #[error("duplicate legacy PyTorch storage `{key}`")]
    DuplicateStorage { key: String },
    #[error("legacy PyTorch storage `{key}` is missing or unreferenced")]
    MissingStorage { key: String },
    #[error("legacy PyTorch storage `{key}` has an invalid size")]
    InvalidStorageSize { key: String },
    #[error("legacy PyTorch storage `{key}` is truncated")]
    TruncatedStorage { key: String },
    #[error("parameter `{parameter}` exceeds its legacy PyTorch storage bounds")]
    StorageBounds { parameter: String },
    #[error("required Marian weight `{name}` is missing")]
    MissingMarianWeight { name: String },
    #[error("unsupported Marian weight `{name}`")]
    UnexpectedMarianWeight { name: String },
    #[error("Marian weight `{name}` has shape {actual:?}, expected {expected:?}")]
    ShapeMismatch {
        name: String,
        expected: Vec<usize>,
        actual: Vec<usize>,
    },
    #[error("legacy PyTorch weights contain trailing data")]
    TrailingData,
    #[error("legacy PyTorch raw storages exceed the supported one-GiB limit")]
    StorageLimitExceeded,
}

#[cfg(feature = "translation")]
use std::{collections::HashMap, fs, path::Path, path::PathBuf, time::Instant};

use audio_analysis_transcription::{TranscriptionPipelineRequest, TranscriptionPipelineResponse};

#[cfg(feature = "translation")]
use crate::config::{DevicePreference, NativeOpusMtTranslationProviderConfig, TranslationConfig};
use crate::config::{NativeWhisperxConfig, NativeWhisperxError};
#[cfg(any(feature = "translation", test))]
use crate::transcript_contract::{translated_segment, TranscriptionContractExt};
use crate::workflow::NativeProgressContext;
#[cfg(feature = "translation")]
use crate::workflow::{
    run_with_phase_observer, run_with_progress_observer, TranscriptionProgressEvent,
    TranscriptionProgressTask,
};

#[cfg(feature = "translation")]
use candle_core::IndexOp;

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

#[cfg(feature = "translation")]
pub(crate) const REQUIRED_TRANSLATION_FILES: &[&str] = &[
    "config.json",
    "generation_config.json",
    "source.spm",
    "target.spm",
    "vocab.json",
];

#[cfg(feature = "translation")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TranslationWeightFormat {
    Safetensors,
    Pytorch,
}

#[cfg(feature = "translation")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranslationBundlePaths {
    pub(crate) root: PathBuf,
    pub(crate) config_json: PathBuf,
    pub(crate) generation_config_json: PathBuf,
    pub(crate) source_spm: PathBuf,
    pub(crate) target_spm: PathBuf,
    pub(crate) vocab_json: PathBuf,
    pub(crate) model_weights: PathBuf,
    pub(crate) weight_format: TranslationWeightFormat,
    pub(crate) source: &'static str,
}

#[cfg(feature = "translation")]
struct MarianSegmentTranslator {
    model_id: String,
    model_source: &'static str,
    source_tokenizer: sentencepiece_rs::SentencePieceProcessor,
    target_tokenizer: sentencepiece_rs::SentencePieceProcessor,
    vocabulary: MarianVocabulary,
    config: candle_transformers::models::marian::Config,
    model: candle_transformers::models::marian::MTModel,
    device: candle_core::Device,
}

#[cfg(feature = "translation")]
struct MarianVocabulary {
    piece_to_id: HashMap<String, u32>,
    id_to_piece: Vec<String>,
    unknown_id: u32,
}

#[cfg(feature = "translation")]
impl MarianVocabulary {
    fn new(
        piece_to_id: HashMap<String, u32>,
        vocab_size: usize,
    ) -> Result<Self, NativeWhisperxError> {
        let unknown_id = piece_to_id.get("<unk>").copied().ok_or_else(|| {
            NativeWhisperxError::Transcription(
                "Marian vocabulary is missing required `<unk>` token".to_string(),
            )
        })?;
        let mut id_to_piece = vec![String::new(); vocab_size];
        for (piece, id) in &piece_to_id {
            let slot = id_to_piece.get_mut(*id as usize).ok_or_else(|| {
                NativeWhisperxError::Transcription(format!(
                    "Marian vocabulary token `{piece}` has out-of-range id {id}"
                ))
            })?;
            if !slot.is_empty() {
                return Err(NativeWhisperxError::Transcription(format!(
                    "Marian vocabulary id {id} is assigned to multiple pieces"
                )));
            }
            *slot = piece.clone();
        }
        if let Some((id, _)) = id_to_piece
            .iter()
            .enumerate()
            .find(|(_, piece)| piece.is_empty())
        {
            return Err(NativeWhisperxError::Transcription(format!(
                "Marian vocabulary is missing token id {id}"
            )));
        }
        Ok(Self {
            piece_to_id,
            id_to_piece,
            unknown_id,
        })
    }

    fn encode(
        &self,
        tokenizer: &sentencepiece_rs::SentencePieceProcessor,
        text: &str,
    ) -> Result<Vec<u32>, NativeWhisperxError> {
        tokenizer
            .encode(text)
            .map_err(|error| NativeWhisperxError::Transcription(error.to_string()))
            .map(|pieces| {
                pieces
                    .into_iter()
                    .map(|piece| {
                        self.piece_to_id
                            .get(&piece)
                            .copied()
                            .unwrap_or(self.unknown_id)
                    })
                    .collect()
            })
    }

    fn decode(
        &self,
        tokenizer: &sentencepiece_rs::SentencePieceProcessor,
        ids: &[u32],
    ) -> Result<String, NativeWhisperxError> {
        let pieces = ids
            .iter()
            .map(|id| {
                self.id_to_piece.get(*id as usize).ok_or_else(|| {
                    NativeWhisperxError::Transcription(format!(
                        "Marian generated out-of-range vocabulary id {id}"
                    ))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        tokenizer
            .decode_pieces(&pieces)
            .map(|text| text.trim().to_string())
            .map_err(|error| NativeWhisperxError::Transcription(error.to_string()))
    }
}

#[cfg(feature = "translation")]
impl MarianSegmentTranslator {
    fn from_config(config: &NativeWhisperxConfig) -> Result<Self, NativeWhisperxError> {
        let model_id = config
            .translation
            .model_id
            .clone()
            .unwrap_or_else(|| "Helsinki-NLP/opus-mt-de-en".to_string());
        let bundle = resolve_translation_bundle(&config.translation)?;
        Self::from_bundle(model_id, bundle, config.asr.device)
    }

    fn from_bundle(
        model_id: String,
        bundle: TranslationBundlePaths,
        device_preference: DevicePreference,
    ) -> Result<Self, NativeWhisperxError> {
        let device = translation_device(device_preference)?;
        let marian_config = read_marian_config(&bundle.config_json)?;
        let _generation_config: serde_json::Value = read_json_file(&bundle.generation_config_json)?;
        let vocabulary = MarianVocabulary::new(
            read_json_file(&bundle.vocab_json)?,
            marian_config.vocab_size,
        )?;
        let source_tokenizer = sentencepiece_rs::SentencePieceProcessor::open(&bundle.source_spm)
            .map_err(|error| {
            NativeWhisperxError::Transcription(format!(
                "failed to load source SentencePiece model `{}`: {error}",
                bundle.source_spm.display()
            ))
        })?;
        let target_tokenizer = sentencepiece_rs::SentencePieceProcessor::open(&bundle.target_spm)
            .map_err(|error| {
            NativeWhisperxError::Transcription(format!(
                "failed to load target SentencePiece model `{}`: {error}",
                bundle.target_spm.display()
            ))
        })?;
        let vb = match bundle.weight_format {
            TranslationWeightFormat::Safetensors => unsafe {
                candle_nn::VarBuilder::from_mmaped_safetensors(
                    &[bundle.model_weights.as_path()],
                    candle_core::DType::F32,
                    &device,
                )
            }
            .map_err(|error| {
                NativeWhisperxError::Transcription(format!(
                    "failed to load Marian weights `{}`: {error}",
                    bundle.model_weights.display()
                ))
            })?,
            TranslationWeightFormat::Pytorch => {
                if legacy_pickle::is_zip_archive(&bundle.model_weights)? {
                    candle_nn::VarBuilder::from_pth(
                        &bundle.model_weights,
                        candle_core::DType::F32,
                        &device,
                    )
                    .map_err(|error| {
                        NativeWhisperxError::Transcription(format!(
                            "failed to load Marian weights `{}`: {error}",
                            bundle.model_weights.display()
                        ))
                    })?
                } else {
                    legacy_pickle::var_builder(
                        &bundle.model_weights,
                        &marian_config,
                        candle_core::DType::F32,
                        &device,
                    )?
                }
            }
        };
        let model = candle_transformers::models::marian::MTModel::new(&marian_config, vb).map_err(
            |error| {
                NativeWhisperxError::Transcription(format!(
                    "failed to construct Marian translation model from `{}`: {error}",
                    bundle.root.display()
                ))
            },
        )?;
        Ok(Self {
            model_id,
            model_source: bundle.source,
            source_tokenizer,
            target_tokenizer,
            vocabulary,
            config: marian_config,
            model,
            device,
        })
    }
}

/// Public native Marian/OPUS-MT implementation of [`SegmentTranslationProvider`].
///
/// Planned models are resolved lazily from the configured Hugging Face cache,
/// downloaded when allowed, loaded on the configured Candle device, and reused
/// by canonical model ID. Use this provider with
/// [`translate_transcription_with_control`] to receive model and leg progress.
/// Cooperative cancellation is observed by the executor before and after
/// model preparation and at every segment boundary; an in-progress download,
/// model load, or model inference is allowed to reach its next safe boundary.
#[cfg(feature = "translation")]
pub struct NativeOpusMtTranslationProvider {
    config: NativeOpusMtTranslationProviderConfig,
    models: HashMap<String, MarianSegmentTranslator>,
    active_model_id: Option<String>,
}

#[cfg(feature = "translation")]
impl NativeOpusMtTranslationProvider {
    /// Creates a lazy provider without resolving or downloading model assets.
    pub fn new(config: NativeOpusMtTranslationProviderConfig) -> Self {
        Self {
            config,
            models: HashMap::new(),
            active_model_id: None,
        }
    }

    fn prepare_model(
        &mut self,
        leg: &TranslationLeg,
        file_index: usize,
        observer: &mut dyn crate::TranscriptionProgressObserver,
    ) -> Result<(), TranslationModelError> {
        let model_id = leg.model_id();
        let provider = "marian-candle";
        let task = TranscriptionProgressTask::Translation;
        if self.models.contains_key(model_id) {
            self.active_model_id = Some(model_id.to_string());
            observer.observe(TranscriptionProgressEvent::ModelReuse {
                file_index,
                task,
                provider: provider.to_string(),
                model_id: model_id.to_string(),
            });
            return Ok(());
        }

        observer.observe(TranscriptionProgressEvent::ModelResolutionStart {
            file_index,
            task,
            provider: provider.to_string(),
            model_id: model_id.to_string(),
        });
        let bundle = if let Some(bundle) =
            resolve_cached_planned_translation_model(model_id, self.config.model_dir.as_deref())
        {
            bundle
        } else if self.config.model_cache_only {
            let translation = self.translation_config(model_id);
            return Err(TranslationModelError::new(
                missing_translation_model_error(model_id, &translation).to_string(),
            ));
        } else {
            observer.observe(TranscriptionProgressEvent::ModelDownloadStart {
                file_index,
                task,
                provider: provider.to_string(),
                model_id: model_id.to_string(),
            });
            let download_started = Instant::now();
            let bundle = download_translation_model(model_id, self.config.model_dir.as_deref())
                .map_err(|error| TranslationModelError::new(error.to_string()))?;
            observer.observe(TranscriptionProgressEvent::ModelDownloadEnd {
                file_index,
                task,
                provider: provider.to_string(),
                model_id: model_id.to_string(),
                duration_seconds: download_started.elapsed().as_secs_f64(),
            });
            bundle
        };
        observer.observe(TranscriptionProgressEvent::ModelResolutionEnd {
            file_index,
            task,
            provider: provider.to_string(),
            model_id: model_id.to_string(),
            source: bundle.source.to_string(),
        });
        observer.observe(TranscriptionProgressEvent::ModelLoadStart {
            file_index,
            task,
            provider: provider.to_string(),
            model_id: model_id.to_string(),
        });
        let load_started = Instant::now();
        let model =
            MarianSegmentTranslator::from_bundle(model_id.to_string(), bundle, self.config.device)
                .map_err(|error| match error {
                    NativeWhisperxError::LegacyPytorchWeights(error) => {
                        TranslationModelError::from_legacy_pytorch(error)
                    }
                    error => TranslationModelError::new(error.to_string()),
                })?;
        observer.observe(TranscriptionProgressEvent::ModelLoadEnd {
            file_index,
            task,
            provider: provider.to_string(),
            model_id: model_id.to_string(),
            duration_seconds: load_started.elapsed().as_secs_f64(),
        });
        self.models.insert(model_id.to_string(), model);
        self.active_model_id = Some(model_id.to_string());
        Ok(())
    }

    fn translation_config(&self, model_id: &str) -> TranslationConfig {
        TranslationConfig {
            enabled: true,
            model_id: Some(model_id.to_string()),
            model_dir: self.config.model_dir.clone(),
            model_cache_only: self.config.model_cache_only,
            max_new_tokens: self.config.max_new_tokens,
            ..TranslationConfig::default()
        }
    }
}

#[cfg(feature = "translation")]
impl SegmentTranslationProvider for NativeOpusMtTranslationProvider {
    fn provider_id(&self) -> &str {
        "marian-candle"
    }

    fn prepare_leg(
        &mut self,
        leg: &TranslationLeg,
        file_index: usize,
        observer: &mut dyn crate::TranscriptionProgressObserver,
    ) -> Result<(), TranslationModelError> {
        self.prepare_model(leg, file_index, observer)
    }

    fn translate_segment(
        &mut self,
        leg: &TranslationLeg,
        text: &str,
    ) -> Result<String, TranslationModelError> {
        if self.active_model_id.as_deref() != Some(leg.model_id()) {
            let mut observer = crate::NoopTranscriptionProgressObserver;
            self.prepare_model(leg, 0, &mut observer)?;
        }
        let options = TranslationRunOptions {
            source_language: Some(leg.source().code().to_string()),
            target_language: leg.target().code().to_string(),
            max_new_tokens: self.config.max_new_tokens,
        };
        self.models
            .get_mut(leg.model_id())
            .expect("prepared OPUS-MT model must be retained by canonical ID")
            .translate_segment(text, &options)
            .map_err(|error| TranslationModelError::new(error.to_string()))
    }
}

#[cfg(feature = "translation")]
impl SegmentTranslator for MarianSegmentTranslator {
    fn model_id(&self) -> &str {
        &self.model_id
    }

    fn model_source(&self) -> &'static str {
        self.model_source
    }

    fn translate_segment(
        &mut self,
        text: &str,
        options: &TranslationRunOptions,
    ) -> Result<String, NativeWhisperxError> {
        let mut input_ids = self.vocabulary.encode(&self.source_tokenizer, text)?;
        if input_ids.last().copied() != Some(self.config.eos_token_id) {
            input_ids.push(self.config.eos_token_id);
        }
        input_ids.truncate(self.config.max_position_embeddings);
        let input = candle_core::Tensor::new(input_ids.as_slice(), &self.device)
            .and_then(|tensor| tensor.unsqueeze(0))
            .map_err(candle_translation_error)?;
        self.model.reset_kv_cache();
        let encoder_xs = self
            .model
            .encoder()
            .forward(&input, 0)
            .map_err(candle_translation_error)?;
        // The decoder keeps the attention state of earlier tokens, so each step
        // only computes the newest one.
        let mut generated = vec![self.config.decoder_start_token_id];
        for position in 0..options.max_new_tokens {
            let decoder_input = candle_core::Tensor::new(&generated[position..], &self.device)
                .and_then(|tensor| tensor.unsqueeze(0))
                .map_err(candle_translation_error)?;
            let logits = self
                .model
                .decode(&decoder_input, &encoder_xs, position)
                .map_err(candle_translation_error)?;
            let next_logits = logits
                .i((0, 0))
                .and_then(|logits| logits.to_vec1::<f32>())
                .map_err(candle_translation_error)?;
            let next = next_logits
                .iter()
                .enumerate()
                .filter(|(id, _)| *id != self.config.pad_token_id as usize)
                .max_by(|(_, left), (_, right)| left.total_cmp(right))
                .map(|(id, _)| id as u32)
                .ok_or_else(|| {
                    NativeWhisperxError::Transcription(
                        "Marian decoder produced no usable vocabulary logits".to_string(),
                    )
                })?;
            if next == self.config.eos_token_id || next == self.config.forced_eos_token_id {
                break;
            }
            generated.push(next);
        }
        self.vocabulary
            .decode(&self.target_tokenizer, &generated[1..])
    }
}

#[cfg(feature = "translation")]
fn candle_translation_error(error: candle_core::Error) -> NativeWhisperxError {
    NativeWhisperxError::Transcription(format!("Marian translation failed: {error}"))
}

#[cfg(feature = "translation")]
fn translation_device(
    preference: DevicePreference,
) -> Result<candle_core::Device, NativeWhisperxError> {
    match preference {
        DevicePreference::Auto | DevicePreference::Cpu => Ok(candle_core::Device::Cpu),
        DevicePreference::Cuda => {
            #[cfg(feature = "cuda")]
            {
                candle_core::Device::new_cuda(0).map_err(|error| {
                    NativeWhisperxError::Transcription(format!(
                        "failed to initialize Candle CUDA device 0 for translation: {error}"
                    ))
                })
            }
            #[cfg(not(feature = "cuda"))]
            {
                Err(NativeWhisperxError::InvalidConfig(
                    "translation requested CUDA but this binary was built without the `cuda` feature".to_string(),
                ))
            }
        }
        DevicePreference::Metal => {
            #[cfg(feature = "metal")]
            {
                candle_core::Device::new_metal(0).map_err(|error| {
                    NativeWhisperxError::Transcription(format!(
                        "failed to initialize Candle Metal device 0 for translation: {error}"
                    ))
                })
            }
            #[cfg(not(feature = "metal"))]
            {
                Err(NativeWhisperxError::InvalidConfig(
                    "translation requested Metal but this binary was built without the `metal` feature".to_string(),
                ))
            }
        }
    }
}

#[cfg(feature = "translation")]
pub(crate) fn resolve_translation_bundle(
    translation: &TranslationConfig,
) -> Result<TranslationBundlePaths, NativeWhisperxError> {
    if let Some(bundle) = &translation.model_bundle {
        return resolve_translation_bundle_paths(bundle, "explicit-bundle");
    }

    let model_id = translation
        .model_id
        .as_deref()
        .unwrap_or("Helsinki-NLP/opus-mt-de-en");
    if translation.model_cache_only {
        return resolve_cached_translation_model(model_id, translation.model_dir.as_deref())
            .ok_or_else(|| missing_translation_model_error(model_id, translation));
    }

    download_translation_model(model_id, translation.model_dir.as_deref())
}

#[cfg(feature = "translation")]
fn download_translation_model(
    model_id: &str,
    model_dir: Option<&Path>,
) -> Result<TranslationBundlePaths, NativeWhisperxError> {
    let mut downloader = model_runtime::HuggingFaceDownloader::new().progress(false);
    if let Some(model_dir) = model_dir {
        downloader = downloader.cache_dir(model_dir.to_path_buf());
    }
    let downloaded = downloader
        .download(&translation_model_spec(model_id))
        .map_err(|error| {
            NativeWhisperxError::Transcription(format!(
                "failed to download translation model `{model_id}`: {error}"
            ))
        })?;
    let model_dir = downloaded.model_dir().ok_or_else(|| {
        NativeWhisperxError::Transcription(format!(
            "translation model `{model_id}` resolved without a local model directory"
        ))
    })?;
    resolve_translation_bundle_paths(model_dir, "hugging-face-cache")
}

#[cfg(feature = "translation")]
fn resolve_cached_translation_model(
    model_id: &str,
    model_dir: Option<&Path>,
) -> Option<TranslationBundlePaths> {
    for root in hugging_face_cache_roots(model_dir) {
        for candidate in hf_cache_candidates(&root, model_id) {
            if let Ok(paths) = resolve_translation_bundle_paths(&candidate, "hugging-face-cache") {
                return Some(paths);
            }
        }
    }
    None
}

#[cfg(feature = "translation")]
fn resolve_cached_planned_translation_model(
    model_id: &str,
    model_dir: Option<&Path>,
) -> Option<TranslationBundlePaths> {
    for root in hugging_face_cache_roots(model_dir) {
        for candidate in hf_cache_candidates(&root, model_id).into_iter().skip(1) {
            if let Ok(paths) = resolve_translation_bundle_paths(&candidate, "hugging-face-cache") {
                return Some(paths);
            }
        }
    }
    None
}

#[cfg(feature = "translation")]
fn hugging_face_cache_roots(model_dir: Option<&Path>) -> Vec<PathBuf> {
    if let Some(model_dir) = model_dir {
        return vec![model_dir.to_path_buf()];
    }
    if let Some(home) = std::env::var_os("HF_HOME") {
        return vec![PathBuf::from(home).join("hub")];
    }
    std::env::var_os("HOME")
        .map(|home| vec![PathBuf::from(home).join(".cache/huggingface/hub")])
        .unwrap_or_default()
}

#[cfg(feature = "translation")]
fn hf_cache_candidates(root: &Path, model_id: &str) -> Vec<PathBuf> {
    let mut candidates = vec![root.to_path_buf(), root.join(model_id.replace('/', "--"))];
    let hf_repo_dir = root.join(format!("models--{}", model_id.replace('/', "--")));
    if let Ok(snapshot) = fs::read_to_string(hf_repo_dir.join("refs/main")) {
        candidates.push(hf_repo_dir.join("snapshots").join(snapshot.trim()));
    }
    if let Ok(entries) = fs::read_dir(hf_repo_dir.join("snapshots")) {
        for entry in entries.flatten() {
            candidates.push(entry.path());
        }
    }
    candidates
}

#[cfg(feature = "translation")]
fn resolve_translation_bundle_paths(
    root: &Path,
    source: &'static str,
) -> Result<TranslationBundlePaths, NativeWhisperxError> {
    let (model_weights, weight_format) = resolve_translation_weights(root)?;
    Ok(TranslationBundlePaths {
        root: root.to_path_buf(),
        config_json: resolve_translation_file(root, "config.json")?,
        generation_config_json: resolve_translation_file(root, "generation_config.json")?,
        source_spm: resolve_translation_file(root, "source.spm")?,
        target_spm: resolve_translation_file(root, "target.spm")?,
        vocab_json: resolve_translation_file(root, "vocab.json")?,
        model_weights,
        weight_format,
        source,
    })
}

#[cfg(feature = "translation")]
fn resolve_translation_file(root: &Path, file: &str) -> Result<PathBuf, NativeWhisperxError> {
    if let Ok(bundle) = model_runtime::ModelBundle::load(root) {
        if let Some(path) = bundle.file_path(file).filter(|path| path.exists()) {
            return Ok(path);
        }
    }
    let direct = root.join(file);
    if direct.exists() {
        return Ok(direct);
    }
    Err(NativeWhisperxError::Transcription(format!(
        "translation bundle `{}` is missing required file `{file}`",
        root.display()
    )))
}

#[cfg(feature = "translation")]
fn resolve_translation_weights(
    root: &Path,
) -> Result<(PathBuf, TranslationWeightFormat), NativeWhisperxError> {
    if let Ok(path) = resolve_translation_file(root, "model.safetensors") {
        return Ok((path, TranslationWeightFormat::Safetensors));
    }
    if let Some(path) = first_file_with_extension(root, "safetensors") {
        return Ok((path, TranslationWeightFormat::Safetensors));
    }
    if let Ok(path) = resolve_translation_file(root, "pytorch_model.bin") {
        return Ok((path, TranslationWeightFormat::Pytorch));
    }
    Err(NativeWhisperxError::Transcription(format!(
        "translation bundle `{}` is missing supported Marian weights: model.safetensors, *.safetensors, or pytorch_model.bin",
        root.display()
    )))
}

#[cfg(feature = "translation")]
fn first_file_with_extension(root: &Path, extension: &str) -> Option<PathBuf> {
    fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value == extension)
        })
}

#[cfg(feature = "translation")]
fn translation_model_spec(model_id: &str) -> model_runtime::HuggingFaceModelSpec {
    let mut spec = model_runtime::HuggingFaceModelSpec::new(
        model_id.to_string(),
        model_runtime::ModelTask::Custom("translation".to_string()),
    );
    spec.files = REQUIRED_TRANSLATION_FILES
        .iter()
        .copied()
        .map(model_runtime::ModelFileRequest::required)
        .chain(
            ["model.safetensors", "pytorch_model.bin"]
                .into_iter()
                .map(model_runtime::ModelFileRequest::optional),
        )
        .collect();
    spec
}

#[cfg(feature = "translation")]
fn missing_translation_model_error(
    model_id: &str,
    translation: &TranslationConfig,
) -> NativeWhisperxError {
    NativeWhisperxError::Transcription(format!(
        "failed to resolve translation model `{model_id}`; required files: {}; --model-dir={}; cache-only={}",
        REQUIRED_TRANSLATION_FILES.join(", "),
        translation
            .model_dir
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "<default huggingface cache>".to_string()),
        translation.model_cache_only
    ))
}

#[cfg(feature = "translation")]
fn read_marian_config(
    path: &Path,
) -> Result<candle_transformers::models::marian::Config, NativeWhisperxError> {
    let bytes = fs::read(path)?;
    parse_marian_config(&bytes)
}

#[cfg(feature = "translation")]
fn parse_marian_config(
    bytes: &[u8],
) -> Result<candle_transformers::models::marian::Config, NativeWhisperxError> {
    let mut value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(NativeWhisperxError::Json)?;
    if let Some(config) = value.as_object_mut() {
        config
            .entry("share_encoder_decoder_embeddings")
            .or_insert(serde_json::Value::Bool(true));
    }
    serde_json::from_value(value).map_err(NativeWhisperxError::Json)
}

#[cfg(feature = "translation")]
fn read_json_file<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, NativeWhisperxError> {
    let bytes = fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(NativeWhisperxError::Json)
}

#[cfg(all(test, feature = "translation"))]
mod tests {
    use super::*;

    fn legacy_marian_config() -> serde_json::Value {
        serde_json::json!({
            "vocab_size": 58101,
            "max_position_embeddings": 512,
            "encoder_layers": 6,
            "encoder_ffn_dim": 2048,
            "encoder_attention_heads": 8,
            "decoder_layers": 6,
            "decoder_ffn_dim": 2048,
            "decoder_attention_heads": 8,
            "use_cache": true,
            "is_encoder_decoder": true,
            "activation_function": "swish",
            "d_model": 512,
            "decoder_start_token_id": 58100,
            "scale_embedding": true,
            "pad_token_id": 58100,
            "eos_token_id": 0,
            "forced_eos_token_id": 0
        })
    }

    #[test]
    fn legacy_marian_config_uses_hugging_face_embedding_default() {
        let bytes = serde_json::to_vec(&legacy_marian_config()).expect("fixture JSON");

        let config = parse_marian_config(&bytes).expect("legacy Marian config");

        assert!(config.share_encoder_decoder_embeddings);
    }

    #[test]
    fn explicit_unshared_marian_embeddings_are_preserved() {
        let mut value = legacy_marian_config();
        value["share_encoder_decoder_embeddings"] = serde_json::Value::Bool(false);
        let bytes = serde_json::to_vec(&value).expect("fixture JSON");

        let config = parse_marian_config(&bytes).expect("explicit Marian config");

        assert!(!config.share_encoder_decoder_embeddings);
    }
}
