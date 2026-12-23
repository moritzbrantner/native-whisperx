//! `transcribe` argument handling and early failures.

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
#[cfg(feature = "media-decode")]
use std::process::Command as ProcessCommand;

use assert_cmd::Command;
use predicates::prelude::*;

#[cfg(unix)]
use crate::support::FakeWhisperx;
use crate::support::{command_stdout, q8_bundle_without, Q8_BUNDLE_FILES};

#[test]
fn q8_transcribe_rejects_incompatible_settings_before_media_or_model_work() {
    fn failure(bundle: Option<&Path>, extra: &[&str]) -> String {
        let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
        command.args([
            "transcribe",
            "definitely-missing-q8-input.wav",
            "--provider",
            "native",
            "--compute-type",
            "int8",
        ]);
        if let Some(bundle) = bundle {
            command.arg("--whisper-bundle").arg(bundle);
        }
        let output = command
            .args(extra)
            .output()
            .expect("Q8 rejection command should run");
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(
            !stderr.contains("native decode failed"),
            "configuration should fail before media decode: {stderr}"
        );
        assert!(
            !stderr.contains("model.q8_0.gguf metadata"),
            "configuration should fail before model validation: {stderr}"
        );
        stderr
    }

    let complete = q8_bundle_without(&[]);
    let partial = q8_bundle_without(&[
        "generation_config.json",
        "tokenizer.json",
        "preprocessor_config.json",
        "model.q8_0.gguf",
    ]);

    assert!(
        failure(Some(complete.path()), &["--device", "auto", "--no-align"])
            .contains("--device auto is not supported")
    );
    assert!(
        failure(Some(complete.path()), &["--device", "cuda", "--no-align"])
            .contains("--device cuda is not supported")
    );

    let missing_bundle = failure(None, &["--device", "cpu", "--no-align"]);
    assert!(missing_bundle.contains("--whisper-bundle is required"));
    for name in Q8_BUNDLE_FILES {
        assert!(missing_bundle.contains(name));
    }

    let partial_bundle = failure(Some(partial.path()), &["--device", "cpu", "--no-align"]);
    for name in [
        "generation_config.json",
        "tokenizer.json",
        "preprocessor_config.json",
        "model.q8_0.gguf",
    ] {
        assert!(partial_bundle.contains(name));
    }

    assert!(failure(Some(complete.path()), &["--device", "cpu"])
        .contains("alignment must be disabled with --no-align"));
    let translation = failure(
        Some(complete.path()),
        &[
            "--device",
            "cpu",
            "--no-align",
            "--task",
            "translate",
            "--translation-model",
            "Helsinki-NLP/opus-mt-de-en",
        ],
    );
    assert!(translation.contains("--task transcribe is required"));
    assert!(translation.contains("post-ASR translation must be disabled"));
    assert!(failure(
        Some(complete.path()),
        &["--device", "cpu", "--no-align", "--diarize"]
    )
    .contains("diarization must be disabled"));
}

#[test]
fn transcribe_help_lists_whisperx_386_contract() {
    let help = command_stdout(["transcribe", "--help"]);
    for expected in [
        "<INPUT>...",
        "--provider",
        "--audio-track",
        "--model",
        "--task",
        "--language",
        "--device",
        "--device-index",
        "--batch-size",
        "--compute-type",
        "--verbose [<VERBOSE>]",
        "--log-level",
        "--print-progress",
        "--report",
        "--no-align",
        "--align-model",
        "--model-dir",
        "--model-cache-only",
        "--translation-model",
        "--translation-bundle",
        "--translation-source-language",
        "--translation-target-language",
        "--translation-max-new-tokens",
        "--interpolate-method",
        "--return-char-alignments",
        "--vad-method",
        "--vad-onset",
        "--vad-offset",
        "--chunk-size",
        "--vad-model-bundle",
        "--vad-model-file",
        "--vad-input-name",
        "--vad-output-name",
        "--diarize",
        "--diarize-model",
        "--speaker-embeddings",
        "--hf-token",
        "--min-speakers",
        "--max-speakers",
        "--speaker-assignment-policy",
        "--scope",
        "--speaker-directory",
        "--no-speaker-library",
        "--temperature",
        "--best-of",
        "--beam-size",
        "--patience",
        "--length-penalty",
        "--suppress-tokens",
        "--suppress-numerals",
        "--initial-prompt",
        "--hotwords",
        "--condition-on-previous-text",
        "--fp16",
        "--compression-ratio-threshold",
        "--logprob-threshold",
        "--no-speech-threshold",
        "--threads",
        "--max-line-width",
        "--max-line-count",
        "--highlight-words",
        "--segment-resolution",
        "--output-dir",
        "--format",
        "all",
        "tsv",
        "aud",
        "native-json",
        "sentence",
        "chunk",
    ] {
        assert!(help.contains(expected), "help should contain `{expected}`");
    }
}

#[test]
fn transcribe_rejects_multi_device_index_with_a_whisperx_compatibility_hint() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("input.wav");
    fs::write(&input, b"not decoded because configuration fails first").expect("input fixture");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("transcribe")
        .arg(input)
        .args(["--device-index", "0,1"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "WhisperX accepts comma-separated device lists",
        ))
        .stderr(predicate::str::contains(
            "one native-whisperx process per CUDA device",
        ));
}

#[test]
fn transcribe_rejects_zero_native_decoder_threads_before_model_setup() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("input.wav");
    fs::write(&input, b"not decoded because configuration fails first").expect("input fixture");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("transcribe")
        .arg(input)
        .args(["--threads", "0"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "native --threads must be greater than zero",
        ));
}

#[test]
fn transcribe_rejects_negative_native_device_index() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("input.wav");
    fs::write(&input, b"not decoded because configuration fails first").expect("input fixture");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("transcribe")
        .arg(input)
        .arg("--device-index=-1")
        .assert()
        .failure()
        .stderr(predicate::str::contains("one non-negative integer"));
}

#[test]
fn transcribe_help_lists_metal_device() {
    let output = Command::cargo_bin("native-whisperx")
        .expect("binary should build")
        .args(["transcribe", "--help"])
        .output()
        .expect("help should run");
    let help = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success());
    for device in ["auto", "cpu", "cuda", "metal"] {
        assert!(
            help.contains(&format!("{device}:")),
            "--device help should describe `{device}`:\n{help}"
        );
    }
}

#[test]
fn transcribe_rejects_unknown_device_names() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["transcribe", "input.wav", "--device", "vulkan"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("possible values"))
        .stderr(predicate::str::contains("metal"));
}

#[test]
fn transcribe_rejects_nonzero_cuda_device_index_with_cpu() {
    let temp = tempfile::tempdir().expect("tempdir");
    let input = temp.path().join("input.wav");
    fs::write(&input, b"not decoded because configuration fails first").expect("input fixture");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("transcribe")
        .arg(input)
        .args(["--device", "cpu", "--device-index", "1"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot be used with --device cpu"))
        .stderr(predicate::str::contains("--device-index 0"))
        .stderr(predicate::str::contains("--device cuda"));
}

#[test]
fn transcribe_help_lists_auto_vad_default_and_explicit_choices() {
    let help = command_stdout(["transcribe", "--help"]);

    assert!(
        help.contains("--vad-method <VAD_METHOD>")
            && help.contains("[default: auto]")
            && help.contains("--vad_method")
            && help.contains("[possible values: auto, energy, pyannote, silero]"),
        "help should list auto as the VAD default while preserving explicit choices"
    );
}

#[test]
fn transcribe_segment_resolution_accepts_whisperx_values_and_legacy_alias() {
    for value in ["sentence", "chunk", "segment"] {
        let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
        command
            .args(["input.wav", "--segment_resolution", value, "--help"])
            .assert()
            .success()
            .stdout(predicate::str::contains("--segment-resolution"));
    }
}

#[test]
fn transcribe_help_lists_native_json_format() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["transcribe", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("native-json"))
        .stdout(predicate::str::contains("tsv"))
        .stdout(predicate::str::contains("aud"))
        .stdout(predicate::str::contains("output_format"));
}

#[test]
fn transcribe_rejects_highlight_without_alignment() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["input.wav", "--no_align", "--highlight_words"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("require alignment"));
}

#[test]
fn transcribe_rejects_max_line_width_without_alignment() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["input.wav", "--no_align", "--max_line_width", "42"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("require alignment"));
}

#[test]
fn transcribe_rejects_max_line_count_without_alignment() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["input.wav", "--no_align", "--max_line_count", "2"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("require alignment"));
}

#[test]
fn transcribe_rejects_native_translate_without_no_align() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["input.wav", "--task", "translate"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "native --task translate requires --translation-model or --translation-bundle",
        ));
}

#[test]
fn transcribe_rejects_audio_track_for_external_whisperx_before_decode() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args([
            "missing.mkv",
            "--audio-track",
            "1",
            "--provider",
            "external-whisperx",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "Python WhisperX product provider is retired",
        ))
        .stderr(predicate::str::contains("feature is disabled").not())
        .stderr(predicate::str::contains("decode").not());
}

#[cfg(feature = "media-decode")]
#[test]
fn transcribe_audio_track_reaches_selected_media_validation_before_model_loading() {
    assert_selected_media_test_runtime();
    let temp = tempfile::tempdir().expect("selected-media tempdir");
    let input = temp.path().join("two-spoken-audio-tracks.mkv");
    write_two_spoken_audio_track_media(&input);

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg(&input)
        .args(["--audio-track", "2", "--no-align", "--vad-method", "energy"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("invalid zero-based audio track 2"))
        .stderr(predicate::str::contains("available streams:"))
        .stderr(predicate::str::contains("audio-track=0"))
        .stderr(predicate::str::contains("audio-track=1"))
        .stderr(predicate::str::contains("before model loading"));
}

#[test]
fn transcribe_rejects_negative_or_missing_audio_track_values() {
    let mut negative = Command::cargo_bin("native-whisperx").expect("binary should build");
    negative
        .args(["missing.mkv", "--audio-track", "-1"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("'-1'"));

    let mut missing = Command::cargo_bin("native-whisperx").expect("binary should build");
    missing
        .args(["missing.mkv", "--audio-track"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "a value is required for '--audio-track <AUDIO_TRACK>'",
        ));
}

#[test]
fn transcribe_rejects_native_speaker_embeddings() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["input.wav", "--diarize", "--speaker_embeddings"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "native speaker embeddings require --diarize-model pyannote/... and --diarization-model-bundle",
        ));
}

#[test]
fn transcribe_rejects_native_explicit_pyannote_diarize_model() {
    let temp = tempfile::tempdir().expect("tempdir");
    let report = temp.path().join("report.json");
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args([
            "input.wav",
            "--diarize",
            "--diarize-model",
            "pyannote/speaker-diarization-community-1",
        ])
        .arg("--report")
        .arg(&report)
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "native pyannote diarization requires --diarization-model-bundle",
        ));
    assert!(
        !report.exists(),
        "missing resources must not produce a successful count report"
    );
}

#[test]
fn transcribe_rejects_native_diarization_bundle_without_pyannote_model() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args([
            "input.wav",
            "--diarization-model-bundle",
            "/models/pyannote-diarization",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "native --diarization-model-bundle requires --diarize-model pyannote/...",
        ));
}

#[test]
fn transcribe_rejects_native_pyannote_before_audio_io() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["input.wav", "--vad_method", "pyannote"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("pyannote"))
        .stderr(predicate::str::contains("native decode failed").not());
}

#[cfg(feature = "pyannote-vad")]
#[test]
fn transcribe_rejects_native_pyannote_without_bundle_before_audio_io() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["input.wav", "--vad-method", "pyannote"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("native pyannote VAD requires"))
        .stderr(predicate::str::contains("--vad-model-bundle"))
        .stderr(predicate::str::contains("native decode failed").not());
}

#[test]
fn transcribe_diarize_defaults_to_automatic_pyannote_resource_resolution() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args([
            "transcribe",
            "missing.wav",
            "--diarize",
            "--model-cache-only",
            "--no-align",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "failed to resolve automatic Workflow Composition resources before transcription",
        ))
        .stderr(predicate::str::contains("automatic pyannote VAD"))
        .stderr(predicate::str::contains("automatic pyannote diarization"))
        .stderr(predicate::str::contains("cache-only=true"));
}

#[test]
fn transcribe_explicit_lower_quality_diarization_does_not_use_automatic_pyannote_lookup() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args([
            "transcribe",
            "missing.wav",
            "--diarize",
            "--vad-method",
            "energy",
            "--diarize-model",
            "native-spectral-speaker-baseline",
            "--model-cache-only",
            "--no-align",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("native decode failed"))
        .stderr(predicate::str::contains("automatic pyannote").not());
}

#[cfg(not(feature = "silero-vad"))]
#[test]
fn transcribe_rejects_native_silero_without_feature_before_audio_io() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["input.wav", "--vad_method", "silero"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("silero-vad feature"));
}

#[cfg(feature = "silero-vad")]
#[test]
fn transcribe_rejects_native_silero_without_bundle_before_audio_io() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["input.wav", "--vad-method", "silero"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("native Silero VAD requires"))
        .stderr(predicate::str::contains("--vad-model-bundle"))
        .stderr(predicate::str::contains("native decode failed").not());
}

#[test]
fn native_transcribe_failure_prints_plain_progress_without_report_json() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args([
            "transcribe",
            "missing.wav",
            "--no-align",
            "--model-cache-only",
        ])
        .assert()
        .failure()
        .stdout(predicate::str::is_empty())
        .stderr(predicate::str::contains("progress run start total_files=1"))
        .stderr(predicate::str::contains(
            "progress file start index=1/1 input=missing.wav",
        ))
        .stderr(predicate::str::contains(
            "progress failure file=1 input=missing.wav task=none",
        ))
        .stderr(predicate::str::contains("automatic pyannote").not());
}

#[test]
fn transcribe_rejects_basename_with_multiple_inputs() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["one.wav", "two.wav", "--basename", "fixed"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("multiple input files"));
}

#[cfg(unix)]
#[test]
fn transcribe_expands_relative_glob_inputs() {
    let fake = FakeWhisperx::new();
    let audio_dir = fake.root().join("audio");
    fs::create_dir_all(&audio_dir).expect("audio dir");
    fs::write(audio_dir.join("b.wav"), b"fake audio").expect("b wav");
    fs::write(audio_dir.join("a.wav"), b"fake audio").expect("a wav");

    assert_native_inputs_reach_workflow(&fake, ["audio/*.wav"], 2, "audio/a.wav");
}

#[cfg(unix)]
#[test]
fn transcribe_expands_absolute_glob_inputs() {
    let fake = FakeWhisperx::new();
    let audio_dir = fake.root().join("absolute-audio");
    fs::create_dir_all(&audio_dir).expect("audio dir");
    let first = audio_dir.join("one.wav");
    let second = audio_dir.join("two.wav");
    fs::write(&first, b"fake audio").expect("one wav");
    fs::write(&second, b"fake audio").expect("two wav");
    let pattern = audio_dir.join("*.wav");

    assert_native_inputs_reach_workflow(
        &fake,
        [pattern.to_str().expect("pattern")],
        2,
        first.to_string_lossy().as_ref(),
    );
}

#[cfg(unix)]
#[test]
fn transcribe_accepts_common_finite_media_paths() {
    let fake = FakeWhisperx::new();
    fs::write(fake.root().join("input.mp3"), b"fake audio").expect("mp3");
    fs::write(fake.root().join("clip.mp4"), b"fake video audio").expect("mp4");

    assert_native_inputs_reach_workflow(&fake, ["input.mp3", "clip.mp4"], 2, "input.mp3");
}

#[cfg(unix)]
#[test]
fn transcribe_expands_mixed_media_glob_patterns() {
    let fake = FakeWhisperx::new();
    let media_dir = fake.root().join("media");
    fs::create_dir_all(&media_dir).expect("media dir");
    fs::write(media_dir.join("lecture.mp4"), b"fake video audio").expect("mp4");
    fs::write(media_dir.join("meeting.mp3"), b"fake audio").expect("mp3");
    fs::write(media_dir.join("notes.txt"), b"not media").expect("text");

    assert_native_inputs_reach_workflow(
        &fake,
        ["media/*.mp3", "media/*.mp4"],
        2,
        "media/meeting.mp3",
    );
}

#[cfg(unix)]
#[test]
fn transcribe_broad_glob_does_not_filter_unsupported_files() {
    let fake = FakeWhisperx::new();
    let media_dir = fake.root().join("media");
    fs::create_dir_all(&media_dir).expect("media dir");
    fs::write(media_dir.join("clip.mp3"), b"fake audio").expect("mp3");
    fs::write(media_dir.join("corrupted.bin"), b"not real media").expect("bin");

    assert_native_inputs_reach_workflow(&fake, ["media/*"], 2, "media/clip.mp3");
}

#[cfg(unix)]
#[test]
fn transcribe_accepts_concrete_input_with_glob_metacharacters() {
    let fake = FakeWhisperx::new();
    let input = "Shrek Retold - Full Movie [pM70TROZQsI].webm";
    fs::write(fake.root().join(input), b"fake audio").expect("input");

    assert_native_inputs_reach_workflow(&fake, [input], 1, input);
}

#[test]
fn transcribe_fails_unmatched_glob() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args(["transcribe", "missing-*.wav", "--no-align"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("matched no input files"))
        .stderr(predicate::str::contains("missing-*.wav"));
}

#[test]
fn transcribe_rejects_glob_directory_match() {
    let temp = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(temp.path().join("audio-dir")).expect("audio dir");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args(["transcribe", "audio-*", "--no-align"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("matched non-file input"))
        .stderr(predicate::str::contains("audio-dir"));
}

#[test]
fn transcribe_rejects_basename_after_glob_expands_to_multiple_inputs() {
    let temp = tempfile::tempdir().expect("tempdir");
    fs::write(temp.path().join("one.wav"), b"fake audio").expect("one wav");
    fs::write(temp.path().join("two.wav"), b"fake audio").expect("two wav");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args(["transcribe", "*.wav", "--basename", "fixed"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("multiple input files"));
}

#[test]
fn transcribe_rejects_basename_after_mixed_media_globs_expand_to_multiple_inputs() {
    let temp = tempfile::tempdir().expect("tempdir");
    fs::write(temp.path().join("one.mp3"), b"fake audio").expect("one mp3");
    fs::write(temp.path().join("two.mp4"), b"fake video audio").expect("two mp4");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args(["transcribe", "*.mp3", "*.mp4", "--basename", "fixed"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("multiple input files"));
}

#[test]
fn transcribe_rejects_explicit_output_dir_collisions() {
    let temp = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(temp.path().join("day1")).expect("day1");
    fs::create_dir_all(temp.path().join("day2")).expect("day2");
    fs::write(temp.path().join("day1/audio.wav"), b"fake audio").expect("day1 audio");
    fs::write(temp.path().join("day2/audio.wav"), b"fake audio").expect("day2 audio");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args([
            "transcribe",
            "day1/audio.wav",
            "day2/audio.wav",
            "--output-dir",
            "out",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("output basename collision"))
        .stderr(predicate::str::contains("audio"))
        .stderr(predicate::str::contains("day1/audio.wav"))
        .stderr(predicate::str::contains("day2/audio.wav"));
}

#[test]
fn transcribe_rejects_explicit_output_dir_collisions_for_media_inputs() {
    let temp = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(temp.path().join("day1")).expect("day1");
    fs::create_dir_all(temp.path().join("day2")).expect("day2");
    fs::write(temp.path().join("day1/audio.mp3"), b"fake audio").expect("day1 audio");
    fs::write(temp.path().join("day2/audio.mp4"), b"fake video audio").expect("day2 audio");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args([
            "transcribe",
            "day1/audio.mp3",
            "day2/audio.mp4",
            "--output-dir",
            "out",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("output basename collision"))
        .stderr(predicate::str::contains("audio"))
        .stderr(predicate::str::contains("day1/audio.mp3"))
        .stderr(predicate::str::contains("day2/audio.mp4"));
}

#[cfg(unix)]
#[test]
fn transcribe_allows_same_stem_without_output_dir() {
    let fake = FakeWhisperx::new();
    let first_dir = fake.root().join("day1");
    let second_dir = fake.root().join("day2");
    fs::create_dir_all(&first_dir).expect("day1");
    fs::create_dir_all(&second_dir).expect("day2");
    fs::write(first_dir.join("audio.wav"), b"fake audio").expect("day1 audio");
    fs::write(second_dir.join("audio.wav"), b"fake audio").expect("day2 audio");

    assert_native_inputs_reach_workflow(
        &fake,
        ["day1/audio.wav", "day2/audio.wav"],
        2,
        "day1/audio.wav",
    );
}

#[cfg(unix)]
#[test]
fn transcribe_uses_input_local_output_for_media_inputs_without_output_dir() {
    let fake = FakeWhisperx::new();
    let first_dir = fake.root().join("day1");
    let second_dir = fake.root().join("day2");
    fs::create_dir_all(&first_dir).expect("day1");
    fs::create_dir_all(&second_dir).expect("day2");
    fs::write(first_dir.join("audio.mp3"), b"fake audio").expect("day1 audio");
    fs::write(second_dir.join("audio.mp4"), b"fake video audio").expect("day2 audio");

    assert_native_inputs_reach_workflow(
        &fake,
        ["day1/audio.mp3", "day2/audio.mp4"],
        2,
        "day1/audio.mp3",
    );
}

#[cfg(unix)]
#[test]
fn transcribe_rejects_retired_python_provider_without_spawning() {
    let temp = tempfile::tempdir().expect("tempdir");
    let fake = temp.path().join("whisperx");
    let marker = temp.path().join("spawned");
    fs::write(
        &fake,
        "#!/usr/bin/env sh\nset -eu\ntouch \"$NATIVE_WHISPERX_TEST_MARKER\"\n",
    )
    .expect("fake WhisperX");
    let mut permissions = fs::metadata(&fake).expect("metadata").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&fake, permissions).expect("chmod");
    fs::write(temp.path().join("input.wav"), b"fake audio").expect("input");
    let original_path = std::env::var_os("PATH").unwrap_or_default();
    let test_path = format!(
        "{}:{}",
        temp.path().display(),
        original_path.to_string_lossy()
    );

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .env("PATH", test_path)
        .env("NATIVE_WHISPERX_TEST_MARKER", &marker)
        .args(["input.wav", "--provider", "external-whisperx"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "Python WhisperX product provider is retired",
        ))
        .stderr(predicate::str::contains("--provider native"))
        .stderr(predicate::str::contains("parity"));

    assert!(
        !marker.exists(),
        "normal transcribe must not spawn WhisperX, even with compatibility enabled"
    );
}

#[test]
fn unsupported_native_controls_explain_limits_without_python_fallback() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["missing.wav", "--hotwords", "proper nouns", "--no-align"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "hotwords are a faster-whisper prompt biasing feature",
        ))
        .stderr(predicate::str::contains("--provider external-whisperx").not());
}

#[test]
fn external_translate_help_parses_without_running_audio() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args([
            "input.wav",
            "--task",
            "translate",
            "--provider",
            "external-whisperx",
            "--help",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("--provider"));
}

#[test]
fn verbose_bool_forms_parse_before_help() {
    for args in [
        vec!["input.wav", "--verbose", "--help"],
        vec!["input.wav", "--verbose", "false", "--help"],
    ] {
        let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
        command
            .args(args)
            .assert()
            .success()
            .stdout(predicate::str::contains("--verbose"));
    }
}

#[test]
fn transcribe_no_align_alias_normalizes_to_disabled_alignment() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["input.wav", "--no_align", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("--no-align"))
        .stdout(predicate::str::contains("--whisper-bundle"));
}

#[cfg(feature = "media-decode")]
fn assert_selected_media_test_runtime() {
    let ffmpeg = ProcessCommand::new("ffmpeg").arg("-version").output();
    let ffprobe = ProcessCommand::new("ffprobe").arg("-version").output();
    let flite = ProcessCommand::new("ffmpeg")
        .args(["-hide_banner", "-h", "filter=flite"])
        .output();
    assert!(
        ffmpeg.is_ok_and(|output| output.status.success()),
        "selected-media CLI tests require ffmpeg on PATH"
    );
    assert!(
        ffprobe.is_ok_and(|output| output.status.success()),
        "selected-media CLI tests require ffprobe on PATH"
    );
    assert!(
        flite.is_ok_and(|output| {
            output.status.success()
                && String::from_utf8_lossy(&output.stdout).contains("Filter flite")
        }),
        "selected-media CLI tests require FFmpeg's deterministic flite speech filter"
    );
}

#[cfg(feature = "media-decode")]
fn write_two_spoken_audio_track_media(path: &Path) {
    let output = ProcessCommand::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=16x16:d=4:r=10",
            "-f",
            "lavfi",
            "-i",
            "flite=text='the first selected audio track says hello':voice=kal",
            "-f",
            "lavfi",
            "-i",
            "flite=text='the second selected audio track says goodbye now':voice=slt",
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-map",
            "2:a:0",
            "-c:v",
            "ffv1",
            "-c:a",
            "pcm_s16le",
            "-disposition:a:0",
            "default",
            "-disposition:a:1",
            "0",
            "-t",
            "4",
        ])
        .arg(path)
        .output()
        .expect("ffmpeg should start");
    assert!(
        output.status.success(),
        "ffmpeg failed to create spoken selected-media fixture: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(unix)]
fn assert_native_inputs_reach_workflow<const N: usize>(
    fake: &FakeWhisperx,
    inputs: [&str; N],
    count: usize,
    first: &str,
) {
    let mut command = fake.command();
    command
        .current_dir(fake.root())
        .arg("transcribe")
        .args(inputs)
        .args(["--no-align", "--vad-method", "energy", "--model-cache-only"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(format!(
            "progress run start total_files={count}"
        )))
        .stderr(predicate::str::contains(format!(
            "progress file start index=1/{count} input={first}"
        )))
        .stderr(predicate::str::contains("output basename collision").not());
    assert!(
        !fake.argv_path().exists(),
        "native input handling must not spawn the oracle"
    );
}
