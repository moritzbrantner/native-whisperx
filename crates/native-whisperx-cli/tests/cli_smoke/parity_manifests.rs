//! The checked-in parity manifests, matrix and workflow.

use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn parity_fixtures_workflow_exposes_final_full_surface_gate_with_performance_gate() {
    let workflow =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows/parity-fixtures.yml");
    let workflow = fs::read_to_string(workflow).expect("workflow should exist");

    assert!(workflow.contains("- final-full-surface"));
    assert!(workflow.contains("manifest=\"tests/parity/full-resource-fixtures.json\""));
    assert!(workflow.contains("features=\"whisperx-compat,silero-vad\""));
    assert!(workflow.contains("fixture_args+=(\"--require-non-gating-passed\")"));
    assert!(workflow.contains("preflight_report=$output_dir/preflight.json"));
    assert!(workflow.contains("\"--allow-missing-report\""));
    assert!(workflow.contains("\"--preflight-report\""));
    assert!(workflow.contains("${{ steps.parity.outputs.raw_report }}"));
    assert!(workflow.contains("${{ steps.parity.outputs.preflight_report }}"));
    assert!(workflow.contains("${{ steps.parity.outputs.summary_report }}"));
    assert!(workflow.contains("${{ steps.parity.outputs.benchmark_report }}"));
    assert!(workflow.contains("${{ steps.parity.outputs.benchmark_summary_report }}"));
    assert!(workflow.contains("${{ steps.parity.outputs.cpu_benchmark_report }}"));
    assert!(workflow.contains("${{ steps.parity.outputs.cpu_benchmark_summary_report }}"));
    assert!(workflow.contains("${{ steps.parity.outputs.multi_input_benchmark_report }}"));
    assert!(workflow.contains("${{ steps.parity.outputs.progress_log }}"));
    assert!(workflow.contains("Run Rust-Native benchmark ladder"));
    assert!(workflow.contains("Run Rust-Native CPU comparative baseline"));
    assert!(workflow.contains("tests/parity/rust-native-bench-fixtures.json"));
    assert!(workflow.contains("Run Rust-Native multi-input benchmark report"));
    assert!(workflow.contains("tests/parity/rust-native-multi-input-bench-fixtures.json"));
    assert!(workflow.contains("rust-native-multi-input-bench.json"));
    assert!(workflow.contains("--report-only"));
    assert!(workflow.contains("nativeFasterThanWhisperx"));
    assert!(workflow.contains("nativeSpeedupRatio >= 1.001"));
    assert!(workflow.contains("benchmark report passed="));
    assert!(workflow.contains("--case shrek-retold-30s-large-v3-turbo-cpu"));
    assert!(workflow.contains("--iterations 3"));
    assert!(workflow.contains("--warmups 1"));
    assert!(workflow.contains("parity-bench-summary"));
    assert!(workflow.contains("retention-days: 90"));
    for provenance_field in [
        "gitSha",
        "crateVersions",
        "models",
        "deviceIdentity",
        "driverRuntimeVersions",
    ] {
        assert!(workflow.contains(provenance_field));
    }
    assert!(!workflow.contains("\"--native-only\""));
}

#[test]
fn checked_in_asr_fixture_manifest_parses() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/parity/asr-fixtures.json");
    let bytes = fs::read(&fixture).expect("fixture manifest");
    let parsed: native_whisperx::ParityFixtureSuite =
        serde_json::from_slice(&bytes).expect("valid manifest schema");
    assert_eq!(parsed.fixtures.len(), 14);
    assert_eq!(
        parsed
            .fixtures
            .iter()
            .filter(|fixture| fixture.gating)
            .count(),
        12
    );
    assert_eq!(
        parsed
            .fixtures
            .iter()
            .filter(|fixture| !fixture.gating)
            .count(),
        2
    );
    assert!(parsed
        .fixtures
        .iter()
        .any(|fixture| !fixture.expected_outputs.is_empty()));
    assert!(parsed
        .fixtures
        .iter()
        .filter(|fixture| !fixture.expected_outputs.is_empty())
        .any(|fixture| fixture.gating));
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "tiny-output-all-defaults"
            && fixture.gating
            && fixture.output.formats == vec![native_whisperx::OutputFormat::All]
            && fixture.expected_outputs.iter().any(|expected| {
                expected.format == native_whisperx::OutputFormat::Audacity && expected.gating
            })
            && fixture.expected_outputs.iter().any(|expected| {
                expected.format == native_whisperx::OutputFormat::Json
                    && expected.comparison == native_whisperx::OutputComparisonMode::JsonSemantic
                    && expected.gating
            })
            && !fixture
                .expected_outputs
                .iter()
                .any(|expected| expected.format == native_whisperx::OutputFormat::NativeJson)
    }));
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "tiny-output-subtitles-highlight"
            && fixture.gating
            && fixture.expected_outputs.len() == 4
            && fixture
                .expected_outputs
                .iter()
                .any(|expected| !expected.gating)
    }));
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "small-de-translate-cache"
            && fixture.gating
            && fixture.expected_target == native_whisperx::ExpectedTranscriptTarget::Whisperx
            && !fixture.comparison.text
            && !fixture.comparison.language
            && !fixture.comparison.segment_text
            && !fixture.comparison.segment_timing
            && !fixture.comparison.vad_segments
            && fixture.translation.enabled
            && fixture.translation.model_cache_only
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "translationModelSource=hugging-face-cache")
    }));
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "tiny-en-no-align-cache"
            && fixture.gating
            && fixture.comparison.segment_timing
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "asrModelSource=hugging-face-cache")
    }));
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "tiny-en-native-sampling-vs-whisperx"
            && !fixture.gating
            && fixture.native_asr.decode.temperature == vec![0.2]
            && fixture.native_asr.decode.best_of == Some(2)
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "decodeStrategy=temperatureSampling")
    }));
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "tiny-en-native-beam-vs-whisperx"
            && !fixture.gating
            && fixture.native_asr.decode.beam_size == Some(2)
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "decodeStrategy=beamSearch")
    }));
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "small-en-no-align-cache"
            && fixture.gating
            && fixture.comparison.segment_timing
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "asrModelSource=hugging-face-cache")
    }));
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "small-de-no-align-cache"
            && fixture.gating
            && fixture.vad.method == native_whisperx::VadMethod::Silero
            && fixture.vad.model_bundle.as_deref() == Some(Path::new("models/silero-vad"))
            && fixture.native_asr.max_batch_size == Some(1)
            && fixture.native_asr.decode.beam_size == Some(1)
            && fixture.whisperx.batch_size == Some(1)
            && fixture.whisperx.extra_args == ["--beam_size", "1"]
            && fixture.comparison.text
            && fixture.comparison.segment_text
            && fixture.comparison.segment_count
            && fixture.comparison.segment_timing
            && fixture.comparison.vad_segments
            && fixture.comparison.vad_segment_count
            && fixture.comparison.vad_segment_timing
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "asrModelSource=hugging-face-cache")
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "asrModelId=openai/whisper-small")
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "beamSize=1")
            && fixture.required_diagnostics.iter().any(|diagnostic| {
                diagnostic == "batchExecution=candle-whisper-autoregressive-kv-cache"
            })
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "maxBatchSize=1")
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "timingMode=noTimestamps")
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "leadingContextSeconds=0")
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "trailingContextSeconds=0")
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "sileroVadThreshold=0.5")
    }));
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "tiny-en-alignment-alias-cache"
            && fixture.gating
            && fixture.comparison.segment_timing
            && fixture.comparison.word_timing
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "alignmentModelId=facebook/wav2vec2-base-960h")
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "alignmentModelSource=hugging-face-cache")
    }));
}

#[test]
fn checked_in_full_resource_fixture_manifest_parses() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/parity/full-resource-fixtures.json");
    let bytes = fs::read(&fixture).expect("fixture manifest");
    let parsed: native_whisperx::ParityFixtureSuite =
        serde_json::from_slice(&bytes).expect("valid manifest schema");
    assert_eq!(parsed.fixtures.len(), 5);
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "silero-vad-tiny-en"
            && fixture.gating
            && fixture.vad.method == native_whisperx::VadMethod::Silero
            && fixture.native_asr.compute_type.as_deref() == Some("float32")
            && !fixture.comparison.text
            && !fixture.comparison.segment_count
            && !fixture.comparison.speaker_turns
            && fixture.comparison.vad_segment_count
            && fixture.comparison.vad_segment_timing
    }));
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "pyannote-vad-tiny-en"
            && fixture.gating
            && fixture.vad.method == native_whisperx::VadMethod::Pyannote
            && fixture.native_asr.compute_type.as_deref() == Some("float32")
            && !fixture.comparison.text
            && !fixture.comparison.segment_count
            && !fixture.comparison.speaker_turns
            && fixture.comparison.vad_segment_count
            && fixture.comparison.vad_segment_timing
    }));
    for fixture in parsed.fixtures.iter().filter(|fixture| {
        fixture.name == "diarization-shrek-retold-3m-pyannote-exact-reference"
            || fixture.name == "diarization-shrek-retold-3m-pyannote-range-reference"
            || fixture.name == "diarization-shrek-retold-3m-speaker-embeddings-pyannote-reference"
    }) {
        assert_eq!(fixture.input, PathBuf::from("audio/shrek-retold-3m.wav"));
        assert_eq!(
            fixture.expected_target,
            native_whisperx::ExpectedTranscriptTarget::Whisperx
        );
        assert_eq!(fixture.timeout_seconds, Some(240));
        assert!(fixture
            .required_diagnostics
            .iter()
            .any(|diagnostic| diagnostic == "cuda=true"));
        assert!(fixture
            .required_diagnostics
            .iter()
            .any(|diagnostic| diagnostic == "diarizationSpeakerCount=2"));
    }
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "diarization-shrek-retold-3m-pyannote-exact-reference"
            && fixture.gating
            && fixture.diarization.min_speakers == Some(2)
            && fixture.diarization.max_speakers == Some(2)
            && fixture.whisperx.command_wrapper.as_deref()
                == Some(Path::new("../tests/parity/whisperx_same_pyannote_vad.py"))
            && fixture.comparison.speaker_turns
            && !fixture.comparison.segment_timing
            && fixture.comparison.vad_segment_timing
    }));
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "diarization-shrek-retold-3m-pyannote-range-reference"
            && fixture.gating
            && fixture.diarization.min_speakers == Some(1)
            && fixture.diarization.max_speakers == Some(3)
            && fixture.whisperx.command_wrapper.as_deref()
                == Some(Path::new("../tests/parity/whisperx_same_pyannote_vad.py"))
            && fixture.comparison.speaker_turns
            && !fixture.comparison.segment_timing
            && fixture.comparison.vad_segment_timing
    }));
    assert!(parsed.fixtures.iter().any(|fixture| {
        fixture.name == "diarization-shrek-retold-3m-speaker-embeddings-pyannote-reference"
            && fixture.gating
            && fixture.diarization.return_speaker_embeddings
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "diarizationSpeakerEmbeddingCount=2")
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "diarizationSpeakerEmbeddingDimension=256")
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "diarizationSpeakerEmbeddingsFinite=true")
            && fixture
                .required_diagnostics
                .iter()
                .any(|diagnostic| diagnostic == "diarizationSpeakerEmbeddingsNormalized=true")
            && fixture.required_diagnostics.iter().any(|diagnostic| {
                diagnostic == "diarizationSpeakerEmbeddingClusterAssociation=true"
            })
    }));
}

#[test]
fn checked_in_rust_native_bench_fixture_manifest_parses() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/parity/rust-native-bench-fixtures.json");
    let bytes = fs::read(&fixture).expect("fixture manifest");
    let raw: serde_json::Value = serde_json::from_slice(&bytes).expect("valid manifest json");
    let parsed: native_whisperx::ParityFixtureSuite =
        serde_json::from_slice(&bytes).expect("valid manifest schema");
    assert_eq!(parsed.fixtures.len(), 4);
    assert!(parsed.fixtures.iter().all(|fixture| !fixture.gating));
    assert!(parsed.fixtures.iter().all(|fixture| {
        fixture.native_asr.model_id == "large-v3-turbo"
            && fixture.native_asr.max_batch_size == Some(8)
            && fixture.vad.method == native_whisperx::VadMethod::Silero
            && fixture.alignment.enabled
            && fixture.alignment.model_id == "facebook/wav2vec2-base-960h"
            && fixture.whisperx.compute_type.is_none()
    }));
    let cpu = parsed
        .fixtures
        .iter()
        .find(|fixture| fixture.name == "shrek-retold-30s-large-v3-turbo-cpu")
        .expect("30s CPU comparative baseline");
    assert_eq!(cpu.clip_seconds, Some(30.0));
    assert_eq!(
        cpu.native_asr.device,
        native_whisperx::DevicePreference::Cpu
    );
    assert_eq!(
        cpu.benchmark_gate,
        native_whisperx::ParityBenchmarkGate::Comparative
    );
    assert!(cpu
        .required_diagnostics
        .iter()
        .any(|diagnostic| diagnostic == "cuda=false"));
    assert!(cpu
        .required_diagnostics
        .iter()
        .any(|diagnostic| diagnostic == "alignmentDevice=cpu"));
    for fixture in parsed
        .fixtures
        .iter()
        .filter(|fixture| fixture.native_asr.device == native_whisperx::DevicePreference::Cuda)
    {
        assert_eq!(
            fixture.benchmark_gate,
            native_whisperx::ParityBenchmarkGate::NativeBeatsWhisperxEveryIteration
        );
        assert!(fixture
            .required_diagnostics
            .iter()
            .any(|diagnostic| diagnostic == "alignmentCuda=true"));
        assert!(fixture
            .required_diagnostics
            .iter()
            .any(|diagnostic| diagnostic == "alignmentDevice=cuda:0"));
    }
    assert!(raw["fixtures"]
        .as_array()
        .expect("fixtures")
        .iter()
        .all(|fixture| fixture["whisperx"].get("computeType").is_none()));
    assert!(raw["fixtures"]
        .as_array()
        .expect("fixtures")
        .iter()
        .filter(|fixture| fixture["nativeAsr"]["device"].as_str() == Some("cuda"))
        .all(|fixture| fixture["alignment"].get("device").is_none()));
    let generated_clips = raw["metadata"]["generatedClips"]
        .as_array()
        .expect("generated clip metadata");
    assert_eq!(generated_clips.len(), 4);
    assert!(generated_clips
        .iter()
        .any(|clip| clip["durationSeconds"].as_u64() == Some(30)));
    assert!(generated_clips
        .iter()
        .any(|clip| clip["durationSeconds"].as_u64() == Some(180)));
    assert!(generated_clips
        .iter()
        .any(|clip| clip["durationSeconds"].as_u64() == Some(600)));
    assert!(parsed
        .fixtures
        .iter()
        .any(|fixture| fixture.name == "shrek-retold-30s-large-v3-turbo-cuda"));
    assert!(parsed
        .fixtures
        .iter()
        .any(|fixture| fixture.name == "shrek-retold-3m-large-v3-turbo-cuda"));
    assert!(parsed
        .fixtures
        .iter()
        .any(|fixture| fixture.name == "shrek-retold-10m-large-v3-turbo-cuda"));
}

#[test]
fn checked_in_rust_native_multi_input_bench_fixture_manifest_parses() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/parity/rust-native-multi-input-bench-fixtures.json");
    let bytes = fs::read(&fixture).expect("fixture manifest");
    let raw: serde_json::Value = serde_json::from_slice(&bytes).expect("valid manifest json");
    let parsed: native_whisperx::ParityFixtureSuite =
        serde_json::from_slice(&bytes).expect("valid manifest schema");

    assert!(parsed.fixtures.is_empty());
    assert_eq!(parsed.multi_input_fixtures.len(), 1);
    let fixture = &parsed.multi_input_fixtures[0];
    assert_eq!(fixture.name, "shrek-retold-5x3m-large-v3-turbo-cuda");
    assert!(!fixture.gating);
    assert_eq!(fixture.inputs.len(), 5);
    assert_eq!(fixture.clip_seconds_per_input, Some(180.0));
    assert!(fixture.inputs.iter().all(|input| input
        .to_string_lossy()
        .starts_with("audio/shrek-retold-5x3m-slice-")));
    assert_eq!(fixture.native_asr.model_id, "large-v3-turbo");
    assert_eq!(
        fixture.native_asr.device,
        native_whisperx::DevicePreference::Cuda
    );
    assert_eq!(fixture.native_asr.max_batch_size, Some(8));
    assert_eq!(fixture.vad.method, native_whisperx::VadMethod::Silero);
    assert!(fixture.alignment.enabled);
    assert_eq!(fixture.alignment.model_id, "facebook/wav2vec2-base-960h");
    assert!(fixture.output.basename.is_none());
    assert!(fixture.whisperx.compute_type.is_none());
    assert!(fixture
        .required_diagnostics
        .iter()
        .any(|diagnostic| diagnostic == "alignmentCuda=true"));
    assert!(fixture
        .required_diagnostics
        .iter()
        .any(|diagnostic| diagnostic == "alignmentDevice=cuda:0"));
    assert!(raw["multiInputFixtures"]
        .as_array()
        .expect("multi-input fixtures")
        .iter()
        .all(|fixture| fixture["alignment"].get("device").is_none()
            && fixture["whisperx"].get("computeType").is_none()
            && fixture["output"].get("basename").is_none()));
    let generated_clips = raw["metadata"]["generatedClips"]
        .as_array()
        .expect("generated clip metadata");
    assert_eq!(generated_clips.len(), 5);
    assert!(generated_clips.iter().all(|clip| {
        clip["durationSeconds"].as_u64() == Some(180)
            && clip["case"].as_str() == Some("shrek-retold-5x3m-large-v3-turbo-cuda")
    }));
    for offset in ["00:00:00", "00:18:00", "00:36:00", "00:54:00", "01:12:00"] {
        assert!(generated_clips
            .iter()
            .any(|clip| clip["sourceOffset"].as_str() == Some(offset)));
    }
}

#[test]
fn parity_matrix_uses_final_surface_statuses_only() {
    let matrix = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/parity-matrix.md");
    let matrix = fs::read_to_string(matrix).expect("parity matrix");
    let allowed = [
        "rust-native complete",
        "blocked",
        "reference-only",
        "intentionally unsupported",
    ];
    let mut checked_rows = 0;

    for line in matrix.lines() {
        if !line.starts_with("| ") || line.starts_with("| Area ") || line.starts_with("| ---") {
            continue;
        }
        let escaped = line.replace("\\|", "__PIPE__");
        let columns = escaped.split('|').map(str::trim).collect::<Vec<_>>();
        if columns.len() < 5 {
            continue;
        }
        let status = columns[3].trim_matches('`');
        if !allowed.contains(&status) {
            panic!("unexpected parity matrix status `{status}` in row `{line}`");
        }
        checked_rows += 1;
    }

    assert!(
        checked_rows >= 30,
        "expected CLI surface rows to be checked"
    );
}

#[test]
fn parity_fixture_manifest_accepts_gating_and_expected_outputs() {
    let parsed: native_whisperx::ParityFixtureSuite = serde_json::from_str(
        r#"{
          "fixtures": [
            {
              "name": "non-gating-output",
              "gating": false,
              "input": "audio/input.wav",
              "expectedOutputs": [
                {
                  "format": "json",
                  "path": "expected/output.json",
                  "comparison": "jsonSemantic"
                }
              ]
            }
          ]
        }"#,
    )
    .expect("manifest should parse");

    assert!(!parsed.fixtures[0].gating);
    assert_eq!(parsed.fixtures[0].expected_outputs.len(), 1);
}
