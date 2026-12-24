//! Finds or downloads the files of one OPUS-MT model.

use std::fs;
use std::path::{Path, PathBuf};

use super::translation_model_id;
use crate::config::{NativeWhisperxError, TranslationConfig};
use crate::model_cache::{hugging_face_hub_cache, model_dir_candidates};

pub(crate) const REQUIRED_TRANSLATION_FILES: &[&str] = &[
    "config.json",
    "generation_config.json",
    "source.spm",
    "target.spm",
    "vocab.json",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TranslationWeightFormat {
    Safetensors,
    Pytorch,
}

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

pub(crate) fn resolve_translation_bundle(
    translation: &TranslationConfig,
) -> Result<TranslationBundlePaths, NativeWhisperxError> {
    if let Some(bundle) = &translation.model_bundle {
        return resolve_translation_bundle_paths(bundle, "explicit-bundle");
    }

    let model_id = translation_model_id(translation);
    if translation.model_cache_only {
        return resolve_cached_translation_model(model_id, translation.model_dir.as_deref())
            .ok_or_else(|| missing_translation_model_error(model_id, translation));
    }

    download_translation_model(model_id, translation.model_dir.as_deref())
}

pub(crate) fn download_translation_model(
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

fn resolve_cached_translation_model(
    model_id: &str,
    model_dir: Option<&Path>,
) -> Option<TranslationBundlePaths> {
    first_translation_bundle(model_dir_candidates(&model_root(model_dir)?, model_id))
}

/// Like the cached lookup, but ignores a model lying directly in the root: a
/// plan needs exactly `model_id`, and such a directory does not name its model.
pub(crate) fn resolve_cached_planned_translation_model(
    model_id: &str,
    model_dir: Option<&Path>,
) -> Option<TranslationBundlePaths> {
    first_translation_bundle(
        model_dir_candidates(&model_root(model_dir)?, model_id)
            .into_iter()
            .skip(1),
    )
}

fn first_translation_bundle(
    candidates: impl IntoIterator<Item = PathBuf>,
) -> Option<TranslationBundlePaths> {
    candidates
        .into_iter()
        .find_map(|path| resolve_translation_bundle_paths(&path, "hugging-face-cache").ok())
}

/// An explicit `model_dir` replaces the shared Hugging Face cache.
fn model_root(model_dir: Option<&Path>) -> Option<PathBuf> {
    model_dir
        .map(Path::to_path_buf)
        .or_else(hugging_face_hub_cache)
}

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

pub(crate) fn missing_translation_model_error(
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

#[cfg(test)]
mod tests {
    use super::*;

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

    #[cfg(feature = "translation")]
    #[test]
    fn a_run_without_a_model_id_resolves_the_model_its_progress_names() {
        let temp = tempfile::tempdir().unwrap();
        let translation = TranslationConfig {
            enabled: true,
            model_id: None,
            model_dir: Some(temp.path().to_path_buf()),
            model_cache_only: true,
            ..TranslationConfig::default()
        };

        let error = resolve_translation_bundle(&translation)
            .expect_err("an empty cache must fail without downloading");

        assert_eq!(
            translation_model_id(&translation),
            "Helsinki-NLP/opus-mt-de-en"
        );
        assert!(error.to_string().contains("Helsinki-NLP/opus-mt-de-en"));
    }
}
