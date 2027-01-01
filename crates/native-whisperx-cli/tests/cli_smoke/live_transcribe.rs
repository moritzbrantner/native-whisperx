//! `live-transcribe` with a fake FFmpeg feed.

#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::io::{BufRead, BufReader};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Child, Command as ProcessCommand, Stdio};
#[cfg(unix)]
use std::time::{Duration, Instant};

use assert_cmd::Command;
use predicates::prelude::*;

use crate::support::command_stdout;
#[cfg(unix)]
use crate::support::ChildGuard;

#[test]
fn live_transcribe_help_lists_live_feed_options() {
    let help = command_stdout(["live-transcribe", "--help"]);
    for expected in [
        "<SOURCE>",
        "--model",
        "--model-dir",
        "--model-cache-only",
        "--language",
        "--ffmpeg-bin",
        "--ffmpeg-input-option",
        "--ffmpeg-output-option",
        "--window-seconds",
        "--hop-seconds",
        "--finalize-lag-seconds",
        "--max-buffer-lag-seconds",
    ] {
        assert!(help.contains(expected), "help should contain `{expected}`");
    }
}

#[test]
fn live_transcribe_parses_live_feed_options_before_help() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args([
            "live-transcribe",
            "rtsp://example.test/live",
            "--model",
            "tiny.en",
            "--model-dir",
            "models",
            "--model-cache-only",
            "--language",
            "en",
            "--ffmpeg-bin",
            "custom-ffmpeg",
            "--ffmpeg-input-option",
            "-rtsp_transport",
            "--ffmpeg-input-option",
            "tcp",
            "--ffmpeg-output-option",
            "-hide_banner",
            "--window-seconds",
            "5",
            "--hop-seconds",
            "2.5",
            "--finalize-lag-seconds",
            "5",
            "--max-buffer-lag-seconds",
            "30",
            "--help",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("--ffmpeg-input-option"))
        .stdout(predicate::str::contains("--max-buffer-lag-seconds"));
}

#[test]
fn live_transcribe_prints_ffmpeg_plan_without_launching_ffmpeg() {
    let output = Command::cargo_bin("native-whisperx")
        .expect("binary should build")
        .args([
            "live-transcribe",
            "rtsp://example.test/live",
            "--ffmpeg-bin",
            "custom-ffmpeg",
            "--ffmpeg-input-option",
            "-rtsp_transport",
            "--ffmpeg-input-option",
            "tcp",
            "--ffmpeg-output-option",
            "-hide_banner",
            "--print-ffmpeg-plan",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let plan: serde_json::Value = serde_json::from_slice(&output).expect("ffmpeg plan json");

    assert_eq!(plan["program"], "custom-ffmpeg");
    assert_eq!(
        plan["args"],
        serde_json::json!([
            "-rtsp_transport",
            "tcp",
            "-i",
            "rtsp://example.test/live",
            "-vn",
            "-hide_banner",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-f",
            "f32le",
            "pipe:1"
        ])
    );
}

#[cfg(unix)]
#[test]
fn live_transcribe_runs_fake_ffmpeg_and_emits_jsonl_events() {
    let temp = tempfile::tempdir().expect("tempdir");
    let ffmpeg = fake_ffmpeg_script(temp.path(), 7.5, 0);

    let output = Command::cargo_bin("native-whisperx")
        .expect("binary should build")
        .args([
            "live-transcribe",
            "fake-live-source",
            "--ffmpeg-bin",
            ffmpeg.to_str().expect("script path utf8"),
            "--model",
            "tiny.en",
            "--language",
            "en",
            "--__fake-live-asr-text",
            "hello world",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let events = jsonl_events(&output);
    let event_names = events
        .iter()
        .map(|event| event["event"].as_str().expect("event name"))
        .collect::<Vec<_>>();
    let sequences = events
        .iter()
        .map(|event| event["sequence"].as_u64().expect("sequence"))
        .collect::<Vec<_>>();

    assert!(event_names.starts_with(&["sessionStarted", "partial"]));
    assert!(event_names.contains(&"final"));
    assert_eq!(event_names.last(), Some(&"sessionEnded"));
    assert_eq!(sequences, (0..sequences.len() as u64).collect::<Vec<_>>());
    assert_eq!(events[0]["sampleRate"], 16000);
    assert_eq!(events[0]["channels"], 1);
    assert_eq!(events[0]["modelId"], "tiny.en");
    assert_eq!(events[0]["language"], "en");
    assert!(events
        .iter()
        .any(|event| event["event"] == "partial" && event["windowStartAtUtc"].is_string()));
    assert!(events.iter().any(|event| event["event"] == "final"
        && event["startSeconds"] == 0.4
        && event["startAtUtc"].is_string()
        && event["text"] == "hello world"));
    assert_eq!(
        events.last().expect("session ended")["reason"],
        serde_json::json!("completed")
    );
}

#[cfg(unix)]
#[test]
fn live_transcribe_makes_pending_text_final_when_the_feed_ends() {
    let temp = tempfile::tempdir().expect("tempdir");
    // One window: the feed ends before the text is older than the finalize lag.
    let ffmpeg = fake_ffmpeg_script(temp.path(), 5.0, 0);

    let output = Command::cargo_bin("native-whisperx")
        .expect("binary should build")
        .args([
            "live-transcribe",
            "fake-live-source",
            "--ffmpeg-bin",
            ffmpeg.to_str().expect("script path utf8"),
            "--__fake-live-asr-text",
            "hello world",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let events = jsonl_events(&output);
    let event_names = events
        .iter()
        .map(|event| event["event"].as_str().expect("event name"))
        .collect::<Vec<_>>();

    assert_eq!(
        event_names,
        ["sessionStarted", "partial", "final", "sessionEnded"]
    );
    assert_eq!(events[1]["text"], "hello world");
    assert_eq!(events[2]["text"], "hello world");
    assert_eq!(events[3]["finalSegmentCount"], 1);
}

#[cfg(unix)]
#[test]
fn live_transcribe_emits_error_and_exits_nonzero_when_buffer_lag_exceeds_limit() {
    let temp = tempfile::tempdir().expect("tempdir");
    let ffmpeg = fake_ffmpeg_script(temp.path(), 5.25, 0);

    let output = Command::cargo_bin("native-whisperx")
        .expect("binary should build")
        .args([
            "live-transcribe",
            "fake-live-source",
            "--ffmpeg-bin",
            ffmpeg.to_str().expect("script path utf8"),
            "--max-buffer-lag-seconds",
            "0.001",
            "--__fake-live-asr-text",
            "hello world",
        ])
        .assert()
        .failure()
        .get_output()
        .stdout
        .clone();
    let events = jsonl_events(&output);

    assert!(events.iter().any(|event| {
        event["event"] == "error"
            && event["message"]
                .as_str()
                .is_some_and(|message| message.contains("processing fell behind live input"))
            && event["recoverable"] == false
    }));
    assert_eq!(
        events.last().expect("session ended")["reason"],
        serde_json::json!("error")
    );
}

#[cfg(unix)]
#[test]
fn live_transcribe_stops_the_feed_after_an_error() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut child = ChildGuard(live_transcribe_endless_feed(
        temp.path(),
        &["--max-buffer-lag-seconds", "0.001"],
    ));

    assert!(
        exits_within(&mut child.0, Duration::from_secs(30)),
        "live-transcribe waits for a feed that never ends"
    );
    assert!(!child.0.wait().expect("exit status").success());
}

#[cfg(unix)]
#[test]
fn live_transcribe_stops_when_nobody_reads_its_events() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut child = ChildGuard(live_transcribe_endless_feed(temp.path(), &[]));
    let mut events = BufReader::new(child.0.stdout.take().expect("piped stdout")).lines();
    assert!(events.any(|line| line.expect("event").contains("\"partial\"")));
    drop(events);

    assert!(
        exits_within(&mut child.0, Duration::from_secs(30)),
        "live-transcribe keeps running without a reader"
    );
    assert!(!child.0.wait().expect("exit status").success());
}

/// Starts `live-transcribe` on a feed that never ends.
#[cfg(unix)]
fn live_transcribe_endless_feed(temp: &Path, extra_args: &[&str]) -> Child {
    let ffmpeg = fake_ffmpeg_script(temp, 0.0, 0);
    fs::write(&ffmpeg, "#!/bin/sh\nexec cat /dev/zero\n").expect("endless feed script");
    ProcessCommand::new(assert_cmd::cargo::cargo_bin("native-whisperx"))
        .args(["live-transcribe", "fake-live-source", "--ffmpeg-bin"])
        .arg(&ffmpeg)
        .args(["--__fake-live-asr-text", "hello world"])
        .args(extra_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("live-transcribe starts")
}

#[cfg(unix)]
fn exits_within(child: &mut Child, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if child.try_wait().expect("child status").is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[cfg(unix)]
fn fake_ffmpeg_script(temp: &Path, seconds: f64, exit_code: i32) -> PathBuf {
    let pcm = temp.join("fake-live.pcm");
    fs::write(&pcm, f32le_silence(seconds)).expect("fake PCM");
    let script = temp.join("fake-ffmpeg.sh");
    fs::write(
        &script,
        format!("#!/bin/sh\ncat '{}'\nexit {exit_code}\n", pcm.display()),
    )
    .expect("fake ffmpeg script");
    let mut permissions = fs::metadata(&script)
        .expect("script metadata")
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&script, permissions).expect("script executable");
    script
}

#[cfg(unix)]
fn f32le_silence(seconds: f64) -> Vec<u8> {
    let sample_count = (seconds * 16_000.0).round() as usize;
    (0..sample_count)
        .flat_map(|_| 0.0_f32.to_le_bytes())
        .collect()
}

fn jsonl_events(output: &[u8]) -> Vec<serde_json::Value> {
    std::str::from_utf8(output)
        .expect("utf8 jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).expect("json event"))
        .collect()
}
