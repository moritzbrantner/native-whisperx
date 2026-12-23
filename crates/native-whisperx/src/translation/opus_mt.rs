//! Marian/OPUS-MT execution. Transitional: its reusable owner is undecided (#254).

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use candle_core::IndexOp;

use super::opus_mt_bundle::{
    download_translation_model, missing_translation_model_error,
    resolve_cached_planned_translation_model, resolve_translation_bundle, TranslationBundlePaths,
    TranslationWeightFormat,
};
use super::{
    legacy_pickle, SegmentTranslationProvider, SegmentTranslator, TranslationLeg,
    TranslationModelError, TranslationRunOptions,
};
use crate::config::{
    DevicePreference, NativeOpusMtTranslationProviderConfig, NativeWhisperxConfig,
    NativeWhisperxError, TranslationConfig,
};
use crate::workflow::{TranscriptionProgressEvent, TranscriptionProgressTask};

pub(crate) struct MarianSegmentTranslator {
    model_id: String,
    model_source: &'static str,
    source_tokenizer: sentencepiece_rs::SentencePieceProcessor,
    target_tokenizer: sentencepiece_rs::SentencePieceProcessor,
    vocabulary: MarianVocabulary,
    config: candle_transformers::models::marian::Config,
    model: candle_transformers::models::marian::MTModel,
    device: candle_core::Device,
}

struct MarianVocabulary {
    piece_to_id: HashMap<String, u32>,
    id_to_piece: Vec<String>,
    unknown_id: u32,
}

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

impl MarianSegmentTranslator {
    pub(crate) fn from_config(config: &NativeWhisperxConfig) -> Result<Self, NativeWhisperxError> {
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
pub struct NativeOpusMtTranslationProvider {
    config: NativeOpusMtTranslationProviderConfig,
    models: HashMap<String, MarianSegmentTranslator>,
    active_model_id: Option<String>,
}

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

fn candle_translation_error(error: candle_core::Error) -> NativeWhisperxError {
    NativeWhisperxError::Transcription(format!("Marian translation failed: {error}"))
}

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

fn read_marian_config(
    path: &Path,
) -> Result<candle_transformers::models::marian::Config, NativeWhisperxError> {
    let bytes = fs::read(path)?;
    parse_marian_config(&bytes)
}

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

fn read_json_file<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, NativeWhisperxError> {
    let bytes = fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(NativeWhisperxError::Json)
}

#[cfg(test)]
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
