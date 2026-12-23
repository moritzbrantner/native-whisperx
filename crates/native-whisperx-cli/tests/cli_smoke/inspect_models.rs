//! `inspect-models` output.

use std::fs;

use assert_cmd::Command;
use predicates::prelude::*;

use crate::support::{q8_bundle_without, Q8_BUNDLE_FILES};

#[test]
fn inspect_models_prints_request_shape() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args([
            "inspect-models",
            "--whisper-bundle",
            "models/whisper",
            "--alignment-bundle",
            "models/wav2vec2",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("candleWhisper"))
        .stdout(predicate::str::contains("\"computeType\": \"automatic\""))
        .stdout(predicate::str::contains("models/wav2vec2"));
}

#[test]
fn inspect_models_prints_native_compute_type() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args([
            "inspect-models",
            "--whisper-bundle",
            "models/whisper",
            "--compute-type",
            "fp16",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"computeType\": \"fp16\""));
}

#[test]
fn inspect_models_reports_ready_q8_bundle_without_loading_weights() {
    let bundle = q8_bundle_without(&[]);

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    let output = command
        .args([
            "inspect-models",
            "--device",
            "cpu",
            "--compute-type",
            "int8",
            "--whisper-bundle",
        ])
        .arg(bundle.path())
        .arg("--no-align")
        .output()
        .expect("Q8 inspection should run");

    assert!(
        output.status.success(),
        "Q8 inspection failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("Q8 inspection JSON");
    assert!(json.get("request").is_some());
    assert_eq!(
        json["q8BundleInspection"]["bundle"].as_str(),
        bundle.path().to_str()
    );
    assert_eq!(json["q8BundleInspection"]["ready"], true);
    assert_eq!(json["q8BundleInspection"]["weightsLoaded"], false);
    let required = json["q8BundleInspection"]["requiredFiles"]
        .as_array()
        .expect("required Q8 files");
    assert_eq!(required.len(), 5);
    assert!(required.iter().all(|file| file["present"] == true));
    assert_eq!(
        fs::metadata(bundle.path().join("model.q8_0.gguf"))
            .expect("Q8 weights metadata")
            .len(),
        0
    );
}

#[test]
fn inspect_models_prints_not_ready_q8_status_and_every_missing_file() {
    let bundle = tempfile::tempdir().expect("empty Q8 bundle tempdir");
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    let output = command
        .args([
            "inspect-models",
            "--compute-type",
            "int8",
            "--whisper-bundle",
        ])
        .arg(bundle.path())
        .arg("--no-align")
        .output()
        .expect("missing Q8 inspection should run");

    assert!(!output.status.success());
    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("not-ready Q8 inspection JSON");
    assert!(json.get("request").is_none());
    assert_eq!(json["q8BundleInspection"]["ready"], false);
    assert_eq!(json["q8BundleInspection"]["weightsLoaded"], false);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--device cpu is required"));
    assert!(stderr.contains("--device auto is not supported"));
    for name in Q8_BUNDLE_FILES {
        assert!(stderr.contains(name), "stderr missing {name}: {stderr}");
    }
}

#[test]
fn inspect_models_q8_requires_explicit_cpu_device() {
    let bundle = q8_bundle_without(&[]);
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args([
            "inspect-models",
            "--compute-type",
            "int8",
            "--whisper-bundle",
        ])
        .arg(bundle.path())
        .arg("--no-align")
        .assert()
        .failure()
        .stderr(predicate::str::contains("--device cpu is required"))
        .stderr(predicate::str::contains("--device auto is not supported"));
}

#[test]
fn inspect_models_shows_alignment_enabled_by_default() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["inspect-models", "--whisper-bundle", "models/whisper"])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"enabled\": true"))
        .stdout(predicate::str::contains("facebook/wav2vec2-base-960h"));
}

#[test]
fn inspect_models_no_align_maps_to_disabled_alignment() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args([
            "inspect-models",
            "--whisper-bundle",
            "models/whisper",
            "--no-align",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"enabled\": false"));
}

#[test]
fn inspect_models_maps_model_cache_to_native_asr() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args([
            "inspect-models",
            "--model",
            "tiny.en",
            "--model-dir",
            "models",
            "--model-cache-only",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "\"modelId\": \"openai/whisper-tiny.en\"",
        ))
        .stdout(predicate::str::contains("\"modelDir\": \"models\""))
        .stdout(predicate::str::contains("\"modelCacheOnly\": true"));
}

#[test]
fn inspect_models_prints_translation_section_when_requested() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args([
            "inspect-models",
            "--translation-model",
            "Helsinki-NLP/opus-mt-de-en",
            "--model-dir",
            "models",
            "--model-cache-only",
            "--translation-target-language",
            "en",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"translation\""))
        .stdout(predicate::str::contains(
            "\"modelId\": \"Helsinki-NLP/opus-mt-de-en\"",
        ))
        .stdout(predicate::str::contains("\"targetLanguage\": \"en\""))
        .stdout(predicate::str::contains("\"modelDir\": \"models\""))
        .stdout(predicate::str::contains("\"modelCacheOnly\": true"));
}

#[test]
fn inspect_models_parses_translation_model_underscore_alias() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["inspect-models", "--translation_model", "opus-mt-de-en"])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"translation\""))
        .stdout(predicate::str::contains(
            "\"modelId\": \"Helsinki-NLP/opus-mt-de-en\"",
        ));
}

#[test]
fn inspect_models_native_diarization_defaults_to_native_model() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args([
            "inspect-models",
            "--speaker_embedding_bundle",
            "models/speakers",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "\"modelId\": \"native-spectral-speaker-baseline\"",
        ));
}

#[test]
fn inspect_models_maps_strict_contained_speaker_assignment_policy() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args([
            "inspect-models",
            "--speaker_embedding_bundle",
            "models/speakers",
            "--speaker-assignment-policy",
            "strict-contained",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "\"assignmentPolicy\": \"strictContained\"",
        ));
}
