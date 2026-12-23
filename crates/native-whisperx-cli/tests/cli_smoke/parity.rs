//! Parity commands: fixtures, benchmarks, goldens, preflight and summaries.

use std::fs;
#[cfg(all(unix, feature = "whisperx-compat"))]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
#[cfg(all(unix, feature = "whisperx-compat"))]
use std::process::Command as ProcessCommand;

use assert_cmd::Command;
use predicates::prelude::*;

use crate::support::command_stdout;
#[cfg(unix)]
use crate::support::FakeWhisperx;

#[test]
fn parity_fixtures_help_lists_local_suite_options() {
    let help = command_stdout(["parity-fixtures", "--help"]);
    for expected in [
        "<MANIFEST>",
        "--root",
        "--whisperx-command",
        "--output-dir",
        "--model-dir",
        "--model-cache-only",
        "--case",
        "--case-timeout-seconds",
        "--require-non-gating-passed",
    ] {
        assert!(help.contains(expected), "help should contain `{expected}`");
    }
}

#[test]
fn parity_bench_help_lists_benchmark_options() {
    let help = command_stdout(["parity-bench", "--help"]);
    for expected in [
        "<MANIFEST>",
        "--root",
        "--whisperx-command",
        "--model-dir",
        "--model-revision",
        "--model-cache-only",
        "--iterations",
        "--warmups",
        "--case",
        "--case-timeout-seconds",
        "--native-only",
        "--report-only",
        "--json",
    ] {
        assert!(help.contains(expected), "help should contain `{expected}`");
    }
}

#[test]
fn parity_bench_rejects_fewer_than_three_measured_iterations_before_loading_manifest() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-bench")
        .arg("missing-fixtures.json")
        .arg("--native-only")
        .arg("--iterations")
        .arg("2")
        .assert()
        .failure()
        .stdout(predicate::str::is_empty())
        .stderr(predicate::str::contains(
            "--iterations must be at least 3 for benchmark evidence",
        ));
}

#[test]
fn parity_bench_rejects_zero_warmups_before_loading_manifest() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-bench")
        .arg("missing-fixtures.json")
        .arg("--native-only")
        .arg("--warmups")
        .arg("0")
        .assert()
        .failure()
        .stdout(predicate::str::is_empty())
        .stderr(predicate::str::contains(
            "--warmups must be at least 1 for benchmark evidence",
        ));
}

#[test]
fn parity_bench_empty_manifest_fails_before_reporting_success() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manifest = temp.path().join("fixtures.json");
    fs::write(&manifest, r#"{"fixtures":[]}"#).expect("manifest");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-bench")
        .arg(&manifest)
        .arg("--root")
        .arg(temp.path())
        .arg("--native-only")
        .arg("--case-timeout-seconds")
        .arg("900")
        .arg("--json")
        .assert()
        .failure()
        .stdout(predicate::str::is_empty())
        .stderr(predicate::str::contains(
            "parity benchmark manifest must contain at least one fixture case",
        ));
}

#[test]
fn parity_bench_rust_native_ladder_cases_are_selectable_with_timeout_reporting() {
    let temp = tempfile::tempdir().expect("tempdir");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/parity/rust-native-bench-fixtures.json");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-bench")
        .arg(fixture)
        .arg("--root")
        .arg(temp.path())
        .arg("--native-only")
        .arg("--case")
        .arg("shrek-retold-3m-large-v3-turbo-cuda")
        .arg("--case")
        .arg("shrek-retold-10m-large-v3-turbo-cuda")
        .arg("--case-timeout-seconds")
        .arg("0")
        .arg("--json")
        .assert()
        .failure()
        .stdout(predicate::str::contains("\"passed\": false"))
        .stdout(predicate::str::contains("\"schemaVersion\": 1"))
        .stdout(predicate::str::contains("\"provenance\""))
        .stdout(predicate::str::contains("\"gitSha\""))
        .stdout(predicate::str::contains("\"crateVersions\""))
        .stdout(predicate::str::contains("\"models\""))
        .stdout(predicate::str::contains("\"deviceIdentity\""))
        .stdout(predicate::str::contains("\"driverRuntimeVersions\""))
        .stdout(predicate::str::contains("\"timedOut\": true"))
        .stdout(predicate::str::contains(
            "\"name\": \"shrek-retold-3m-large-v3-turbo-cuda\"",
        ))
        .stdout(predicate::str::contains(
            "\"name\": \"shrek-retold-10m-large-v3-turbo-cuda\"",
        ))
        .stdout(
            predicate::str::contains("\"name\": \"shrek-retold-30s-large-v3-turbo-cuda\"").not(),
        );
}

#[test]
fn parity_bench_multi_input_case_is_selectable_with_report_only_timeout() {
    let temp = tempfile::tempdir().expect("tempdir");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/parity/rust-native-multi-input-bench-fixtures.json");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-bench")
        .arg(fixture)
        .arg("--root")
        .arg(temp.path())
        .arg("--native-only")
        .arg("--case")
        .arg("shrek-retold-5x3m-large-v3-turbo-cuda")
        .arg("--case-timeout-seconds")
        .arg("0")
        .arg("--report-only")
        .arg("--json")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"passed\": false"))
        .stdout(predicate::str::contains("\"kind\": \"multiInput\""))
        .stdout(predicate::str::contains("\"timedOut\": true"))
        .stdout(predicate::str::contains(
            "\"name\": \"shrek-retold-5x3m-large-v3-turbo-cuda\"",
        ));
}

#[test]
fn parity_bench_native_only_case_error_still_emits_json_report() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manifest = temp.path().join("fixtures.json");
    fs::write(
        &manifest,
        r#"{
          "fixtures": [
            {
              "name": "missing-audio",
              "input": "audio/missing.wav",
              "nativeAsr": { "modelId": "tiny.en" },
              "alignment": { "enabled": false }
            }
          ]
        }"#,
    )
    .expect("manifest");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-bench")
        .arg(&manifest)
        .arg("--root")
        .arg(temp.path())
        .arg("--native-only")
        .arg("--json")
        .assert()
        .failure()
        .stdout(predicate::str::contains("\"passed\": false"))
        .stdout(predicate::str::contains("\"name\": \"missing-audio\""))
        .stdout(predicate::str::contains("\"error\""));
}

#[test]
fn parity_bench_report_only_exits_success_on_failed_case() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manifest = temp.path().join("fixtures.json");
    fs::write(
        &manifest,
        r#"{
          "fixtures": [
            {
              "name": "missing-audio",
              "input": "audio/missing.wav",
              "nativeAsr": { "modelId": "tiny.en" },
              "alignment": { "enabled": false }
            }
          ]
        }"#,
    )
    .expect("manifest");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-bench")
        .arg(&manifest)
        .arg("--root")
        .arg(temp.path())
        .arg("--native-only")
        .arg("--report-only")
        .arg("--json")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"passed\": false"))
        .stdout(predicate::str::contains("\"name\": \"missing-audio\""))
        .stdout(predicate::str::contains("\"error\""));
}

#[test]
fn parity_bench_summary_keeps_comparable_evidence_and_removes_raw_diagnostics() {
    let temp = tempfile::tempdir().expect("tempdir");
    let report = temp.path().join("benchmark.json");
    fs::write(
        &report,
        r#"{
          "schemaVersion": 1,
          "passed": true,
          "iterations": 3,
          "warmups": 1,
          "provenance": {
            "gitSha": "0123456789abcdef",
            "crateVersions": {"native-whisperx-cli": "0.1.14"},
            "models": [{"id": "large-v3-turbo", "revision": "model-sha"}],
            "deviceIdentity": {"cpu": "Test CPU", "cuda": ["Test GPU"]},
            "driverRuntimeVersions": {"nvidiaDriver": "test-driver", "cudaRuntime": "test-runtime"}
          },
          "cases": [{
            "name": "synthetic-cpu-contract",
            "benchmarkGate": "comparative",
            "passed": true,
            "timedOut": false,
            "nativeOnly": false,
            "warmups": 1,
            "iterations": [{
              "iteration": 1,
              "nativeElapsedSeconds": 12.0,
              "whisperxElapsedSeconds": 10.0,
              "nativeTotalSeconds": 11.9,
              "decodeSeconds": 0.1,
              "vadSeconds": 0.2,
              "asrSeconds": 10.0,
              "alignmentSeconds": 1.0,
              "diarizationSeconds": null,
              "outputSeconds": 0.1,
              "batchCount": "2",
              "batchExecution": "test-batch",
              "asrBatchDiagnostics": {"batchCount": 2},
              "missingRequiredDiagnostics": [],
              "nativeDiagnostics": ["secretPath=/private/media.wav"],
              "whisperxDiagnostics": ["token=secret"]
            }, {
              "iteration": 2,
              "nativeElapsedSeconds": 12.1,
              "whisperxElapsedSeconds": 10.1,
              "nativeTotalSeconds": 12.0,
              "decodeSeconds": 0.1,
              "vadSeconds": 0.2,
              "asrSeconds": 10.1,
              "alignmentSeconds": 1.0,
              "diarizationSeconds": null,
              "outputSeconds": 0.1,
              "batchCount": "2",
              "batchExecution": "test-batch",
              "asrBatchDiagnostics": {"batchCount": 2},
              "missingRequiredDiagnostics": []
            }, {
              "iteration": 3,
              "nativeElapsedSeconds": 11.9,
              "whisperxElapsedSeconds": 9.9,
              "nativeTotalSeconds": 11.8,
              "decodeSeconds": 0.1,
              "vadSeconds": 0.2,
              "asrSeconds": 9.9,
              "alignmentSeconds": 1.0,
              "diarizationSeconds": null,
              "outputSeconds": 0.1,
              "batchCount": "2",
              "batchExecution": "test-batch",
              "asrBatchDiagnostics": {"batchCount": 2},
              "missingRequiredDiagnostics": []
            }]
          }]
        }"#,
    )
    .expect("benchmark report");

    let output = command_stdout(["parity-bench-summary", report.to_str().expect("path")]);
    let summary: serde_json::Value = serde_json::from_str(&output).expect("summary json");

    assert_eq!(summary["provenance"]["gitSha"], "0123456789abcdef");
    assert_eq!(summary["cases"][0]["iterations"][0]["asrSeconds"], 10.0);
    assert_eq!(
        summary["cases"][0]["iterations"][0]["batchExecution"],
        "test-batch"
    );
    assert!(summary["cases"][0]["iterations"][0]
        .get("nativeDiagnostics")
        .is_none());
    assert!(!output.contains("/private/media.wav"));
    assert!(!output.contains("token=secret"));
}

#[test]
#[ignore = "requires SMOKE_ROOT with Shrek-derived 30s audio, cached large-v3-turbo CUDA assets, and Silero VAD"]
fn parity_bench_rust_native_ladder_30s_native_only_smoke_emits_failure_json() {
    let smoke_root = std::env::var_os("SMOKE_ROOT").expect("SMOKE_ROOT must be set");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/parity/rust-native-bench-fixtures.json");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-bench")
        .arg(fixture)
        .arg("--root")
        .arg(smoke_root)
        .arg("--native-only")
        .arg("--model-cache-only")
        .arg("--case")
        .arg("shrek-retold-30s-large-v3-turbo-cuda")
        .arg("--case-timeout-seconds")
        .arg("900")
        .arg("--json")
        .assert()
        .failure()
        .stdout(predicate::str::contains(
            "\"name\": \"shrek-retold-30s-large-v3-turbo-cuda\"",
        ))
        .stdout(predicate::str::contains("\"nativeOnly\": true"))
        .stdout(predicate::str::contains("\"native\""))
        .stdout(predicate::str::contains("\"phases\""))
        .stdout(predicate::str::contains("\"realtimeFactor\""));
}

#[test]
fn parity_summary_compacts_fixture_report() {
    let temp = tempfile::tempdir().expect("tempdir");
    let report = temp.path().join("report.json");
    fs::write(
        &report,
        r#"{
          "passed": true,
          "cases": [
            {
              "name": "case-a",
              "gating": true,
              "passed": true,
              "startedAt": "1710000000.000",
              "elapsedSeconds": 1.25,
              "timedOut": false,
              "missingRequiredDiagnostics": [],
              "expectedOutputMatches": [
                {
                  "format": "srt",
                  "comparison": "exact",
                  "gating": false,
                  "expectedPath": "expected.srt",
                  "actualPath": "actual.srt",
                  "passed": false,
                  "difference": "byte mismatch"
                }
              ],
              "failureSummary": []
            }
          ]
        }"#,
    )
    .expect("report");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-summary")
        .arg(&report)
        .assert()
        .success()
        .stdout(predicate::str::contains("\"passed\": true"))
        .stdout(predicate::str::contains("\"elapsedSeconds\": 1.25"))
        .stdout(predicate::str::contains("\"strictComparisonFailures\": []"))
        .stdout(predicate::str::contains("\"reportOnlyDifferences\": ["))
        .stdout(predicate::str::contains(
            "srt exact output differs: byte mismatch",
        ));
}

#[test]
fn parity_summary_reports_gating_failures() {
    let temp = tempfile::tempdir().expect("tempdir");
    let report = temp.path().join("report.json");
    fs::write(
        &report,
        r#"{
          "passed": false,
          "cases": [
            {
              "name": "gating-case",
              "gating": true,
              "passed": false,
              "missingRequiredDiagnostics": [
                "asrModelSource=hugging-face-cache"
              ],
              "error": "segment timing differs at segment 0: native start=0.000s native end=1.000s, reference start=0.250s reference end=1.000s, start_delta=0.250s end_delta=0.000s tolerance=0.100s",
              "expectedOutputMatches": [],
              "failureSummary": []
            },
            {
              "name": "report-only-case",
              "gating": false,
              "passed": false,
              "error": "non-gating failed",
              "missingRequiredDiagnostics": [],
              "expectedOutputMatches": [],
              "failureSummary": []
            }
          ]
        }"#,
    )
    .expect("report");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    let output = command
        .arg("parity-summary")
        .arg(&report)
        .output()
        .expect("summary command should run");

    assert!(
        output.status.success(),
        "summary should succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let summary: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("summary should be json");
    let failures = summary["gatingFailures"]
        .as_array()
        .expect("summary should include gatingFailures");
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0]["name"], "gating-case");
    let failure_text = serde_json::to_string(&failures[0]).expect("failure json");
    assert!(failure_text.contains("missing required diagnostic: asrModelSource=hugging-face-cache"));
    assert!(failure_text.contains("reference start=0.250s"));
}

#[test]
fn parity_summary_reports_preflight_failures_when_fixture_report_is_missing() {
    let temp = tempfile::tempdir().expect("tempdir");
    let report = temp.path().join("missing-report.json");
    let preflight = temp.path().join("preflight.json");
    let smoke_root = temp.path().join("smoke");
    let model_dir = smoke_root.join("models");
    let output_dir = smoke_root.join("out/final-full-surface-parity");
    let progress_log = output_dir.join("progress.log");
    fs::write(
        &preflight,
        format!(
            r#"{{
          "passed": false,
          "manifest": "{manifest}",
          "root": "{root}",
          "whisperxCommand": "{whisperx_command}",
          "modelDir": "{model_dir}",
          "sourceCheckoutTag": null,
          "cases": [
            {{
              "name": "gating-case",
              "gating": true,
              "passed": false,
              "missing": ["expected JSON {root}/expected/gating-case.json does not exist"],
              "warnings": []
            }},
            {{
              "name": "report-only-case",
              "gating": false,
              "passed": false,
              "missing": ["audio {root}/audio/report-only.wav does not exist"],
              "warnings": []
            }}
          ]
        }}"#,
            manifest = "tests/parity/full-resource-fixtures.json",
            root = smoke_root.display(),
            whisperx_command = ".audio-tools/whisperx-venv/bin/whisperx",
            model_dir = model_dir.display()
        ),
    )
    .expect("preflight");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    let output = command
        .arg("parity-summary")
        .arg(&report)
        .arg("--allow-missing-report")
        .arg("--preflight-report")
        .arg(&preflight)
        .arg("--suite")
        .arg("final-full-surface")
        .arg("--features")
        .arg("whisperx-compat,media-decode,silero-vad,pyannote-vad,pyannote-diarization,cuda")
        .arg("--runner")
        .arg("self-hosted")
        .arg("--manifest")
        .arg("tests/parity/full-resource-fixtures.json")
        .arg("--output-dir")
        .arg(&output_dir)
        .arg("--smoke-root")
        .arg(&smoke_root)
        .arg("--model-dir")
        .arg(&model_dir)
        .arg("--whisperx-command")
        .arg(".audio-tools/whisperx-venv/bin/whisperx")
        .arg("--progress-log")
        .arg(&progress_log)
        .arg("--ort-dylib-path")
        .arg("/opt/onnxruntime/lib/libonnxruntime.so")
        .output()
        .expect("summary command should run");

    assert!(
        output.status.success(),
        "summary should succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let summary: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("summary should be json");
    assert_eq!(summary["passed"], false);
    assert_eq!(summary["workflow"]["suite"], "final-full-surface");
    assert_eq!(summary["workflow"]["features"][0], "whisperx-compat");
    assert_eq!(summary["workflow"]["runner"], "self-hosted");
    assert_eq!(
        summary["workflow"]["smokeRoot"],
        smoke_root.display().to_string()
    );
    assert_eq!(
        summary["workflow"]["modelDir"],
        model_dir.display().to_string()
    );
    assert_eq!(
        summary["workflow"]["ortDylibPath"],
        "/opt/onnxruntime/lib/libonnxruntime.so"
    );
    assert_eq!(summary["rawReportMissing"], true);
    assert_eq!(summary["preflight"]["passed"], false);
    assert_eq!(summary["gatingFailures"][0]["name"], "gating-case");
    assert_eq!(summary["gatingFailures"][0]["kind"], "preflight");
    assert_eq!(summary["nonGatingFailures"][0]["name"], "report-only-case");
    assert_eq!(summary["nonGatingFailures"][0]["kind"], "preflight");
    assert_eq!(summary["skippedCases"].as_array().unwrap().len(), 2);
    assert_eq!(summary["skippedCases"][0]["reason"], "preflight failed");
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_fixtures_requires_root_or_smoke_root() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manifest = temp.path().join("fixtures.json");
    fs::write(&manifest, r#"{"fixtures":[]}"#).expect("manifest");
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .env_remove("SMOKE_ROOT")
        .current_dir(temp.path())
        .arg("parity-fixtures")
        .arg(&manifest)
        .assert()
        .failure()
        .stderr(predicate::str::contains("SMOKE_ROOT"))
        .stderr(predicate::str::contains("--root"));
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_fixtures_manifest_parse_errors_name_manifest() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manifest = temp.path().join("fixtures.json");
    fs::write(&manifest, b"not json").expect("manifest");
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-fixtures")
        .arg(&manifest)
        .arg("--root")
        .arg(temp.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains("failed to parse"))
        .stderr(predicate::str::contains(
            manifest.to_string_lossy().as_ref(),
        ));
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_fixtures_case_filter_runs_matching_case() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manifest = temp.path().join("fixtures.json");
    fs::write(
        &manifest,
        r#"{
          "fixtures": [
            { "name": "case-a", "input": "audio/a.wav" },
            { "name": "case-b", "input": "audio/b.wav" }
          ]
        }"#,
    )
    .expect("manifest");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-fixtures")
        .arg(&manifest)
        .arg("--root")
        .arg(temp.path())
        .arg("--case")
        .arg("case-a")
        .assert()
        .failure()
        .stdout(predicate::str::contains("\"name\": \"case-a\""))
        .stdout(predicate::str::contains("\"name\": \"case-b\"").not())
        .stderr(predicate::str::contains(
            "parity-fixtures: starting case 1/1: case-a",
        ))
        .stderr(predicate::str::contains(
            "parity-fixtures: completed case 1/1: case-a failed",
        ))
        .stderr(predicate::str::contains(
            "one or more parity fixtures failed",
        ));
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_fixtures_case_filter_rejects_missing_case() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manifest = temp.path().join("fixtures.json");
    fs::write(
        &manifest,
        r#"{
          "fixtures": [
            { "name": "case-a", "input": "audio/a.wav" }
          ]
        }"#,
    )
    .expect("manifest");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-fixtures")
        .arg(&manifest)
        .arg("--root")
        .arg(temp.path())
        .arg("--case")
        .arg("missing")
        .assert()
        .failure()
        .stdout(predicate::str::is_empty())
        .stderr(predicate::str::contains(
            "no fixture case named missing matched the manifest",
        ));
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_fixtures_case_filter_accepts_multiple_cases() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manifest = temp.path().join("fixtures.json");
    fs::write(
        &manifest,
        r#"{
          "fixtures": [
            { "name": "case-a", "input": "audio/a.wav" },
            { "name": "case-b", "input": "audio/b.wav" },
            { "name": "case-c", "input": "audio/c.wav" }
          ]
        }"#,
    )
    .expect("manifest");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-fixtures")
        .arg(&manifest)
        .arg("--root")
        .arg(temp.path())
        .arg("--case")
        .arg("case-a")
        .arg("--case")
        .arg("case-c")
        .assert()
        .failure()
        .stdout(predicate::str::contains("\"name\": \"case-a\""))
        .stdout(predicate::str::contains("\"name\": \"case-c\""))
        .stdout(predicate::str::contains("\"name\": \"case-b\"").not())
        .stderr(predicate::str::contains(
            "one or more parity fixtures failed",
        ));
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_fixtures_case_timeout_reports_bounded_failure() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manifest = temp.path().join("fixtures.json");
    let output_dir = temp.path().join("out");
    fs::write(
        &manifest,
        r#"{
          "fixtures": [
            { "name": "slow-case", "input": "audio/a.wav" }
          ]
        }"#,
    )
    .expect("manifest");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-fixtures")
        .arg(&manifest)
        .arg("--root")
        .arg(temp.path())
        .arg("--output-dir")
        .arg(&output_dir)
        .arg("--case-timeout-seconds")
        .arg("0")
        .assert()
        .failure()
        .stdout(predicate::str::contains("\"name\": \"slow-case\""))
        .stdout(predicate::str::contains("exceeded timeout"))
        .stderr(predicate::str::contains(
            "parity-fixtures: timed out case 1/1: slow-case",
        ))
        .stderr(predicate::str::contains(
            "one or more parity fixtures failed",
        ));

    let report = fs::read_to_string(output_dir.join("report.json")).expect("fixture report");
    assert!(report.contains("\"name\": \"slow-case\""));
    assert!(report.contains("\"timedOut\": true"));
}

#[test]
fn parity_preflight_help_lists_resource_checks() {
    let help = command_stdout(["parity-preflight", "--help"]);
    for expected in [
        "<MANIFEST>",
        "--root",
        "--whisperx-command",
        "--model-dir",
        "--require-expected",
        "--include-non-gating",
    ] {
        assert!(help.contains(expected), "help should contain `{expected}`");
    }
}

#[cfg(all(unix, feature = "whisperx-compat"))]
#[test]
fn parity_preflight_baseline_promotion_updates_checkout_and_executable_expectations() {
    let temp = tempfile::tempdir().expect("tempdir");
    let parity_dir = temp.path().join("tests/parity");
    let smoke_root = temp.path().join("smoke");
    let source_checkout = temp.path().join(".audio-tools/whisperx-src");
    let manifest = parity_dir.join("fixtures.json");
    let policy = parity_dir.join("whisperx-version.json");
    let whisperx = temp.path().join("whisperx");

    fs::create_dir_all(&parity_dir).expect("parity directory");
    fs::create_dir_all(smoke_root.join("audio")).expect("audio directory");
    fs::create_dir_all(smoke_root.join("models")).expect("model directory");
    fs::create_dir_all(&source_checkout).expect("source checkout");
    fs::write(smoke_root.join("audio/input.wav"), b"audio").expect("input");
    fs::write(
        &manifest,
        r#"{"fixtures":[{"name":"baseline-policy","input":"audio/input.wav"}]}"#,
    )
    .expect("manifest");
    fs::write(&whisperx, "#!/bin/sh\nprintf 'whisperx 8.7.6\\n'\n").expect("fake whisperx");
    let mut permissions = fs::metadata(&whisperx).expect("metadata").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&whisperx, permissions).expect("executable");

    for args in [
        &["init", "--quiet"][..],
        &["config", "user.email", "test@example.com"][..],
        &["config", "user.name", "Native WhisperX Test"][..],
    ] {
        let status = ProcessCommand::new("git")
            .current_dir(&source_checkout)
            .args(args)
            .status()
            .expect("git should run");
        assert!(status.success(), "git {args:?} should succeed");
    }
    fs::write(source_checkout.join("README.md"), "fixture\n").expect("checkout file");
    for args in [
        &["add", "README.md"][..],
        &["commit", "--quiet", "-m", "fixture"][..],
        &["tag", "v8.7.6"][..],
    ] {
        let status = ProcessCommand::new("git")
            .current_dir(&source_checkout)
            .args(args)
            .status()
            .expect("git should run");
        assert!(status.success(), "git {args:?} should succeed");
    }

    let write_policy = |baseline: &str| {
        fs::write(
            &policy,
            format!(
                "{{\"schemaVersion\":1,\"verifiedCompatibilityBaseline\":\"{baseline}\",\"upstreamPackage\":\"whisperx\"}}"
            ),
        )
        .expect("policy");
    };
    let preflight = || {
        let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
        command
            .current_dir(temp.path())
            .arg("parity-preflight")
            .arg(&manifest)
            .arg("--root")
            .arg(&smoke_root)
            .arg("--whisperx-command")
            .arg(&whisperx)
            .assert()
    };

    write_policy("8.7.6");
    preflight()
        .success()
        .stdout(predicate::str::contains("Parity preflight: passed"));

    write_policy("9.0.0");
    preflight()
        .failure()
        .stdout(predicate::str::contains(
            ".audio-tools/whisperx-src is not exact tag v9.0.0 (found v8.7.6)",
        ))
        .stdout(predicate::str::contains(
            "reported version 8.7.6, expected 9.0.0",
        ));
}

#[test]
fn parity_goldens_help_lists_generation_options() {
    let help = command_stdout(["parity-goldens", "--help"]);
    for expected in [
        "<MANIFEST>",
        "--root",
        "--whisperx-command",
        "--model-dir",
        "--model-cache-only",
        "--case",
        "--include-non-gating",
        "--overwrite",
        "--dry-run",
    ] {
        assert!(help.contains(expected), "help should contain `{expected}`");
    }
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_goldens_dry_run_prints_whisperx_command_without_writing() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("smoke");
    let manifest = temp.path().join("fixtures.json");
    fs::write(
        &manifest,
        r#"{
          "fixtures": [
            {
              "name": "tiny-output-all-defaults",
              "input": "audio/input.wav",
              "nativeAsr": { "modelId": "tiny.en" },
              "alignment": { "enabled": true, "modelId": "facebook/wav2vec2-base-960h" },
              "whisperx": { "model": "tiny.en" },
              "language": "en",
              "expectedOutputs": [
                { "format": "txt", "path": "expected/whisperx-3.8.6/tiny-output-all-defaults.txt" },
                { "format": "srt", "path": "expected/whisperx-3.8.6/tiny-output-all-defaults.srt" }
              ]
            }
          ]
        }"#,
    )
    .expect("manifest");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-goldens")
        .arg(&manifest)
        .arg("--root")
        .arg(&root)
        .arg("--whisperx-command")
        .arg("/bin/true")
        .arg("--case")
        .arg("tiny-output-all-defaults")
        .arg("--dry-run")
        .assert()
        .success()
        .stdout(predicate::str::contains("command: /bin/true"))
        .stdout(predicate::str::contains("--output_format all"))
        .stdout(predicate::str::contains("--return_char_alignments").not())
        .stdout(predicate::str::contains("tiny-output-all-defaults.txt"));

    assert!(
        !root.exists(),
        "dry run should not write generated directories"
    );
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_goldens_dry_run_emits_char_alignment_flag_only_when_requested() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("smoke");
    let manifest = temp.path().join("fixtures.json");
    fs::write(
        &manifest,
        r#"{
          "fixtures": [
            {
              "name": "tiny-en-char-alignments",
              "input": "audio/input.wav",
              "expectedJson": "expected/tiny-en-char-alignments.whisperx.json",
              "nativeAsr": { "modelId": "tiny.en" },
              "alignment": {
                "enabled": true,
                "modelId": "facebook/wav2vec2-base-960h",
                "returnCharAlignments": true
              },
              "whisperx": { "model": "tiny.en" },
              "language": "en"
            }
          ]
        }"#,
    )
    .expect("manifest");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-goldens")
        .arg(&manifest)
        .arg("--root")
        .arg(&root)
        .arg("--whisperx-command")
        .arg("/bin/true")
        .arg("--case")
        .arg("tiny-en-char-alignments")
        .arg("--dry-run")
        .assert()
        .success()
        .stdout(predicate::str::contains("--return_char_alignments"))
        .stdout(predicate::str::contains("--return_char_alignments true").not())
        .stdout(predicate::str::contains("--return_char_alignments false").not());
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_goldens_dry_run_passes_highlight_words_bool_value() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("smoke");
    let manifest = temp.path().join("fixtures.json");
    fs::write(
        &manifest,
        r#"{
          "fixtures": [
            {
              "name": "tiny-output-subtitles-highlight",
              "input": "audio/input.wav",
              "nativeAsr": { "modelId": "tiny.en" },
              "alignment": { "enabled": true, "modelId": "facebook/wav2vec2-base-960h" },
              "whisperx": { "model": "tiny.en" },
              "language": "en",
              "output": {
                "formats": ["srt"],
                "basename": "tiny-output-subtitles-highlight",
                "subtitles": { "highlightWords": true }
              },
              "expectedOutputs": [
                { "format": "srt", "path": "expected/whisperx-3.8.6/tiny-output-subtitles-highlight.srt" }
              ]
            }
          ]
        }"#,
    )
    .expect("manifest");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-goldens")
        .arg(&manifest)
        .arg("--root")
        .arg(&root)
        .arg("--whisperx-command")
        .arg("/bin/true")
        .arg("--case")
        .arg("tiny-output-subtitles-highlight")
        .arg("--dry-run")
        .assert()
        .success()
        .stdout(predicate::str::contains("--highlight_words True"))
        .stdout(predicate::str::contains("--highlight_words --").not());
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_goldens_dry_run_maps_translation_fixture_to_python_translate() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("smoke");
    let manifest = temp.path().join("fixtures.json");
    fs::write(
        &manifest,
        r#"{
          "fixtures": [
            {
              "name": "small-de-translate-cache",
              "input": "audio/input-de.wav",
              "expectedJson": "expected/whisperx-3.8.6/small-de-translate-cache.json",
              "nativeAsr": { "task": "translate", "modelId": "small" },
              "translation": {
                "enabled": true,
                "modelId": "Helsinki-NLP/opus-mt-de-en",
                "modelCacheOnly": true,
                "sourceLanguage": "de",
                "targetLanguage": "en"
              },
              "alignment": { "enabled": true, "modelId": "facebook/wav2vec2-base-960h" },
              "whisperx": { "model": "small" },
              "language": "de"
            }
          ]
        }"#,
    )
    .expect("manifest");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-goldens")
        .arg(&manifest)
        .arg("--root")
        .arg(&root)
        .arg("--whisperx-command")
        .arg("/bin/true")
        .arg("--case")
        .arg("small-de-translate-cache")
        .arg("--dry-run")
        .assert()
        .success()
        .stdout(predicate::str::contains("--task translate"))
        .stdout(predicate::str::contains("--model_cache_only True"))
        .stdout(predicate::str::contains("small-de-translate-cache.json"))
        .stdout(predicate::str::contains("--translation-model").not());

    assert!(
        !root.exists(),
        "dry run should not write generated directories"
    );
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_preflight_reads_smoke_root_from_dotenv() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manifest = temp.path().join("fixtures.json");
    let smoke_root = temp.path().join("smoke-root");
    fs::create_dir_all(smoke_root.join("models")).expect("smoke root");
    fs::write(&manifest, r#"{"fixtures":[]}"#).expect("manifest");
    fs::write(temp.path().join(".env"), "SMOKE_ROOT=smoke-root\n").expect("dotenv");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .env_remove("SMOKE_ROOT")
        .current_dir(temp.path())
        .arg("parity-preflight")
        .arg(&manifest)
        .arg("--whisperx-command")
        .arg("/bin/true")
        .assert()
        .success()
        .stdout(predicate::str::contains("Parity preflight: passed"))
        .stdout(predicate::str::contains(
            smoke_root.to_string_lossy().as_ref(),
        ));
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_preflight_manifest_parse_errors_name_manifest() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manifest = temp.path().join("fixtures.json");
    fs::write(&manifest, b"not json").expect("manifest");
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("parity-preflight")
        .arg(&manifest)
        .arg("--root")
        .arg(temp.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains("failed to parse"))
        .stderr(predicate::str::contains(
            manifest.to_string_lossy().as_ref(),
        ));
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_preflight_requires_root_or_smoke_root() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manifest = temp.path().join("fixtures.json");
    fs::write(&manifest, r#"{"fixtures":[]}"#).expect("manifest");
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .env_remove("SMOKE_ROOT")
        .current_dir(temp.path())
        .arg("parity-preflight")
        .arg(&manifest)
        .assert()
        .failure()
        .stderr(predicate::str::contains("SMOKE_ROOT"))
        .stderr(predicate::str::contains("--root"));
}

#[cfg(feature = "whisperx-compat")]
#[test]
fn parity_goldens_requires_root_or_smoke_root() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manifest = temp.path().join("fixtures.json");
    fs::write(&manifest, r#"{"fixtures":[]}"#).expect("manifest");
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .env_remove("SMOKE_ROOT")
        .current_dir(temp.path())
        .arg("parity-goldens")
        .arg(&manifest)
        .assert()
        .failure()
        .stderr(predicate::str::contains("SMOKE_ROOT"))
        .stderr(predicate::str::contains("--root"));
}

#[cfg(not(feature = "whisperx-compat"))]
#[test]
fn parity_oracle_command_fails_before_native_execution_when_compatibility_is_disabled() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["parity", "missing.wav"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("Python WhisperX parity oracle"))
        .stderr(predicate::str::contains("whisperx-compat"))
        .stderr(predicate::str::contains("feature is disabled"))
        .stderr(predicate::str::contains("native decode failed").not());
}

#[cfg(unix)]
#[test]
fn no_resource_commands_never_spawn_the_python_oracle() {
    let fake = FakeWhisperx::new();
    for args in [
        vec!["--help"],
        vec!["--version"],
        vec!["-P"],
        vec!["transcribe", "--help"],
        vec!["parity", "--help"],
        vec!["parity-preflight", "--help"],
        vec!["parity-goldens", "--help"],
        vec!["parity-bench", "--help"],
    ] {
        fake.command().args(args).assert().success();
    }
    assert!(
        !fake.argv_path().exists(),
        "no-resource commands must not invoke Python"
    );
    let help = command_stdout(["transcribe", "--help"]);
    assert!(
        !help.contains("external-whisperx"),
        "help must not advertise the retired provider"
    );
}

#[cfg(all(unix, feature = "whisperx-compat"))]
#[test]
fn parity_goldens_still_runs_oracle_after_product_retirement() {
    let fake = FakeWhisperx::new();
    fs::write(fake.root().join("input.wav"), b"fake oracle audio").expect("input");
    let manifest = fake.root().join("fixtures.json");
    fs::write(
        &manifest,
        r#"{"fixtures":[{
        "name":"oracle-only", "input":"input.wav", "language":"en",
        "alignment":{"enabled":false}, "whisperx":{"model":"tiny.en"},
        "expectedJson":"expected/input.json"
    }]}"#,
    )
    .expect("manifest");
    fake.command()
        .current_dir(fake.root())
        .arg("parity-goldens")
        .arg(&manifest)
        .arg("--root")
        .arg(fake.root())
        .arg("--whisperx-command")
        .arg(fake.root().join("whisperx"))
        .assert()
        .success();
    let golden: serde_json::Value = serde_json::from_slice(
        &fs::read(fake.root().join("expected/input.json")).expect("generated golden"),
    )
    .expect("golden JSON");
    assert!(golden["text"]
        .as_str()
        .unwrap()
        .contains("fake transcript text"));
    let argv = fs::read_to_string(fake.argv_path()).expect("oracle invoked");
    assert!(argv.contains("--model\ntiny.en"));
    assert!(argv.contains("--language\nen"));
}
