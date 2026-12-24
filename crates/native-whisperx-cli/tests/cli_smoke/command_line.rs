//! Top-level behaviour, packaging and import.

use std::path::Path;
use std::process::Command as ProcessCommand;

use assert_cmd::Command;
use predicates::prelude::*;

use crate::support::command_stdout;

#[test]
fn default_cli_packaging_includes_release_runtime_paths() {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let output = ProcessCommand::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--locked",
            "--offline",
            "--manifest-path",
        ])
        .arg(manifest)
        .output()
        .expect("cargo metadata should run");
    assert!(
        output.status.success(),
        "cargo metadata should describe default CLI packaging: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let metadata: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("cargo metadata json");
    let features = metadata["packages"]
        .as_array()
        .and_then(|packages| {
            packages
                .iter()
                .find(|package| package["name"] == "native-whisperx-cli")
        })
        .and_then(|package| package["features"].as_object())
        .expect("native-whisperx-cli features");
    // Expand `default` through local feature groups such as `standard`.
    let mut default_features = std::collections::BTreeSet::new();
    let mut pending = vec!["default".to_string()];
    while let Some(feature) = pending.pop() {
        for enabled in features
            .get(&feature)
            .and_then(|value| value.as_array())
            .into_iter()
            .flatten()
            .filter_map(|value| value.as_str())
        {
            if default_features.insert(enabled.to_string()) && features.contains_key(enabled) {
                pending.push(enabled.to_string());
            }
        }
    }
    let includes = |feature: &str| default_features.contains(feature);

    for feature in ["pyannote-vad", "pyannote-diarization", "translation"] {
        assert!(
            includes(feature),
            "default native-whisperx-cli packaging should include {feature} code paths"
        );
    }

    for feature in ["cuda", "metal", "whisperx-compat"] {
        assert!(
            !includes(feature),
            "default native-whisperx-cli packaging should not force {feature}"
        );
    }
}

#[test]
fn imports_whisperx_fixture_to_stdout() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/whisperx-parity-sample.json");
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("import-whisperx")
        .arg(fixture)
        .assert()
        .success()
        .stdout(predicate::str::contains("hello world second speaker"));
}

#[test]
fn top_level_help_lists_underscore_aliases() {
    let help = command_stdout(["input.wav", "--help"]);
    for expected in [
        "--output_format",
        "--align_model",
        "--vad_method",
        "--vad_model_bundle",
        "--vad_model_file",
        "--translation_model",
        "--translation_bundle",
        "--translation_source_language",
        "--translation_target_language",
        "--translation_max_new_tokens",
        "--hf_token",
        "--max_line_width",
    ] {
        assert!(help.contains(expected), "help should contain `{expected}`");
    }
}

#[test]
fn top_level_help_lists_parity_fixtures() {
    let help = command_stdout(["--help"]);
    assert!(help.contains("live-transcribe"));
    assert!(help.contains("parity-fixtures"));
    assert!(help.contains("parity-bench"));
    assert!(help.contains("parity-summary"));
    assert!(help.contains("parity-preflight"));
    assert!(help.contains("parity-goldens"));
}

#[test]
fn runtime_version_short_flag_works() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("-P")
        .assert()
        .success()
        .stdout(predicate::str::contains("Rust runtime"));
}

#[test]
fn top_level_input_uses_transcribe_shape() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["input.wav", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("native-json"))
        .stdout(predicate::str::contains("--whisper-bundle"));
}
