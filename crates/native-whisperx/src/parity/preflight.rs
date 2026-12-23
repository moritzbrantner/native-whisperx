//! Reports which local resources a parity manifest still needs before it can run.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

use super::fixture_suite::resolve_fixture_case_paths;
use crate::config::{
    resolve_automatic_workflow_selection, DiarizationConfig, InputSource, NativeWhisperxConfig,
    ParityFixtureCase, ParityFixtureSuite, ParityPreflightCaseReport, ParityPreflightReport,
    VadMethod,
};
use crate::native_vad::{PYANNOTE_SEGMENTATION_MODEL_FILE, SILERO_VAD_MODEL_FILE};

pub fn run_parity_preflight(
    suite: ParityFixtureSuite,
    manifest: PathBuf,
    root: PathBuf,
    whisperx_command: PathBuf,
    model_dir: PathBuf,
    require_expected: bool,
    include_non_gating: bool,
) -> ParityPreflightReport {
    if !cfg!(feature = "whisperx-compat") {
        let message = "Python WhisperX parity preflight is unavailable because the `whisperx-compat` feature is disabled; rebuild with `--features whisperx-compat`".to_string();
        let cases = suite
            .fixtures
            .iter()
            .map(|fixture| ParityPreflightCaseReport {
                name: fixture.name.clone(),
                gating: fixture.gating,
                passed: false,
                missing: vec![message.clone()],
                warnings: Vec::new(),
            })
            .collect();
        return ParityPreflightReport {
            passed: false,
            manifest,
            root,
            whisperx_command,
            model_dir,
            source_checkout_tag: None,
            cases,
        };
    }

    let verified_baseline = load_verified_compatibility_baseline(&manifest);
    let source_checkout_tag = whisperx_source_checkout_tag();
    let source_checkout_ok = verified_baseline.as_ref().is_ok_and(|baseline| {
        source_checkout_tag.as_deref() == Some(format!("v{baseline}").as_str())
    });
    let whisperx_version_result = verified_baseline
        .as_deref()
        .ok()
        .map(|baseline| check_whisperx_version(&whisperx_command, baseline));
    let model_dir_ok = model_dir.exists();

    let mut cases = Vec::with_capacity(suite.fixtures.len());
    for fixture in suite.fixtures {
        let fixture = resolve_fixture_case_paths(fixture, Some(&root));
        let enforce = fixture.gating || include_non_gating;
        let mut missing = Vec::new();
        let mut warnings = Vec::new();

        push_preflight_check(
            enforce,
            &mut missing,
            &mut warnings,
            verified_baseline.is_ok(),
            || {
                verified_baseline
                    .as_ref()
                    .err()
                    .cloned()
                    .unwrap_or_else(|| {
                        "verified compatibility baseline policy is invalid".to_string()
                    })
            },
        );
        if let Ok(baseline) = &verified_baseline {
            let expected_tag = format!("v{baseline}");
            push_preflight_check(
                enforce,
                &mut missing,
                &mut warnings,
                source_checkout_ok,
                || match source_checkout_tag.as_deref() {
                    Some(tag) => format!(
                        ".audio-tools/whisperx-src is not exact tag {expected_tag} (found {tag})"
                    ),
                    None => {
                        ".audio-tools/whisperx-src is missing or not at an exact tag".to_string()
                    }
                },
            );
            push_preflight_check(
                enforce,
                &mut missing,
                &mut warnings,
                whisperx_version_result
                    .as_ref()
                    .is_some_and(|result| result.is_ok()),
                || {
                    whisperx_version_result
                        .as_ref()
                        .and_then(|result| result.as_ref().err())
                        .cloned()
                        .unwrap_or_else(|| "whisperx command failed --version".to_string())
                },
            );
        }
        push_preflight_check(enforce, &mut missing, &mut warnings, model_dir_ok, || {
            format!("model directory {} does not exist", model_dir.display())
        });
        push_preflight_check(
            enforce,
            &mut missing,
            &mut warnings,
            fixture.input.exists(),
            || format!("input {} does not exist", fixture.input.display()),
        );
        if let Some(wrapper) = &fixture.whisperx.command_wrapper {
            push_preflight_check(
                enforce,
                &mut missing,
                &mut warnings,
                wrapper.is_file(),
                || {
                    format!(
                        "WhisperX command wrapper {} does not exist",
                        wrapper.display()
                    )
                },
            );
        }

        if let Some(error) = automatic_resource_preflight_error(&fixture, &model_dir) {
            push_preflight_check(enforce, &mut missing, &mut warnings, false, || error);
        }

        if require_expected {
            if let Some(expected_json) = &fixture.expected_json {
                push_preflight_check(
                    enforce,
                    &mut missing,
                    &mut warnings,
                    expected_json.exists(),
                    || format!("expected JSON {} does not exist", expected_json.display()),
                );
            }
            for expected_output in &fixture.expected_outputs {
                push_preflight_check(
                    enforce,
                    &mut missing,
                    &mut warnings,
                    expected_output.path.exists(),
                    || {
                        format!(
                            "expected {:?} output {} does not exist",
                            expected_output.format,
                            expected_output.path.display()
                        )
                    },
                );
            }
        }

        for env_name in preflight_required_hf_token_envs(&fixture) {
            push_preflight_check(
                enforce,
                &mut missing,
                &mut warnings,
                std::env::var_os(env_name).is_some(),
                || format!("environment variable {env_name} is not set"),
            );
        }

        if fixture.translation.enabled {
            if let Some(model_bundle) = &fixture.translation.model_bundle {
                push_preflight_check(
                    enforce,
                    &mut missing,
                    &mut warnings,
                    model_bundle.exists(),
                    || {
                        format!(
                            "translation bundle {} does not exist",
                            model_bundle.display()
                        )
                    },
                );
            }
        }

        if preflight_case_needs_onnx_runtime(&fixture) {
            push_preflight_check(
                enforce,
                &mut missing,
                &mut warnings,
                env_path_exists("ORT_DYLIB_PATH"),
                || "ORT_DYLIB_PATH is not set to an existing file".to_string(),
            );
        }

        if fixture.vad.enabled
            && matches!(fixture.vad.method, VadMethod::Silero | VadMethod::Pyannote)
        {
            if let Some(model_bundle) = &fixture.vad.model_bundle {
                let vad_label = match fixture.vad.method {
                    VadMethod::Silero => "Silero",
                    VadMethod::Pyannote => "pyannote",
                    VadMethod::Energy => "energy",
                };
                push_preflight_check(
                    enforce,
                    &mut missing,
                    &mut warnings,
                    model_bundle.exists(),
                    || {
                        format!(
                            "{vad_label} VAD bundle {} does not exist",
                            model_bundle.display()
                        )
                    },
                );
                let model_file =
                    fixture
                        .vad
                        .model_file
                        .as_deref()
                        .unwrap_or(match fixture.vad.method {
                            VadMethod::Silero => SILERO_VAD_MODEL_FILE,
                            VadMethod::Pyannote => PYANNOTE_SEGMENTATION_MODEL_FILE,
                            VadMethod::Energy => "",
                        });
                if model_bundle.is_dir() || fixture.vad.model_file.is_some() {
                    let model_path = model_bundle.join(model_file);
                    push_preflight_check(
                        enforce,
                        &mut missing,
                        &mut warnings,
                        model_path.exists(),
                        || {
                            format!(
                                "{vad_label} VAD model {} does not exist",
                                model_path.display()
                            )
                        },
                    );
                }
            } else {
                push_preflight_check(
                    enforce,
                    &mut missing,
                    &mut warnings,
                    false,
                    || match fixture.vad.method {
                        VadMethod::Silero => "Silero VAD modelBundle is not set".to_string(),
                        VadMethod::Pyannote => "pyannote VAD modelBundle is not set".to_string(),
                        VadMethod::Energy => "energy VAD modelBundle is not set".to_string(),
                    },
                );
            }
        }

        if let Some(model_bundle) = &fixture.diarization.speaker_embedding_model_bundle {
            push_preflight_check(
                enforce,
                &mut missing,
                &mut warnings,
                model_bundle.exists(),
                || {
                    format!(
                        "speaker embedding bundle {} does not exist",
                        model_bundle.display()
                    )
                },
            );
            if let Some(model_file) = &fixture.diarization.speaker_embedding_model_file {
                let model_path = model_bundle.join(model_file);
                push_preflight_check(
                    enforce,
                    &mut missing,
                    &mut warnings,
                    model_path.exists(),
                    || {
                        format!(
                            "speaker embedding model {} does not exist",
                            model_path.display()
                        )
                    },
                );
            }
        }
        if let Some(model_bundle) = &fixture.diarization.model_bundle {
            push_preflight_check(
                enforce,
                &mut missing,
                &mut warnings,
                model_bundle.exists(),
                || {
                    format!(
                        "diarization model bundle {} does not exist",
                        model_bundle.display()
                    )
                },
            );
            for (label, file) in [
                (
                    "diarization manifest",
                    fixture
                        .diarization
                        .manifest_file
                        .as_deref()
                        .unwrap_or("pyannote_diarization_manifest.json"),
                ),
                (
                    "diarization segmentation model",
                    fixture
                        .diarization
                        .segmentation_model_file
                        .as_deref()
                        .unwrap_or(PYANNOTE_SEGMENTATION_MODEL_FILE),
                ),
                (
                    "diarization embedding model",
                    fixture
                        .diarization
                        .embedding_model_file
                        .as_deref()
                        .unwrap_or("embedding.onnx"),
                ),
                (
                    "diarization PLDA transform",
                    fixture
                        .diarization
                        .plda_transform_file
                        .as_deref()
                        .unwrap_or("plda_transform.json"),
                ),
                (
                    "diarization PLDA model",
                    fixture
                        .diarization
                        .plda_model_file
                        .as_deref()
                        .unwrap_or("plda_model.json"),
                ),
                (
                    "diarization clustering config",
                    fixture
                        .diarization
                        .clustering_config_file
                        .as_deref()
                        .unwrap_or("clustering.json"),
                ),
            ] {
                let artifact = model_bundle.join(file);
                push_preflight_check(
                    enforce,
                    &mut missing,
                    &mut warnings,
                    artifact.exists(),
                    || format!("{label} {} does not exist", artifact.display()),
                );
            }
        }

        cases.push(ParityPreflightCaseReport {
            name: fixture.name,
            gating: fixture.gating,
            passed: missing.is_empty(),
            missing,
            warnings,
        });
    }

    let passed = cases.iter().all(|case| case.passed);
    ParityPreflightReport {
        passed,
        manifest,
        root,
        whisperx_command,
        model_dir,
        source_checkout_tag,
        cases,
    }
}

fn automatic_resource_preflight_error(
    fixture: &ParityFixtureCase,
    model_dir: &Path,
) -> Option<String> {
    let automatic_vad = fixture.vad.selection.is_automatic() && fixture.vad.model_bundle.is_none();
    let automatic_diarization = fixture.diarization.enabled
        && fixture.diarization.model_selection.is_automatic()
        && fixture.diarization.model_bundle.is_none();
    if !automatic_vad && !automatic_diarization {
        return None;
    }

    let mut asr = fixture.native_asr.clone();
    if asr.model_dir.is_none() {
        asr.model_dir = Some(model_dir.to_path_buf());
    }
    let mut alignment = fixture.alignment.clone();
    if alignment.model_dir.is_none() {
        alignment.model_dir = Some(model_dir.to_path_buf());
    }
    let config = NativeWhisperxConfig {
        input: InputSource::Path {
            path: fixture.input.clone(),
        },
        asr,
        translation: fixture.translation.clone(),
        vad: fixture.vad.clone(),
        alignment,
        diarization: fixture.diarization.clone(),
        output: fixture.output.clone(),
    };
    resolve_automatic_workflow_selection(&config)
        .err()
        .map(|error| error.to_string())
}

fn preflight_required_hf_token_envs(fixture: &ParityFixtureCase) -> Vec<&str> {
    let mut envs = Vec::new();
    push_diarization_hf_token_env(&mut envs, &fixture.diarization);
    if let Some(diarization) = &fixture.whisperx_diarization {
        push_diarization_hf_token_env(&mut envs, diarization);
        if diarization.enabled && diarization.hf_token.is_none() {
            if let Some(env) = fixture.whisperx.hf_token_env.as_deref() {
                envs.push(env);
            }
        }
    } else if fixture.whisperx.diarize {
        if let Some(env) = fixture.whisperx.hf_token_env.as_deref() {
            envs.push(env);
        }
    }
    envs.sort_unstable();
    envs.dedup();
    envs
}

fn push_diarization_hf_token_env<'a>(envs: &mut Vec<&'a str>, diarization: &'a DiarizationConfig) {
    if diarization.enabled && diarization.hf_token.is_none() {
        if let Some(env) = diarization.hf_token_env.as_deref() {
            envs.push(env);
        }
    }
}

fn preflight_case_needs_onnx_runtime(fixture: &ParityFixtureCase) -> bool {
    let vad_uses_onnx = fixture.vad.enabled
        && matches!(fixture.vad.method, VadMethod::Silero | VadMethod::Pyannote);
    let diarization_uses_onnx = fixture.diarization.enabled
        && (fixture.diarization.model_bundle.is_some()
            || fixture.diarization.speaker_embedding_model_bundle.is_some());
    vad_uses_onnx || diarization_uses_onnx
}

fn push_preflight_check<F>(
    enforce: bool,
    missing: &mut Vec<String>,
    warnings: &mut Vec<String>,
    passed: bool,
    message: F,
) where
    F: FnOnce() -> String,
{
    if passed {
        return;
    }
    if enforce {
        missing.push(message());
    } else {
        warnings.push(message());
    }
}

fn whisperx_source_checkout_tag() -> Option<String> {
    let output = Command::new("git")
        .args([
            "-C",
            ".audio-tools/whisperx-src",
            "describe",
            "--tags",
            "--exact-match",
            "HEAD",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WhisperxVersionPolicy {
    schema_version: u64,
    verified_compatibility_baseline: String,
    #[serde(rename = "upstreamPackage")]
    _upstream_package: String,
}

fn load_verified_compatibility_baseline(manifest: &Path) -> Result<String, String> {
    let policy_path = manifest
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("whisperx-version.json");
    let contents = fs::read_to_string(&policy_path).map_err(|error| {
        format!(
            "could not read compatibility policy {}: {error}",
            policy_path.display()
        )
    })?;
    let policy: WhisperxVersionPolicy = serde_json::from_str(&contents).map_err(|error| {
        format!(
            "could not parse compatibility policy {}: {error}",
            policy_path.display()
        )
    })?;
    if policy.schema_version != 1 {
        return Err("compatibility policy must declare schemaVersion 1".to_string());
    }
    if !is_release_version(&policy.verified_compatibility_baseline) {
        return Err(format!(
            "compatibility policy contains unsupported verifiedCompatibilityBaseline {:?}",
            policy.verified_compatibility_baseline
        ));
    }
    Ok(policy.verified_compatibility_baseline)
}

fn check_whisperx_version(command: &Path, expected_version: &str) -> Result<(), String> {
    if !command.exists() {
        return Err(format!(
            "whisperx command {} does not exist",
            command.display()
        ));
    }
    let output = Command::new(command)
        .arg("--version")
        .output()
        .map_err(|error| format!("failed to run {} --version: {error}", command.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!(
            "{} --version exited with status {}{}",
            command.display(),
            output.status,
            if stderr.is_empty() {
                String::new()
            } else {
                format!(": {stderr}")
            }
        ));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let reported_version = stdout
        .lines()
        .chain(stderr.lines())
        .find_map(parse_whisperx_version_line)
        .ok_or_else(|| {
            format!(
                "{} --version did not report a version as `whisperx <version>`",
                command.display()
            )
        })?;
    if reported_version == expected_version {
        Ok(())
    } else {
        Err(format!(
            "whisperx command {} reported version {reported_version}, expected {expected_version}",
            command.display()
        ))
    }
}

fn parse_whisperx_version_line(line: &str) -> Option<&str> {
    let mut parts = line.split_whitespace();
    let command = parts.next()?;
    let version = parts.next()?;
    if !command.eq_ignore_ascii_case("whisperx")
        || parts.next().is_some()
        || !is_release_version(version)
    {
        return None;
    }
    Some(version)
}

fn is_release_version(version: &str) -> bool {
    !version.is_empty()
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn env_path_exists(name: &str) -> bool {
    std::env::var_os(name)
        .map(PathBuf::from)
        .is_some_and(|path| path.exists())
}

#[cfg(all(test, feature = "whisperx-compat"))]
mod tests {
    use super::*;
    use crate::config::{
        ConfigSelection, ExpectedOutputFile, OutputComparisonMode, OutputFormat, VadConfig,
    };
    use crate::parity::test_support::minimal_fixture;

    #[test]
    fn preflight_resolves_relative_manifest_paths_under_root() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path();
        fs::create_dir_all(root.join("audio")).expect("audio");
        fs::create_dir_all(root.join("models")).expect("models");
        fs::write(root.join("audio/input.wav"), b"audio").expect("input");

        let report = run_parity_preflight(
            ParityFixtureSuite {
                fixtures: vec![minimal_fixture("case", true, "audio/input.wav")],
                multi_input_fixtures: Vec::new(),
            },
            root.join("fixtures.json"),
            root.to_path_buf(),
            PathBuf::from("/bin/true"),
            root.join("models"),
            false,
            false,
        );

        assert!(!report.cases[0]
            .missing
            .iter()
            .any(|missing| missing.contains("input")));
    }

    #[test]
    fn preflight_reports_missing_input() {
        let temp = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(temp.path().join("models")).expect("models");

        let report = run_parity_preflight(
            ParityFixtureSuite {
                fixtures: vec![minimal_fixture("case", true, "audio/missing.wav")],
                multi_input_fixtures: Vec::new(),
            },
            temp.path().join("fixtures.json"),
            temp.path().to_path_buf(),
            PathBuf::from("/bin/true"),
            temp.path().join("models"),
            false,
            false,
        );

        assert!(!report.cases[0].passed);
        assert!(report.cases[0]
            .missing
            .iter()
            .any(|missing| missing.contains("audio/missing.wav")));
    }

    #[test]
    fn preflight_reports_every_missing_automatic_pyannote_resource() {
        let temp = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(temp.path().join("audio")).expect("audio");
        fs::create_dir_all(temp.path().join("models")).expect("models");
        fs::write(temp.path().join("audio/input.wav"), b"audio").expect("input");
        let mut fixture = minimal_fixture("case", true, "audio/input.wav");
        fixture.vad = VadConfig {
            selection: ConfigSelection::Automatic,
            ..VadConfig::default()
        };
        fixture.diarization = DiarizationConfig {
            enabled: true,
            model_selection: ConfigSelection::Automatic,
            ..DiarizationConfig::default()
        };

        let report = run_parity_preflight(
            ParityFixtureSuite {
                fixtures: vec![fixture],
                multi_input_fixtures: Vec::new(),
            },
            temp.path().join("fixtures.json"),
            temp.path().to_path_buf(),
            PathBuf::from("/bin/true"),
            temp.path().join("models"),
            false,
            false,
        );

        let missing = &report.cases[0].missing;
        assert!(missing.iter().any(|message| {
            message.contains("automatic pyannote VAD `pyannote/segmentation-3.0`")
        }));
        assert!(missing.iter().any(|message| {
            message.contains(
                "automatic pyannote diarization `pyannote/speaker-diarization-community-1`",
            )
        }));
    }

    #[test]
    fn preflight_reports_missing_expected_output_when_required() {
        let temp = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(temp.path().join("audio")).expect("audio");
        fs::create_dir_all(temp.path().join("models")).expect("models");
        fs::write(temp.path().join("audio/input.wav"), b"audio").expect("input");
        let mut fixture = minimal_fixture("case", true, "audio/input.wav");
        fixture.expected_outputs.push(ExpectedOutputFile {
            format: OutputFormat::Srt,
            path: PathBuf::from("expected/missing.srt"),
            comparison: OutputComparisonMode::Exact,
            gating: true,
        });

        let report = run_parity_preflight(
            ParityFixtureSuite {
                fixtures: vec![fixture],
                multi_input_fixtures: Vec::new(),
            },
            temp.path().join("fixtures.json"),
            temp.path().to_path_buf(),
            PathBuf::from("/bin/true"),
            temp.path().join("models"),
            true,
            false,
        );

        assert!(report.cases[0]
            .missing
            .iter()
            .any(|missing| missing.contains("expected/missing.srt")));
    }

    #[test]
    fn preflight_ignores_missing_non_gating_resources_unless_included() {
        let temp = tempfile::tempdir().expect("tempdir");
        let suite = ParityFixtureSuite {
            fixtures: vec![minimal_fixture("case", false, "audio/missing.wav")],
            multi_input_fixtures: Vec::new(),
        };

        let ignored = run_parity_preflight(
            suite.clone(),
            temp.path().join("fixtures.json"),
            temp.path().to_path_buf(),
            PathBuf::from("/bin/true"),
            temp.path().join("models"),
            false,
            false,
        );
        assert!(ignored.passed);
        assert!(ignored.cases[0].missing.is_empty());
        assert!(!ignored.cases[0].warnings.is_empty());

        let included = run_parity_preflight(
            suite,
            temp.path().join("fixtures.json"),
            temp.path().to_path_buf(),
            PathBuf::from("/bin/true"),
            temp.path().join("models"),
            false,
            true,
        );
        assert!(!included.passed);
        assert!(!included.cases[0].missing.is_empty());
    }

    #[test]
    fn preflight_reports_missing_onnx_runtime_for_onnx_diarization() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path();
        fs::create_dir_all(root.join("audio")).expect("audio");
        fs::create_dir_all(root.join("models/diarization")).expect("diarization model bundle");
        fs::create_dir_all(root.join("models")).expect("models");
        fs::write(root.join("audio/input.wav"), b"audio").expect("input");
        for file in [
            "pyannote_diarization_manifest.json",
            "segmentation.onnx",
            "embedding.onnx",
            "plda_transform.json",
            "plda_model.json",
            "clustering.json",
        ] {
            fs::write(root.join("models/diarization").join(file), b"model").expect(file);
        }
        let mut fixture = minimal_fixture("case", true, "audio/input.wav");
        fixture.diarization = DiarizationConfig {
            enabled: true,
            model_bundle: Some(PathBuf::from("models/diarization")),
            ..DiarizationConfig::default()
        };
        let previous_ort = std::env::var_os("ORT_DYLIB_PATH");
        std::env::set_var("ORT_DYLIB_PATH", root.join("missing-onnxruntime.so"));

        let report = run_parity_preflight(
            ParityFixtureSuite {
                fixtures: vec![fixture],
                multi_input_fixtures: Vec::new(),
            },
            root.join("fixtures.json"),
            root.to_path_buf(),
            PathBuf::from("/bin/true"),
            root.join("models"),
            false,
            false,
        );

        if let Some(previous_ort) = previous_ort {
            std::env::set_var("ORT_DYLIB_PATH", previous_ort);
        } else {
            std::env::remove_var("ORT_DYLIB_PATH");
        }
        assert!(!report.cases[0].passed);
        assert!(report.cases[0]
            .missing
            .iter()
            .any(|missing| missing == "ORT_DYLIB_PATH is not set to an existing file"));
    }

    #[test]
    fn preflight_skips_hf_token_env_when_diarization_is_disabled() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path();
        fs::create_dir_all(root.join("audio")).expect("audio");
        fs::create_dir_all(root.join("models")).expect("models");
        fs::write(root.join("audio/input.wav"), b"audio").expect("input");
        let mut fixture = minimal_fixture("case", true, "audio/input.wav");
        fixture.diarization = DiarizationConfig {
            enabled: false,
            model_id: "pyannote/speaker-diarization-community-1".to_string(),
            hf_token_env: Some("NATIVE_WHISPERX_TEST_MISSING_HF_TOKEN".to_string()),
            ..DiarizationConfig::default()
        };
        std::env::remove_var("NATIVE_WHISPERX_TEST_MISSING_HF_TOKEN");

        let report = run_parity_preflight(
            ParityFixtureSuite {
                fixtures: vec![fixture],
                multi_input_fixtures: Vec::new(),
            },
            root.join("fixtures.json"),
            root.to_path_buf(),
            PathBuf::from("/bin/true"),
            root.join("models"),
            false,
            false,
        );

        assert!(!report.cases[0]
            .missing
            .iter()
            .any(|missing| { missing.contains("NATIVE_WHISPERX_TEST_MISSING_HF_TOKEN") }));
    }
}
