use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as ProcessCommand, Stdio};
#[cfg(unix)]
use std::time::{Duration, Instant};

const Q8_BUNDLE_FILES: [&str; 5] = [
    "config.json",
    "generation_config.json",
    "tokenizer.json",
    "preprocessor_config.json",
    "model.q8_0.gguf",
];

fn q8_bundle_without(missing: &[&str]) -> tempfile::TempDir {
    let bundle = tempfile::tempdir().expect("Q8 bundle tempdir");
    for name in Q8_BUNDLE_FILES {
        if !missing.contains(&name) {
            fs::write(bundle.path().join(name), []).expect("write empty Q8 bundle member");
        }
    }
    bundle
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
fn speakers_path_local_scope_prints_project_speaker_directory() {
    let temp = tempfile::tempdir().expect("tempdir");
    let expected = temp.path().join(".native-whisperx/speakers");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args(["speakers", "path", "--scope", "local"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            expected.to_string_lossy().as_ref().to_string(),
        ));
}

#[test]
fn speakers_path_auto_prefers_existing_local_speaker_directory() {
    let temp = tempfile::tempdir().expect("tempdir");
    let local = temp.path().join(".native-whisperx/speakers");
    fs::create_dir_all(&local).expect("local speaker directory");
    let global_root = temp.path().join("global-data");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .env("XDG_DATA_HOME", &global_root)
        .args(["speakers", "path"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            local.to_string_lossy().as_ref().to_string(),
        ));
}

#[test]
fn speakers_path_explicit_directory_overrides_local_directory() {
    let temp = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(temp.path().join(".native-whisperx/speakers"))
        .expect("local speaker directory");
    let expected = temp.path().join("controlled-speakers");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args([
            "speakers",
            "path",
            "--speaker-directory",
            "controlled-speakers",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            expected.to_string_lossy().as_ref().to_string(),
        ));
}

#[test]
fn speakers_path_accepts_speaker_store_alias() {
    let temp = tempfile::tempdir().expect("tempdir");
    let expected = temp.path().join("controlled-speakers");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args(["speakers", "path", "--speaker-store", "controlled-speakers"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            expected.to_string_lossy().as_ref().to_string(),
        ));
}

#[test]
fn speakers_path_rejects_conflicting_directory_and_store_aliases() {
    let temp = tempfile::tempdir().expect("tempdir");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args([
            "speakers",
            "path",
            "--speaker-directory",
            "one",
            "--speaker-store",
            "two",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "--speaker-directory and --speaker-store must point to the same path",
        ));
}

#[cfg(target_os = "linux")]
#[test]
fn speakers_path_global_scope_uses_xdg_data_home_convention() {
    let temp = tempfile::tempdir().expect("tempdir");
    let global_root = temp.path().join("global-data");
    let expected = global_root.join("native-whisperx/speakers");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .env("XDG_DATA_HOME", &global_root)
        .args(["speakers", "path", "--scope", "global"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            expected.to_string_lossy().as_ref().to_string(),
        ));
}

#[test]
fn speakers_validate_accepts_valid_speaker_library() {
    let temp = tempfile::tempdir().expect("tempdir");
    let directory = temp.path().join("speakers");
    fs::create_dir_all(&directory).expect("speaker directory");
    fs::write(directory.join("library.json"), valid_speaker_library_json()).expect("library");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["speakers", "validate", "--speaker-directory"])
        .arg(&directory)
        .assert()
        .success()
        .stdout(predicate::str::contains("Speaker Library valid"))
        .stdout(predicate::str::contains("profiles: 1"));
}

#[test]
fn speakers_validate_reports_specific_error_for_incompatible_library() {
    let temp = tempfile::tempdir().expect("tempdir");
    let directory = temp.path().join("speakers");
    fs::create_dir_all(&directory).expect("speaker directory");
    fs::write(
        directory.join("library.json"),
        valid_speaker_library_json().replace("\"values\": [1.0, 0.0]", "\"values\": [2.0, 0.0]"),
    )
    .expect("library");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["speakers", "validate", "--speaker-directory"])
        .arg(&directory)
        .assert()
        .failure()
        .stderr(predicate::str::contains("malformed or incompatible"))
        .stderr(predicate::str::contains("normalized"));
}

#[test]
fn speakers_list_excludes_drafts_by_default() {
    let temp = tempfile::tempdir().expect("tempdir");
    let directory = temp.path().join("speakers");
    fs::create_dir_all(&directory).expect("speaker directory");
    fs::write(
        directory.join("library.json"),
        draft_and_confirmed_speaker_library_json(),
    )
    .expect("library");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    let output = command
        .args(["speakers", "list", "--speaker-directory"])
        .arg(&directory)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let profiles: serde_json::Value = serde_json::from_slice(&output).expect("profiles json");

    assert_eq!(profiles.as_array().expect("profiles").len(), 1);
    assert_eq!(profiles[0]["speakerId"], "speaker-a");
    assert_eq!(profiles[0]["status"], "confirmed");
}

#[test]
fn speakers_list_include_drafts_outputs_confirmed_and_draft_profiles() {
    let temp = tempfile::tempdir().expect("tempdir");
    let directory = temp.path().join("speakers");
    fs::create_dir_all(&directory).expect("speaker directory");
    fs::write(
        directory.join("library.json"),
        draft_and_confirmed_speaker_library_json(),
    )
    .expect("library");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    let output = command
        .args(["speakers", "list", "--speaker-store"])
        .arg(&directory)
        .arg("--include-drafts")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let profiles: serde_json::Value = serde_json::from_slice(&output).expect("profiles json");

    let profiles = profiles.as_array().expect("profiles");
    assert_eq!(profiles.len(), 2);
    assert!(profiles
        .iter()
        .any(|profile| profile["speakerId"] == "draft-speaker-b" && profile["status"] == "draft"));
}

#[test]
fn speakers_list_missing_library_outputs_empty_json_array() {
    let temp = tempfile::tempdir().expect("tempdir");
    let directory = temp.path().join("speakers");
    fs::create_dir_all(&directory).expect("speaker directory");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .args(["speakers", "list", "--speaker-directory"])
        .arg(&directory)
        .assert()
        .success()
        .stdout(predicate::str::contains("[]"));
}

#[test]
fn speakers_rebuild_trace_uses_local_project_scan_root_by_default() {
    let temp = tempfile::tempdir().expect("tempdir");
    let directory = temp.path().join(".native-whisperx/speakers");
    fs::create_dir_all(&directory).expect("speaker directory");
    fs::write(directory.join("library.json"), valid_speaker_library_json()).expect("library");
    fs::write(
        temp.path().join("transcript.json"),
        r#"{"segments": [{"id": 0, "start": 0.0, "end": 1.25, "text": "hello", "speaker": "speaker-a"}]}"#,
    )
    .expect("transcript");
    fs::write(temp.path().join("transcript.srt"), "ignored").expect("srt");
    fs::write(temp.path().join("broken.json"), "{").expect("broken json");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .args(["speakers", "rebuild-trace", "--scope", "local"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Speaker Trace rebuilt"))
        .stdout(predicate::str::contains("speakers: 1"))
        .stdout(predicate::str::contains("errors: 1"))
        .stderr(predicate::str::contains("broken.json"))
        .stderr(predicate::str::contains("malformed transcript JSON"));

    let trace = fs::read_to_string(directory.join("speaker-trace.json")).expect("trace");
    assert!(trace.contains("\"profileId\": \"speaker-a\""));
    assert!(trace.contains("\"segmentCount\": 1"));
    assert!(trace.contains("\"totalDuration\": 1.25"));
    assert!(trace.contains("\"snippet\": \"hello\""));
    assert!(!trace.contains("transcript.srt"));
}

#[cfg(target_os = "linux")]
#[test]
fn speakers_rebuild_trace_global_scope_requires_scan_root() {
    let temp = tempfile::tempdir().expect("tempdir");
    let global_root = temp.path().join("global-data");

    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .current_dir(temp.path())
        .env("XDG_DATA_HOME", &global_root)
        .args(["speakers", "rebuild-trace", "--scope", "global"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("require --scan-root"));
}

#[test]
fn speakers_open_print_url_prints_bare_loopback_url() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .args(["speakers", "open", "--scope", "local", "--print-url"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn speakers open");
    let stdout = child.stdout.take().expect("stdout");
    let mut child = ChildGuard(child);
    let mut stdout = BufReader::new(stdout);
    let mut first_line = String::new();
    stdout.read_line(&mut first_line).expect("url line");

    assert!(
        first_line.starts_with("http://127.0.0.1:"),
        "expected bare loopback URL, got {first_line}"
    );

    child.stop();
}

#[test]
fn speakers_open_no_browser_serves_read_only_loopback_state() {
    let temp = tempfile::tempdir().expect("tempdir");
    let directory = temp.path().join(".native-whisperx/speakers");
    fs::create_dir_all(&directory).expect("speaker directory");
    fs::write(directory.join("library.json"), valid_speaker_library_json()).expect("library");
    fs::write(
        directory.join("speaker-trace.json"),
        r#"{
          "version": 1,
          "scanRoot": "/tmp/native-whisperx-test-output",
          "speakers": [{
            "kind": "enrolled",
            "profileId": "speaker-a",
            "label": "Speaker A",
            "files": [{
              "sourceFile": "/tmp/native-whisperx-test-output/transcript.json",
              "segmentCount": 2,
              "totalDuration": 2.5,
              "spans": [
                {"startSeconds": 0.0, "endSeconds": 1.0, "snippet": "hello"},
                {"startSeconds": 1.0, "endSeconds": 2.5, "snippet": "world"}
              ]
            }]
          }],
          "errors": []
        }"#,
    )
    .expect("trace");

    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .args(["speakers", "open", "--scope", "local", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn speakers open");
    let stdout = child.stdout.take().expect("stdout");
    let mut child = ChildGuard(child);
    let mut stdout = BufReader::new(stdout);
    let mut first_line = String::new();
    stdout.read_line(&mut first_line).expect("url line");
    let url = extract_url(&first_line);

    assert!(
        url.starts_with("http://127.0.0.1:"),
        "expected loopback URL, got {url}"
    );

    let base = url.trim_end_matches('/');
    let (status, headers, html) = http_response("GET", base, &[], None);
    assert_eq!(status, 200);
    assert!(headers.contains("Content-Type: text/html; charset=utf-8"));
    assert!(headers.contains("X-Content-Type-Options: nosniff"));
    assert!(
        html.contains("window.nativeWhisperxSessionToken"),
        "root page should expose the Speaker Directory session token"
    );
    // The React shell and its assets are embedded only with the default
    // `speaker-directory-ui` feature; without it the page is a placeholder.
    if cfg!(feature = "speaker-directory-ui") {
        assert!(
            html.find("window.nativeWhisperxSessionToken") < html.find(r#"type="module""#),
            "session token must be injected before the React bundle starts"
        );
        assert!(
            html.contains(r#"<div id="root"></div>"#),
            "root page should serve the React application shell"
        );
        assert!(
            !html.contains("const sessionToken"),
            "root page should not serve the previous embedded static implementation"
        );
        let script_path = html_asset_path(&html, r#"src=""#);
        let stylesheet_path = html_asset_path(&html, r#"href=""#);

        let (status, headers, script) =
            http_response("GET", &format!("{base}{script_path}"), &[], None);
        assert_eq!(status, 200);
        assert!(headers.contains("Content-Type: text/javascript; charset=utf-8"));
        assert!(headers.contains("X-Content-Type-Options: nosniff"));
        assert!(script.contains("nativeWhisperxSessionToken"));

        let (status, headers, stylesheet) =
            http_response("GET", &format!("{base}{stylesheet_path}"), &[], None);
        assert_eq!(status, 200);
        assert!(headers.contains("Content-Type: text/css; charset=utf-8"));
        assert!(headers.contains("X-Content-Type-Options: nosniff"));
        assert!(stylesheet.contains(":root"));
    }

    let (status, body) = http_request("GET", &format!("{}/api/state", url.trim_end_matches('/')));
    assert_eq!(status, 200);
    let state: serde_json::Value = serde_json::from_str(&body).expect("state json");
    assert_eq!(state["scope"], "local");
    assert_eq!(state["path"], directory.to_string_lossy().as_ref());
    assert_eq!(state["library"]["status"], "valid");
    assert_eq!(state["library"]["profileCount"], 1);
    assert_eq!(state["profiles"][0]["id"], "speaker-a");
    assert_eq!(state["profiles"][0]["label"], "Speaker A");
    assert_eq!(state["profiles"][0]["metadata"]["note"], "fixture");
    assert_eq!(state["trace"]["status"], "valid");
    assert_eq!(state["trace"]["speakers"][0]["profileId"], "speaker-a");
    assert_eq!(
        state["trace"]["speakers"][0]["files"][0]["sourceFile"],
        "/tmp/native-whisperx-test-output/transcript.json"
    );
    assert_eq!(state["trace"]["speakers"][0]["files"][0]["segmentCount"], 2);
    assert_eq!(
        state["trace"]["speakers"][0]["files"][0]["totalDuration"],
        2.5
    );
    assert_eq!(
        state["trace"]["speakers"][0]["files"][0]["spans"][0]["snippet"],
        "hello"
    );

    let (status, body) = http_request("POST", &format!("{}/api/state", url.trim_end_matches('/')));
    assert_eq!(status, 405);
    assert!(body.contains("does not support this request"));

    child.stop();
}

#[test]
fn speakers_open_no_browser_rescans_trace_with_session_token() {
    let temp = tempfile::tempdir().expect("tempdir");
    let directory = temp.path().join(".native-whisperx/speakers");
    fs::create_dir_all(&directory).expect("speaker directory");
    fs::write(directory.join("library.json"), valid_speaker_library_json()).expect("library");
    fs::write(
        temp.path().join("transcript.json"),
        r#"{"segments": [{"id": 0, "start": 0.0, "end": 1.25, "text": "hello", "speaker": "speaker-a"}]}"#,
    )
    .expect("transcript");
    fs::write(temp.path().join("transcript.srt"), "ignored").expect("srt");

    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .args(["speakers", "open", "--scope", "local", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn speakers open");
    let stdout = child.stdout.take().expect("stdout");
    let mut child = ChildGuard(child);
    let mut stdout = BufReader::new(stdout);
    let mut first_line = String::new();
    stdout.read_line(&mut first_line).expect("url line");
    let url = extract_url(&first_line);
    let base = url.trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);

    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/trace/rebuild"),
        &[],
        Some("{}"),
    );
    assert_eq!(status, 403);
    assert!(body.contains("missing or invalid"));
    assert!(!directory.join("speaker-trace.json").exists());

    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/trace/rebuild"),
        &[("X-Native-Whisperx-Session-Token", &token)],
        Some("{}"),
    );
    assert_eq!(status, 200, "{body}");
    let response: serde_json::Value = serde_json::from_str(&body).expect("rescan json");
    assert_eq!(response["report"]["stats"]["scannedFiles"], 3);
    assert_eq!(response["report"]["stats"]["acceptedEntries"], 1);
    assert_eq!(response["report"]["stats"]["ignoredNonJsonFiles"], 1);
    assert_eq!(response["report"]["stats"]["malformedJsonErrors"], 0);
    assert_eq!(response["state"]["trace"]["status"], "valid");
    assert_eq!(
        response["state"]["trace"]["speakers"][0]["profileId"],
        "speaker-a"
    );
    assert_eq!(
        response["state"]["trace"]["speakers"][0]["files"][0]["spans"][0]["snippet"],
        "hello"
    );

    let trace = fs::read_to_string(directory.join("speaker-trace.json")).expect("trace");
    assert!(trace.contains("\"profileId\": \"speaker-a\""));
    assert!(!trace.contains("transcript.srt"));

    child.stop();
}

#[test]
fn speakers_open_no_browser_rescan_reports_malformed_json_errors() {
    let temp = tempfile::tempdir().expect("tempdir");
    let directory = temp.path().join(".native-whisperx/speakers");
    fs::create_dir_all(&directory).expect("speaker directory");
    fs::write(directory.join("library.json"), valid_speaker_library_json()).expect("library");
    fs::write(
        temp.path().join("valid.json"),
        r#"{"segments": [{"id": 0, "start": 0.0, "end": 1.0, "text": "ok", "speaker": "speaker-a"}]}"#,
    )
    .expect("valid json");
    fs::write(temp.path().join("broken.json"), "{").expect("broken json");
    fs::write(temp.path().join("notes.txt"), "ignored").expect("text");

    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .args(["speakers", "open", "--scope", "local", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn speakers open");
    let stdout = child.stdout.take().expect("stdout");
    let mut child = ChildGuard(child);
    let mut stdout = BufReader::new(stdout);
    let mut first_line = String::new();
    stdout.read_line(&mut first_line).expect("url line");
    let url = extract_url(&first_line);
    let base = url.trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);

    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/trace/rebuild"),
        &[("X-Native-Whisperx-Session-Token", &token)],
        Some("{}"),
    );
    assert_eq!(status, 200, "{body}");
    let response: serde_json::Value = serde_json::from_str(&body).expect("rescan json");
    assert_eq!(response["report"]["stats"]["scannedFiles"], 4);
    assert_eq!(response["report"]["stats"]["acceptedEntries"], 1);
    assert_eq!(response["report"]["stats"]["ignoredNonJsonFiles"], 1);
    assert_eq!(response["report"]["stats"]["malformedJsonErrors"], 1);
    assert_eq!(
        response["state"]["trace"]["errors"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(response["state"]["trace"]["errors"][0]["sourceFile"]
        .as_str()
        .unwrap()
        .ends_with("broken.json"));
    assert!(response["state"]["trace"]["errors"][0]["message"]
        .as_str()
        .unwrap()
        .contains("malformed transcript JSON"));

    let trace = fs::read_to_string(directory.join("speaker-trace.json")).expect("trace");
    assert!(trace.contains("broken.json"));
    assert!(trace.contains("speaker-a"));

    child.stop();
}

#[cfg(target_os = "linux")]
#[test]
fn speakers_open_no_browser_global_rescan_requires_scan_root() {
    let temp = tempfile::tempdir().expect("tempdir");
    let global_root = temp.path().join("global-data");

    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .env("XDG_DATA_HOME", &global_root)
        .args(["speakers", "open", "--scope", "global", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn speakers open");
    let stdout = child.stdout.take().expect("stdout");
    let mut child = ChildGuard(child);
    let mut stdout = BufReader::new(stdout);
    let mut first_line = String::new();
    stdout.read_line(&mut first_line).expect("url line");
    let url = extract_url(&first_line);
    let base = url.trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);

    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/trace/rebuild"),
        &[("X-Native-Whisperx-Session-Token", &token)],
        Some("{}"),
    );
    assert_eq!(status, 400);
    assert!(body.contains("require scanRoot"));
    assert!(!global_root
        .join("native-whisperx/speakers/speaker-trace.json")
        .exists());

    child.stop();
}

#[test]
fn speakers_open_no_browser_edits_and_deletes_profiles_with_session_token() {
    let temp = tempfile::tempdir().expect("tempdir");
    let directory = temp.path().join(".native-whisperx/speakers");
    fs::create_dir_all(&directory).expect("speaker directory");
    fs::write(
        directory.join("library.json"),
        two_profile_speaker_library_json(),
    )
    .expect("library");

    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .args(["speakers", "open", "--scope", "local", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn speakers open");
    let stdout = child.stdout.take().expect("stdout");
    let mut child = ChildGuard(child);
    let mut stdout = BufReader::new(stdout);
    let mut first_line = String::new();
    stdout.read_line(&mut first_line).expect("url line");
    let url = extract_url(&first_line);
    let base = url.trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);

    let (status, body) = http_request_with_body(
        "PUT",
        &format!("{base}/api/profiles/speaker-a"),
        &[("X-Native-Whisperx-Session-Token", &token)],
        Some(
            r#"{"id":"speaker-a","label":"Renamed Speaker","metadata":{"note":"changed","role":"host"}}"#,
        ),
    );
    assert_eq!(status, 200, "{body}");
    let state: serde_json::Value = serde_json::from_str(&body).expect("state json");
    assert_eq!(state["profiles"][0]["id"], "speaker-a");
    assert_eq!(state["profiles"][0]["label"], "Renamed Speaker");
    assert_eq!(state["profiles"][0]["metadata"]["role"], "host");
    let saved = fs::read_to_string(directory.join("library.json")).expect("saved library");
    assert!(saved.contains("\"id\": \"speaker-a\""));
    assert!(saved.contains("\"label\": \"Renamed Speaker\""));

    let (status, body) = http_request_with_body(
        "DELETE",
        &format!("{base}/api/profiles/speaker-b"),
        &[("X-Native-Whisperx-Session-Token", &token)],
        None,
    );
    assert_eq!(status, 200, "{body}");
    let state: serde_json::Value = serde_json::from_str(&body).expect("state json");
    assert_eq!(state["library"]["profileCount"], 1);
    assert_eq!(state["profiles"].as_array().expect("profiles").len(), 1);
    let saved = fs::read_to_string(directory.join("library.json")).expect("saved library");
    assert!(!saved.contains("\"id\": \"speaker-b\""));

    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/profiles"),
        &[("X-Native-Whisperx-Session-Token", &token)],
        Some(r#"{"id":"draft","label":"Draft"}"#),
    );
    assert_eq!(status, 400);
    assert!(body.contains("without embeddings is not supported"));

    child.stop();
}

#[test]
fn speakers_open_no_browser_rejects_missing_or_invalid_session_token() {
    let temp = tempfile::tempdir().expect("tempdir");
    let directory = temp.path().join(".native-whisperx/speakers");
    fs::create_dir_all(&directory).expect("speaker directory");
    fs::write(directory.join("library.json"), valid_speaker_library_json()).expect("library");

    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .args(["speakers", "open", "--scope", "local", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn speakers open");
    let stdout = child.stdout.take().expect("stdout");
    let mut child = ChildGuard(child);
    let mut stdout = BufReader::new(stdout);
    let mut first_line = String::new();
    stdout.read_line(&mut first_line).expect("url line");
    let url = extract_url(&first_line);
    let base = url.trim_end_matches('/');

    let (status, body) = http_request_with_body(
        "PUT",
        &format!("{base}/api/profiles/speaker-a"),
        &[],
        Some(r#"{"label":"Unauthorized"}"#),
    );
    assert_eq!(status, 403);
    assert!(body.contains("missing or invalid"));

    let (status, body) = http_request_with_body(
        "PUT",
        &format!("{base}/api/profiles/speaker-a"),
        &[("X-Native-Whisperx-Session-Token", "wrong-token")],
        Some(r#"{"label":"Unauthorized"}"#),
    );
    assert_eq!(status, 403);
    assert!(body.contains("missing or invalid"));
    let saved = fs::read_to_string(directory.join("library.json")).expect("saved library");
    assert!(saved.contains("\"label\": \"Speaker A\""));

    child.stop();
}

#[test]
fn speakers_open_no_browser_rejects_invalid_profile_edit_without_writing() {
    let temp = tempfile::tempdir().expect("tempdir");
    let directory = temp.path().join(".native-whisperx/speakers");
    fs::create_dir_all(&directory).expect("speaker directory");
    fs::write(directory.join("library.json"), valid_speaker_library_json()).expect("library");

    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .args(["speakers", "open", "--scope", "local", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn speakers open");
    let stdout = child.stdout.take().expect("stdout");
    let mut child = ChildGuard(child);
    let mut stdout = BufReader::new(stdout);
    let mut first_line = String::new();
    stdout.read_line(&mut first_line).expect("url line");
    let url = extract_url(&first_line);
    let base = url.trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);

    let (status, body) = http_request_with_body(
        "PUT",
        &format!("{base}/api/profiles/speaker-a"),
        &[("X-Native-Whisperx-Session-Token", &token)],
        Some(r#"{"id":"speaker-renamed","label":"Renamed"}"#),
    );
    assert_eq!(status, 400);
    assert!(body.contains("profile ids are immutable"));
    let saved = fs::read_to_string(directory.join("library.json")).expect("saved library");
    assert!(saved.contains("\"id\": \"speaker-a\""));
    assert!(saved.contains("\"label\": \"Speaker A\""));

    let (status, body) = http_request_with_body(
        "PUT",
        &format!("{base}/api/profiles/speaker-a"),
        &[("X-Native-Whisperx-Session-Token", &token)],
        Some(r#"{"profileId":"speaker-renamed","label":"Renamed"}"#),
    );
    assert_eq!(status, 400);
    assert!(body.contains("unknown field"));
    let saved = fs::read_to_string(directory.join("library.json")).expect("saved library");
    assert!(saved.contains("\"id\": \"speaker-a\""));
    assert!(saved.contains("\"label\": \"Speaker A\""));

    let (status, body) = http_request_with_body(
        "PUT",
        &format!("{base}/api/profiles/speaker-a"),
        &[("X-Native-Whisperx-Session-Token", &token)],
        Some(r#"{"label":"   "}"#),
    );
    assert_eq!(status, 400);
    assert!(body.contains("profile label must not be empty"));
    let saved = fs::read_to_string(directory.join("library.json")).expect("saved library");
    assert!(saved.contains("\"label\": \"Speaker A\""));

    child.stop();
}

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
fn runtime_version_short_flag_works() {
    let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
    command
        .arg("-P")
        .assert()
        .success()
        .stdout(predicate::str::contains("Rust runtime"));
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

fn command_stdout<const N: usize>(args: [&str; N]) -> String {
    let output = Command::cargo_bin("native-whisperx")
        .expect("binary should build")
        .args(args)
        .output()
        .expect("command should run");
    assert!(
        output.status.success(),
        "command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("stdout should be utf8")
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

#[cfg(unix)]
struct FakeWhisperx {
    temp: tempfile::TempDir,
    argv_path: PathBuf,
}

#[cfg(unix)]
impl FakeWhisperx {
    fn new() -> Self {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("tempdir");
        let fake = temp.path().join("whisperx");
        let argv_path = temp.path().join("argv.txt");
        fs::write(
            &fake,
            r#"#!/usr/bin/env sh
set -eu
printf '%s\n' "$@" >> "$NATIVE_WHISPERX_FAKE_ARGV"
audio="$1"
out=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "--output_dir" ]; then
    out="$arg"
  fi
  prev="$arg"
done
mkdir -p "$out"
stem="$(basename "$audio")"
stem="${stem%.*}"
rm -f "$out"/*.json
cat > "$out/$stem.json" <<JSON
{
  "language": "en",
  "text": "fake transcript text for $audio",
  "segments": [
    {
      "id": 0,
      "start": 0.0,
      "end": 1.0,
      "text": "fake transcript text for $audio",
      "words": [
        {"word": "fake", "start": 0.0, "end": 0.2}
      ]
    }
  ],
  "word_segments": [
    {"word": "fake", "start": 0.0, "end": 0.2}
  ]
}
JSON
"#,
        )
        .expect("write fake whisperx");
        let mut permissions = fs::metadata(&fake).expect("fake metadata").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&fake, permissions).expect("chmod fake whisperx");

        Self { temp, argv_path }
    }

    fn root(&self) -> &Path {
        self.temp.path()
    }

    fn argv_path(&self) -> &Path {
        &self.argv_path
    }

    fn command(&self) -> Command {
        let original_path = std::env::var_os("PATH").unwrap_or_default();
        let test_path = format!(
            "{}:{}",
            self.temp.path().display(),
            original_path.to_string_lossy()
        );
        let mut command = Command::cargo_bin("native-whisperx").expect("binary should build");
        command
            .env("PATH", test_path)
            .env("NATIVE_WHISPERX_FAKE_ARGV", &self.argv_path);
        command
    }
}

fn valid_speaker_library_json() -> &'static str {
    r#"{
      "version": 1,
      "embedding_model": {
        "family": "SpeechBrain",
        "name": "spkrec",
        "version": "1",
        "dimensions": 2
      },
      "profiles": [{
        "id": "speaker-a",
        "label": "Speaker A",
        "embeddings": [{
          "values": [1.0, 0.0],
          "model": {
            "family": "SpeechBrain",
            "name": "spkrec",
            "version": "1",
            "dimensions": 2
          },
          "sample_rate": 16000
        }],
        "metadata": {
          "note": "fixture"
        }
      }]
    }"#
}

fn two_profile_speaker_library_json() -> String {
    valid_speaker_library_json().replace(
        r#"{
        "id": "speaker-a",
        "label": "Speaker A",
        "embeddings": [{
          "values": [1.0, 0.0],
          "model": {
            "family": "SpeechBrain",
            "name": "spkrec",
            "version": "1",
            "dimensions": 2
          },
          "sample_rate": 16000
        }],
        "metadata": {
          "note": "fixture"
        }
      }"#,
        r#"{
        "id": "speaker-a",
        "label": "Speaker A",
        "embeddings": [{
          "values": [1.0, 0.0],
          "model": {
            "family": "SpeechBrain",
            "name": "spkrec",
            "version": "1",
            "dimensions": 2
          },
          "sample_rate": 16000
        }],
        "metadata": {
          "note": "fixture"
        }
      },
      {
        "id": "speaker-b",
        "label": "Speaker B",
        "embeddings": [{
          "values": [0.0, 1.0],
          "model": {
            "family": "SpeechBrain",
            "name": "spkrec",
            "version": "1",
            "dimensions": 2
          },
          "sample_rate": 16000
        }],
        "metadata": {
          "note": "second fixture"
        }
      }"#,
    )
}

fn draft_and_confirmed_speaker_library_json() -> String {
    valid_speaker_library_json().replace(
        r#"{
        "id": "speaker-a",
        "label": "Speaker A",
        "embeddings": [{
          "values": [1.0, 0.0],
          "model": {
            "family": "SpeechBrain",
            "name": "spkrec",
            "version": "1",
            "dimensions": 2
          },
          "sample_rate": 16000
        }],
        "metadata": {
          "note": "fixture"
        }
      }"#,
        r#"{
        "id": "speaker-a",
        "label": "Speaker A",
        "embeddings": [{
          "values": [1.0, 0.0],
          "model": {
            "family": "SpeechBrain",
            "name": "spkrec",
            "version": "1",
            "dimensions": 2
          },
          "sample_rate": 16000
        }],
        "metadata": {
          "note": "fixture"
        }
      },
      {
        "id": "draft-speaker-b",
        "label": "Draft Speaker B",
        "embeddings": [{
          "values": [0.0, 1.0],
          "model": {
            "family": "SpeechBrain",
            "name": "spkrec",
            "version": "1",
            "dimensions": 2
          },
          "sample_rate": 16000
        }],
        "metadata": {
          "status": "draft",
          "detectedLabel": "speaker_1"
        }
      }"#,
    )
}

fn extract_url(line: &str) -> String {
    let start = line.find("http://").expect("line should contain URL");
    line[start..].trim().to_string()
}

fn extract_session_token(html: &str) -> String {
    let marker = r#"window.nativeWhisperxSessionToken = ""#;
    let start = html.find(marker).expect("session token marker") + marker.len();
    let rest = &html[start..];
    let end = rest.find('"').expect("session token end");
    rest[..end].to_string()
}

fn html_asset_path(html: &str, attribute: &str) -> String {
    let start = html.find(attribute).expect("asset attribute") + attribute.len();
    let rest = &html[start..];
    let end = rest.find('"').expect("asset attribute end");
    rest[..end].to_string()
}

fn http_request(method: &str, url: &str) -> (u16, String) {
    http_request_with_body(method, url, &[], None)
}

fn http_request_with_body(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> (u16, String) {
    let (status, _headers, body) = http_response(method, url, headers, body);
    (status, body)
}

fn http_response(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> (u16, String, String) {
    let without_scheme = url.strip_prefix("http://").expect("http URL");
    let (address, path) = match without_scheme.split_once('/') {
        Some((address, path)) => (address, format!("/{path}")),
        None => (without_scheme, "/".to_string()),
    };
    let mut stream = TcpStream::connect(address).expect("connect to server");
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n"
    )
    .expect("request");
    for (name, value) in headers {
        write!(stream, "{name}: {value}\r\n").expect("header");
    }
    if let Some(body) = body {
        write!(
            stream,
            "Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .expect("body");
    } else {
        write!(stream, "\r\n").expect("headers end");
    }

    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read response");
    let (head, body) = response.split_once("\r\n\r\n").expect("http response");
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .expect("status code")
        .parse::<u16>()
        .expect("numeric status");
    (status, head.to_string(), body.to_string())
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

struct ChildGuard(Child);

impl ChildGuard {
    fn stop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.stop();
    }
}

#[test]
fn workbench_launches_a_loopback_session_and_rejects_unauthorized_job_requests() {
    let temp = tempfile::tempdir().expect("workspace");
    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .args(["workbench", "--no-browser", "--print-url"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("launch workbench");
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout"));
    let mut child = ChildGuard(child);
    let mut url = String::new();
    stdout.read_line(&mut url).expect("URL");
    assert!(
        url.starts_with("http://127.0.0.1:"),
        "workbench must launch: {url}"
    );
    let base = url
        .trim()
        .split('?')
        .next()
        .expect("base URL")
        .trim_end_matches('/');
    let (status, _) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/run"),
        &[],
        Some("{}"),
    );
    assert_eq!(status, 403);
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);
    let (status, _) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/install-community-bundle"),
        &[],
        Some(""),
    );
    assert_eq!(status, 403, "model installation requires the session token");
    let (status, _) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/install-community-bundle"),
        &[("X-Native-Whisperx-Session-Token", &token)],
        Some("invalid archive"),
    );
    assert_eq!(status, 400, "invalid model resources must fail closed");
    let cache = temp.path().join(".native-whisperx/model-bundles");
    if cache.exists() {
        assert_eq!(std::fs::read_dir(cache).unwrap().count(), 0);
    }

    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/run"),
        &[("X-Native-Whisperx-Session-Token", &token)],
        Some("{\"input\":\"\"}"),
    );
    assert_eq!(status, 400, "no file must fail: {body}");
    let endpoint = format!("{base}/api/workbench/capabilities");
    let (status, _) = http_request("GET", &endpoint);
    assert_eq!(status, 403, "job resources also require the session");
    for header in [
        ("Origin", "https://example.invalid"),
        ("Host", "example.invalid"),
        ("Sec-Fetch-Site", "cross-site"),
    ] {
        let (status, _) = http_request_with_body(
            "GET",
            &endpoint,
            &[("X-Native-Whisperx-Session-Token", &token), header],
            None,
        );
        assert_eq!(status, 403, "reject {header:?}");
    }
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/files"),
        &[("X-Native-Whisperx-Session-Token", &token)],
        Some("{\"directory\":\"..\"}"),
    );
    assert_eq!(status, 400, "reject outside root: {body}");
    assert!(body.contains("outside"));
    let (status, _) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/run"),
        &[("X-Native-Whisperx-Session-Token", &token)],
        Some("{\"input\":\"recording.wav\",\"command\":\"anything\"}"),
    );
    assert_eq!(status, 400, "no generic executable requests");
    child.stop();
}

#[test]
fn local_library_export_requires_a_session_and_explicit_voice_data_confirmation() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("speakers");
    fs::create_dir(&directory).unwrap();
    fs::write(
        directory.join("library.json"),
        include_bytes!("../../../tests/fixtures/speaker-library-with-drafts.json"),
    )
    .unwrap();
    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .args([
            "speakers",
            "open",
            "--no-browser",
            "--print-url",
            "--speaker-directory",
        ])
        .arg(&directory)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut child = ChildGuard(child);
    let mut url = String::new();
    stdout.read_line(&mut url).unwrap();
    let base = url.trim().trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);
    let endpoint = format!("{base}/api/library/preview");
    let body = r#"{"kind":"export","destination":"portable.json"}"#;
    assert_eq!(
        http_request_with_body("POST", &endpoint, &[], Some(body)).0,
        403
    );
    let headers = [("X-Native-Whisperx-Session-Token", token.as_str())];
    let (status, body) = http_request_with_body("POST", &endpoint, &headers, Some(body));
    assert_eq!(status, 200, "{body}");
    let preview: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(preview["summary"]["profileCount"], 2);
    assert_eq!(preview["summary"]["draftProfiles"], 1);
    assert!(!body.contains("\"embeddings\""));
    assert!(!temp.path().join("portable.json").exists());
    let confirmation = format!(r#"{{"id":{},"confirmed":false}}"#, preview["id"]);
    assert_eq!(
        http_request_with_body(
            "POST",
            &format!("{base}/api/library/confirm"),
            &headers,
            Some(&confirmation)
        )
        .0,
        400
    );
    assert!(!temp.path().join("portable.json").exists());
    let confirmation = format!(r#"{{"id":{},"confirmed":true}}"#, preview["id"]);
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/library/confirm"),
        &headers,
        Some(&confirmation),
    );
    assert_eq!(status, 200, "{body}");
    assert!(temp.path().join("portable.json").exists());
    let source: serde_json::Value =
        serde_json::from_slice(&fs::read(directory.join("library.json")).unwrap()).unwrap();
    let exported: serde_json::Value =
        serde_json::from_slice(&fs::read(temp.path().join("portable.json")).unwrap()).unwrap();
    assert_eq!(source, exported);
    child.stop();
}

#[test]
fn new_library_confirmation_and_load_switch_the_actual_active_directory() {
    let temp = tempfile::tempdir().unwrap();
    let old = temp.path().join("old");
    fs::create_dir(&old).unwrap();
    let original = include_bytes!("../../../tests/fixtures/speaker-library-with-drafts.json");
    fs::write(old.join("library.json"), original).unwrap();
    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .args([
            "speakers",
            "open",
            "--no-browser",
            "--print-url",
            "--speaker-directory",
        ])
        .arg(&old)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut child = ChildGuard(child);
    let mut url = String::new();
    stdout.read_line(&mut url).unwrap();
    let base = url.trim().trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);
    let headers = [("X-Native-Whisperx-Session-Token", token.as_str())];
    let request = r#"{"kind":"new","selection":{"scope":"explicit","path":"new-index"}}"#;
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/library/preview"),
        &headers,
        Some(request),
    );
    assert_eq!(status, 200, "{body}");
    let preview: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(!temp.path().join("new-index").exists());
    let cancel = format!(r#"{{"id":{}}}"#, preview["id"]);
    assert_eq!(
        http_request_with_body(
            "POST",
            &format!("{base}/api/library/cancel"),
            &headers,
            Some(&cancel)
        )
        .0,
        200
    );
    assert!(!temp.path().join("new-index").exists());
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/library/preview"),
        &headers,
        Some(request),
    );
    assert_eq!(status, 200, "{body}");
    let next: serde_json::Value = serde_json::from_str(&body).unwrap();
    let stale = format!(r#"{{"id":{},"confirmed":true}}"#, preview["id"]);
    assert_eq!(
        http_request_with_body(
            "POST",
            &format!("{base}/api/library/confirm"),
            &headers,
            Some(&stale)
        )
        .0,
        400
    );
    let confirm = format!(r#"{{"id":{},"confirmed":true}}"#, next["id"]);
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/library/confirm"),
        &headers,
        Some(&confirm),
    );
    assert_eq!(status, 200, "{body}");
    let result: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(result["state"]["library"]["profileCount"], 0);
    assert_eq!(result["state"]["library"]["status"], "valid");
    assert!(temp.path().join("new-index/library.json").is_file());
    let (status, body) = http_request_with_body(
        "GET",
        &format!("{base}/api/workbench/capabilities"),
        &headers,
        None,
    );
    assert_eq!(status, 200);
    let capabilities: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        capabilities["speakerDirectory"],
        temp.path().join("new-index").to_str().unwrap()
    );
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/library/load"),
        &headers,
        Some(r#"{"selection":{"scope":"explicit","path":"old/library.json"}}"#),
    );
    assert_eq!(status, 200, "{body}");
    let state: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(state["state"]["library"]["profileCount"], 2);
    assert_eq!(fs::read(old.join("library.json")).unwrap(), original);
    child.stop();
}

#[test]
fn local_library_import_preflights_merge_replace_and_repeat_without_trace_changes() {
    let temp = tempfile::tempdir().unwrap();
    let active = temp.path().join("active");
    fs::create_dir(&active).unwrap();
    let original = include_bytes!("../../../tests/fixtures/speaker-library-with-drafts.json");
    fs::write(active.join("library.json"), original).unwrap();
    fs::write(active.join("speaker-trace.json"), b"trace stays separate").unwrap();
    let mut incoming: serde_json::Value = serde_json::from_slice(original).unwrap();
    incoming["profiles"][0]["label"] = serde_json::json!("Corrected Alice");
    fs::write(
        temp.path().join("portable.json"),
        serde_json::to_vec(&incoming).unwrap(),
    )
    .unwrap();
    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .args([
            "speakers",
            "open",
            "--no-browser",
            "--print-url",
            "--speaker-directory",
        ])
        .arg(&active)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut child = ChildGuard(child);
    let mut url = String::new();
    stdout.read_line(&mut url).unwrap();
    let base = url.trim().trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);
    let headers = [("X-Native-Whisperx-Session-Token", token.as_str())];
    let preview_url = format!("{base}/api/library/preview");
    let (status, body) = http_request_with_body(
        "POST",
        &preview_url,
        &headers,
        Some(r#"{"kind":"import","source":"portable.json","mode":"merge"}"#),
    );
    assert_eq!(status, 400, "merge conflict must fail: {body}");
    assert_eq!(fs::read(active.join("library.json")).unwrap(), original);
    let request = r#"{"kind":"import","source":"portable.json","mode":"replace"}"#;
    let (status, body) = http_request_with_body("POST", &preview_url, &headers, Some(request));
    assert_eq!(status, 200, "{body}");
    let preview: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(preview["summary"]["replacedProfiles"], 1);
    assert!(!body.contains("\"embeddings\""));
    let backup = PathBuf::from(preview["summary"]["backupPath"].as_str().unwrap());
    assert!(!backup.exists());
    let confirm = format!(r#"{{"id":{},"confirmed":true}}"#, preview["id"]);
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/library/confirm"),
        &headers,
        Some(&confirm),
    );
    assert_eq!(status, 200, "{body}");
    let current: serde_json::Value =
        serde_json::from_slice(&fs::read(active.join("library.json")).unwrap()).unwrap();
    assert_eq!(current, incoming);
    assert_eq!(fs::read(&backup).unwrap(), original);
    let modified = fs::metadata(active.join("library.json"))
        .unwrap()
        .modified()
        .unwrap();
    let entries = fs::read_dir(&active).unwrap().count();
    let (status, body) = http_request_with_body("POST", &preview_url, &headers, Some(request));
    assert_eq!(status, 200, "{body}");
    let repeated: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(repeated["summary"]["changed"], false);
    let confirm = format!(r#"{{"id":{},"confirmed":true}}"#, repeated["id"]);
    assert_eq!(
        http_request_with_body(
            "POST",
            &format!("{base}/api/library/confirm"),
            &headers,
            Some(&confirm)
        )
        .0,
        200
    );
    assert_eq!(
        fs::metadata(active.join("library.json"))
            .unwrap()
            .modified()
            .unwrap(),
        modified
    );
    assert_eq!(fs::read_dir(&active).unwrap().count(), entries);
    assert_eq!(
        fs::read(active.join("speaker-trace.json")).unwrap(),
        b"trace stays separate"
    );
    child.stop();
}

#[test]
fn workbench_jobs_history_is_session_scoped_and_empty_reads_do_not_write() {
    let temp = tempfile::tempdir().unwrap();
    let mut process = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .args(["workbench", "--no-browser", "--print-url"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(process.stdout.take().unwrap());
    let mut child = ChildGuard(process);
    let mut url = String::new();
    stdout.read_line(&mut url).unwrap();
    let base = url.trim().split('?').next().unwrap().trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);
    let endpoint = format!("{base}/api/workbench/jobs");
    assert_eq!(http_request("GET", &endpoint).0, 403);
    let (status, body) = http_request_with_body(
        "GET",
        &endpoint,
        &[("X-Native-Whisperx-Session-Token", &token)],
        None,
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap()["jobs"],
        serde_json::json!([])
    );
    assert!(!temp.path().join(".native-whisperx-workbench").exists());
    child.stop();
}

#[cfg(feature = "native")]
fn workbench_cached_file_fixture(root: &Path) -> PathBuf {
    let models = root.join("models");
    fs::create_dir(&models).unwrap();
    for file in [
        "config.json",
        "generation_config.json",
        "tokenizer.json",
        "preprocessor_config.json",
        "model.safetensors",
    ] {
        fs::write(
            models.join(file),
            b"model file availability fixture; never loaded",
        )
        .unwrap();
    }
    models
}

#[cfg(feature = "native")]
#[test]
fn workbench_queue_records_a_failure_without_starting_later_files_and_reopens_history() {
    fn launch(root: &Path) -> (ChildGuard, String, String) {
        let mut process = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
            .current_dir(root)
            .args(["workbench", "--no-browser", "--print-url"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdout = BufReader::new(process.stdout.take().unwrap());
        let mut url = String::new();
        stdout.read_line(&mut url).unwrap();
        let base = url
            .trim()
            .split('?')
            .next()
            .unwrap()
            .trim_end_matches('/')
            .to_owned();
        let (_, html) = http_request("GET", &base);
        (ChildGuard(process), base, extract_session_token(&html))
    }
    let temp = tempfile::tempdir().unwrap();
    for name in ["first.wav", "second.wav", "third.wav"] {
        fs::write(temp.path().join(name), b"invalid finite media fixture").unwrap();
    }
    let models = workbench_cached_file_fixture(temp.path());
    let (mut child, base, token) = launch(temp.path());
    let headers = [("X-Native-Whisperx-Session-Token", token.as_str())];
    let request = serde_json::json!({"inputs":["first.wav","second.wav","third.wav"],"settings":{"input":"first.wav","model":"offline-fixture/local-model","modelDir":models,"device":"cpu","formats":["json"]}}).to_string();
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/queue"),
        &headers,
        Some(&request),
    );
    assert_eq!(status, 200, "{body}");
    let mut history = serde_json::Value::Null;
    for _ in 0..200 {
        let (status, body) =
            http_request_with_body("GET", &format!("{base}/api/workbench/jobs"), &headers, None);
        assert_eq!(status, 200, "{body}");
        history = serde_json::from_str(&body).unwrap();
        if history["jobs"][0]["status"] == "failed" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let rows = history["jobs"][0]["files"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["status"], "failed", "{history}");
    assert!(!rows[0]["error"].as_str().unwrap().is_empty());
    for row in &rows[1..] {
        assert_eq!(row["status"], "notRun");
        assert!(row["tasks"].as_object().unwrap().is_empty());
    }
    child.stop();
    let index = temp.path().join(".native-whisperx-workbench/jobs.json");
    let before = fs::read(&index).unwrap();
    let modified = fs::metadata(&index).unwrap().modified().unwrap();
    let (mut child, base, token) = launch(temp.path());
    let (status, body) = http_request_with_body(
        "GET",
        &format!("{base}/api/workbench/jobs"),
        &[("X-Native-Whisperx-Session-Token", token.as_str())],
        None,
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap(),
        history
    );
    assert_eq!(fs::read(&index).unwrap(), before);
    assert_eq!(fs::metadata(&index).unwrap().modified().unwrap(), modified);
    let retry = serde_json::json!({"batchId":history["jobs"][0]["id"],"fileIndex":1}).to_string();
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/retry"),
        &[("X-Native-Whisperx-Session-Token", token.as_str())],
        Some(&retry),
    );
    assert_eq!(status, 200, "{body}");
    let retried: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(retried["jobs"].as_array().unwrap().len(), 2);
    assert_eq!(retried["jobs"][0]["files"].as_array().unwrap().len(), 1);
    assert!(retried["jobs"][0]["files"][0]["input"]
        .as_str()
        .unwrap()
        .ends_with("second.wav"));
    assert_ne!(retried["jobs"][0]["id"], history["jobs"][0]["id"]);
    assert_eq!(
        retried["jobs"][1], history["jobs"][0],
        "retry cannot mutate the original batch"
    );
    child.stop();
}

#[cfg(all(unix, feature = "native"))]
#[test]
fn workbench_queue_rejects_an_output_partition_symlink_outside_its_root() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("first.wav"),
        b"invalid finite media fixture",
    )
    .unwrap();
    std::os::unix::fs::symlink(outside.path(), root.path().join(".native-whisperx-output"))
        .unwrap();
    let models = workbench_cached_file_fixture(root.path());
    let mut process = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(root.path())
        .args(["workbench", "--no-browser", "--print-url"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(process.stdout.take().unwrap());
    let mut child = ChildGuard(process);
    let mut url = String::new();
    stdout.read_line(&mut url).unwrap();
    let base = url.trim().split('?').next().unwrap().trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/queue"),
        &[("X-Native-Whisperx-Session-Token", token.as_str())],
        Some(
            &serde_json::json!({"inputs":["first.wav"],"settings":{"input":"first.wav","model":"offline-fixture/local-model","modelDir":models,"device":"cpu"}}).to_string(),
        ),
    );
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("outside"), "{body}");
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    child.stop();
}

#[cfg(unix)]
#[test]
fn workbench_rejects_history_storage_outside_the_launch_directory() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let original = br#"{"schemaVersion":1,"jobs":[]}"#;
    fs::write(outside.path().join("jobs.json"), original).unwrap();
    std::os::unix::fs::symlink(
        outside.path(),
        root.path().join(".native-whisperx-workbench"),
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_native-whisperx"));
    command
        .current_dir(root.path())
        .args(["workbench", "--no-browser", "--print-url"])
        .timeout(std::time::Duration::from_secs(5));
    command
        .assert()
        .failure()
        .stderr(predicates::str::contains("outside"));
    assert_eq!(
        fs::read(outside.path().join("jobs.json")).unwrap(),
        original
    );
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
}

#[test]
fn workbench_reopens_a_recorded_completed_output_and_refuses_completed_retry() {
    let root = tempfile::tempdir().unwrap();
    let output = root.path().join("recorded.json");
    fs::write(&output, r#"{"text":"Previously completed file","segments":[{"start":0.125,"end":2.75,"text":"Previously completed file","speaker":"SPEAKER_00"}]}"#).unwrap();
    let history_dir = root.path().join(".native-whisperx-workbench");
    fs::create_dir(&history_dir).unwrap();
    // A durable history fixture exercises reopening without executing a model.
    let fixture = serde_json::json!({"schemaVersion":1,"jobs":[{"id":"recorded-run","status":"completed","settings":{"input":"first.wav"},"speakerDirectory":root.path(),"error":null,"files":[{"input":root.path().join("first.wav"),"status":"completed","tasks":{},"currentTask":null,"seconds":1.0,"error":null,"outputs":[{"format":"json","path":output}]}]}]});
    fs::write(history_dir.join("jobs.json"), fixture.to_string()).unwrap();
    let mut process = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(root.path())
        .args(["workbench", "--no-browser", "--print-url"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(process.stdout.take().unwrap());
    let mut child = ChildGuard(process);
    let mut url = String::new();
    stdout.read_line(&mut url).unwrap();
    let base = url.trim().split('?').next().unwrap().trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);
    let headers = [("X-Native-Whisperx-Session-Token", token.as_str())];
    let request = r#"{"batchId":"recorded-run","fileIndex":0,"outputIndex":0}"#;
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/job-result"),
        &headers,
        Some(request),
    );
    assert_eq!(status, 200, "{body}");
    let result: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(result["text"], "Previously completed file");
    assert_eq!(result["transcript"]["segments"][0]["startSeconds"], 0.125);
    assert_eq!(result["transcript"]["segments"][0]["endSeconds"], 2.75);
    assert_eq!(result["transcript"]["segments"][0]["speaker"], "SPEAKER_00");
    assert_eq!(result["content"], fs::read_to_string(&output).unwrap());
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/retry"),
        &headers,
        Some(r#"{"batchId":"recorded-run","fileIndex":0}"#),
    );
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("only failed"), "{body}");
    child.stop();
}

#[test]
fn local_review_previews_a_recorded_result_and_saves_a_separate_reopenable_copy() {
    let root = tempfile::tempdir().unwrap();
    let original = root.path().join("original.json");
    let bytes = include_bytes!("../../../tests/fixtures/whisperx-parity-sample.json");
    fs::write(&original, bytes).unwrap();
    let media = root.path().join("recording.wav");
    let media_bytes = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    fs::write(&media, media_bytes).unwrap();
    let history = root.path().join(".native-whisperx-workbench");
    fs::create_dir(&history).unwrap();
    fs::write(history.join("jobs.json"), serde_json::json!({"schemaVersion":1,"jobs":[{"id":"reviewed-run","status":"completed","settings":{"input":media},"speakerDirectory":root.path(),"error":null,"files":[{"input":media,"status":"completed","currentTask":null,"seconds":1.0,"error":null,"tasks":{},"outputs":[{"path":original,"format":"json"}]}]}]}).to_string()).unwrap();
    let mut process = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(root.path())
        .args(["workbench", "--no-browser", "--print-url"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(process.stdout.take().unwrap());
    let mut child = ChildGuard(process);
    let mut url = String::new();
    stdout.read_line(&mut url).unwrap();
    let base = url.trim().split('?').next().unwrap().trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);
    let headers = [("X-Native-Whisperx-Session-Token", token.as_str())];
    let open = serde_json::json!({"resultId":"reviewed-run:0"}).to_string();
    assert_eq!(
        http_request_with_body("POST", &format!("{base}/api/review/open"), &[], Some(&open)).0,
        403
    );
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/review/open"),
        &headers,
        Some(&open),
    );
    assert_eq!(status, 200, "{body}");
    let opened: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        opened["transcript"]["segments"].as_array().unwrap().len(),
        2
    );
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/review/recording"),
        &headers,
        Some(r#"{"resultId":"reviewed-run:0","path":"original.json"}"#),
    );
    assert_eq!(
        status, 400,
        "recording recovery must not turn into an arbitrary JSON-file server: {body}"
    );
    let media_url = opened["mediaUrl"].as_str().unwrap();
    assert!(!media_url.contains("recording.wav"));
    assert!(!media_url.contains(token.as_str()));
    let (status, body) = http_request_with_body(
        "GET",
        &format!("{base}{media_url}"),
        &[("Range", "bytes=0-15")],
        None,
    );
    assert_eq!(status, 206, "{body}");
    assert_eq!(body.as_bytes(), &media_bytes[..16]);
    let preview=serde_json::json!({"resultId":"reviewed-run:0","sourceCorrections":[],"corrections":[{"segmentId":"1","text":"Corrected through Review","startSeconds":1.5,"endSeconds":2.8,"speaker":"Alice"}]}).to_string();
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/review/preview"),
        &headers,
        Some(&preview),
    );
    assert_eq!(status, 200, "{body}");
    let preview: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        preview["transcript"]["segments"][0],
        opened["transcript"]["segments"][0]
    );
    assert_eq!(
        preview["transcript"]["segments"][1]["text"],
        "Corrected through Review"
    );
    assert_eq!(fs::read(&original).unwrap(), bytes);
    let save=serde_json::json!({"resultId":"reviewed-run:0","previewId":preview["previewId"],"directory":".","basename":"corrected","formats":["json","srt"]}).to_string();
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/review/save"),
        &headers,
        Some(&save),
    );
    assert_eq!(status, 200, "{body}");
    let receipt: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        receipt["outputs"].as_array().unwrap().len(),
        3,
        "canonical Native JSON accompanies selected exports"
    );
    assert_eq!(fs::read(&original).unwrap(), bytes);
    assert_eq!(fs::read(&media).unwrap(), media_bytes);
    assert!(fs::read_to_string(root.path().join("corrected.srt"))
        .unwrap()
        .contains("00:00:01,500 --> 00:00:02,800\n[Alice]: Corrected through Review"));
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/review/open"),
        &headers,
        Some(&serde_json::json!({"resultId":receipt["resultId"]}).to_string()),
    );
    assert_eq!(status, 200, "{body}");
    let reopened: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        reopened["transcript"]["segments"][1]["text"],
        "Corrected through Review"
    );
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/review/save"),
        &headers,
        Some(&save),
    );
    assert_eq!(status, 400, "a consumed preview cannot save again: {body}");
    let bulk = serde_json::json!({"resultId":"reviewed-run:0","sourceCorrections":[],"corrections":[{"segmentId":"1","text":"review ".repeat(5000),"startSeconds":1.5,"endSeconds":2.8,"speaker":"Alice"}]}).to_string();
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/review/preview"),
        &headers,
        Some(&bulk),
    );
    assert_eq!(
        status, 200,
        "review edits may exceed the old 8 KiB request limit: {body}"
    );
    let index = history.join("jobs.json");
    let index_bytes = fs::read(&index).unwrap();
    let index_modified = fs::metadata(&index).unwrap().modified().unwrap();
    child.stop();
    let mut process = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(root.path())
        .args(["workbench", "--no-browser", "--print-url"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(process.stdout.take().unwrap());
    let mut restarted = ChildGuard(process);
    let mut url = String::new();
    stdout.read_line(&mut url).unwrap();
    let base = url.trim().split('?').next().unwrap().trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/review/open"),
        &[("X-Native-Whisperx-Session-Token", token.as_str())],
        Some(&serde_json::json!({"resultId":receipt["resultId"]}).to_string()),
    );
    assert_eq!(
        status, 200,
        "corrected copies must reopen after a server restart: {body}"
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap()["transcript"]["segments"][1]
            ["text"],
        "Corrected through Review"
    );
    assert_eq!(fs::read(&index).unwrap(), index_bytes);
    assert_eq!(
        fs::metadata(&index).unwrap().modified().unwrap(),
        index_modified
    );
    restarted.stop();
}

#[cfg(feature = "native")]
#[test]
fn workbench_presets_save_reopen_and_delete_without_session_or_input_data() {
    fn launch(root: &Path) -> (ChildGuard, String, String) {
        let mut process = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
            .current_dir(root)
            .args(["workbench", "--no-browser", "--print-url"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdout = BufReader::new(process.stdout.take().unwrap());
        let child = ChildGuard(process);
        let mut url = String::new();
        stdout.read_line(&mut url).unwrap();
        let base = url
            .trim()
            .split('?')
            .next()
            .unwrap()
            .trim_end_matches('/')
            .to_owned();
        let (_, html) = http_request("GET", &base);
        let token = extract_session_token(&html);
        (child, base, token)
    }
    let temp = tempfile::tempdir().unwrap();
    let (mut child, base, token) = launch(temp.path());
    let headers = [("X-Native-Whisperx-Session-Token", token.as_str())];
    let endpoint = format!("{base}/api/workbench/presets");
    assert_eq!(http_request("GET", &endpoint).0, 403);
    let (status, body) = http_request_with_body("GET", &endpoint, &headers, None);
    assert_eq!(status, 200, "{body}");
    assert!(!temp.path().join(".native-whisperx-workbench").exists());
    let preset = serde_json::json!({"name":"Interview notes","settings":{
        "model":"tiny.en","language":"en","align":true,"device":"cpu","formats":["srt","native-json"]
    }});
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/preset-save"),
        &headers,
        Some(&serde_json::json!({"preset":preset}).to_string()),
    );
    assert_eq!(status, 200, "{body}");
    let saved: serde_json::Value = serde_json::from_str(&body).unwrap();
    let id = saved["activeId"].as_str().unwrap().to_owned();
    let path = temp.path().join(".native-whisperx-workbench/presets.json");
    let encoded = fs::read_to_string(&path).unwrap();
    assert!(!encoded.contains(&token));
    for field in ["input", "progress", "transcript", "sessionToken"] {
        assert!(
            !encoded.contains(&format!("\"{field}\"")),
            "persisted {field}"
        );
    }
    assert_eq!(saved["changed"], true);
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    for (operation, payload) in [
        ("preset-select", serde_json::json!({"id":&id})),
        (
            "preset-save",
            serde_json::json!({"id":&id,"preset":&preset}),
        ),
    ] {
        let (status, body) = http_request_with_body(
            "POST",
            &format!("{base}/api/workbench/{operation}"),
            &headers,
            Some(&payload.to_string()),
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap()["changed"],
            false
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), encoded);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
    }
    let mut updated = preset.clone();
    updated["settings"]["model"] = serde_json::json!("base.en");
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/preset-save"),
        &headers,
        Some(&serde_json::json!({"id":&id,"preset":updated}).to_string()),
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap()["changed"],
        true
    );
    child.stop();
    let (mut child, base, token) = launch(temp.path());
    let headers = [("X-Native-Whisperx-Session-Token", token.as_str())];
    let (status, body) = http_request_with_body(
        "GET",
        &format!("{base}/api/workbench/presets"),
        &headers,
        None,
    );
    assert_eq!(status, 200, "{body}");
    let restored: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(restored["activeId"], id);
    assert_eq!(restored["presets"][0]["preset"]["name"], "Interview notes");
    assert_eq!(
        restored["presets"][0]["preset"]["settings"]["model"],
        "base.en"
    );
    assert_eq!(
        restored["presets"][0]["preset"]["settings"]["formats"],
        serde_json::json!(["srt", "native-json"])
    );
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/preset-delete"),
        &headers,
        Some(&serde_json::json!({"id":id}).to_string()),
    );
    assert_eq!(status, 200, "{body}");
    let deleted: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(deleted["presets"], serde_json::json!([]));
    assert!(deleted["activeId"].is_null());
    child.stop();
}

#[cfg(feature = "native")]
#[test]
fn workbench_malformed_presets_are_recoverable_without_overwriting_the_original() {
    for (original, expected) in [
        (b"{older malformed data}".as_slice(), "malformed"),
        (
            br#"{"schemaVersion":0,"presets":[],"activeId":null}"#.as_slice(),
            "unsupported",
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().join(".native-whisperx-workbench");
        fs::create_dir(&directory).unwrap();
        let path = directory.join("presets.json");
        fs::write(&path, original).unwrap();
        let mut process = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
            .current_dir(temp.path())
            .args(["workbench", "--no-browser", "--print-url"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdout = BufReader::new(process.stdout.take().unwrap());
        let mut child = ChildGuard(process);
        let mut url = String::new();
        stdout.read_line(&mut url).unwrap();
        let base = url.trim().split('?').next().unwrap().trim_end_matches('/');
        let (_, html) = http_request("GET", base);
        let token = extract_session_token(&html);
        let headers = [("X-Native-Whisperx-Session-Token", token.as_str())];
        let (status, body) = http_request_with_body(
            "GET",
            &format!("{base}/api/workbench/presets"),
            &headers,
            None,
        );
        assert_eq!(status, 200, "{body}");
        let state: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert!(state["problem"].as_str().unwrap().contains(expected));
        assert_eq!(state["canReset"], true);
        assert_eq!(fs::read(&path).unwrap(), original);
        let (status, body) = http_request_with_body(
            "POST",
            &format!("{base}/api/workbench/preset-reset"),
            &headers,
            Some("{}"),
        );
        assert_eq!(status, 200, "{body}");
        let reset: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert!(reset["problem"].is_null());
        assert_eq!(
            fs::read(reset["backup"].as_str().unwrap()).unwrap(),
            original
        );
        let document: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(document["schemaVersion"], 1);
        assert_eq!(document["presets"], serde_json::json!([]));
        child.stop();
    }
}

#[cfg(feature = "native")]
#[test]
fn workbench_preflight_refuses_missing_resources_before_starting_a_job() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("recording.wav"), b"must not be decoded").unwrap();
    let mut process = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(temp.path())
        .args(["workbench", "--no-browser", "--print-url"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(process.stdout.take().unwrap());
    let mut child = ChildGuard(process);
    let mut url = String::new();
    stdout.read_line(&mut url).unwrap();
    let base = url.trim().split('?').next().unwrap().trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);
    let headers = [("X-Native-Whisperx-Session-Token", token.as_str())];
    let request=serde_json::json!({"input":"recording.wav","model":"fixture/absent","modelDir":temp.path(),"device":"cpu"}).to_string();
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/preflight"),
        &headers,
        Some(&request),
    );
    assert_eq!(status, 200, "{body}");
    let report: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(report["ready"], false);
    assert!(body.contains("cache"), "{body}");
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/run"),
        &headers,
        Some(&request),
    );
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("cache"), "{body}");
    let (status, body) = http_request_with_body(
        "GET",
        &format!("{base}/api/workbench/state"),
        &headers,
        None,
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap()["status"],
        "idle"
    );
    assert!(!temp.path().join(".native-whisperx-workbench").exists());
    child.stop();
}

#[cfg(unix)]
#[test]
fn workbench_presets_refuse_symlinks_without_reading_or_overwriting_the_target() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let secret = b"not a preset and must not be disclosed";
    let target = outside.path().join("private.json");
    fs::write(&target, secret).unwrap();
    let directory = root.path().join(".native-whisperx-workbench");
    fs::create_dir(&directory).unwrap();
    std::os::unix::fs::symlink(&target, directory.join("presets.json")).unwrap();
    let mut process = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(root.path())
        .args(["workbench", "--no-browser", "--print-url"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(process.stdout.take().unwrap());
    let mut child = ChildGuard(process);
    let mut url = String::new();
    stdout.read_line(&mut url).unwrap();
    let base = url.trim().split('?').next().unwrap().trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);
    let headers = [("X-Native-Whisperx-Session-Token", token.as_str())];
    let (status, body) = http_request_with_body(
        "GET",
        &format!("{base}/api/workbench/presets"),
        &headers,
        None,
    );
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("must not be disclosed"));
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["canReset"], false);
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/preset-reset"),
        &headers,
        Some("{}"),
    );
    assert_eq!(status, 400, "{body}");
    assert_eq!(fs::read(&target).unwrap(), secret);
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
    assert_eq!(fs::read_dir(directory).unwrap().count(), 1);
    child.stop();
}

#[cfg(all(feature = "native", feature = "media-decode"))]
#[test]
fn workbench_preflight_reports_missing_ffmpeg_without_decoding_or_starting_a_job() {
    let root = tempfile::tempdir().unwrap();
    let empty_path = tempfile::tempdir().unwrap();
    fs::write(root.path().join("video.mp4"), b"must not be decoded").unwrap();
    let models = workbench_cached_file_fixture(root.path());
    let mut process = ProcessCommand::new(env!("CARGO_BIN_EXE_native-whisperx"))
        .current_dir(root.path())
        .env("PATH", empty_path.path())
        .args(["workbench", "--no-browser", "--print-url"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(process.stdout.take().unwrap());
    let mut child = ChildGuard(process);
    let mut url = String::new();
    stdout.read_line(&mut url).unwrap();
    let base = url.trim().split('?').next().unwrap().trim_end_matches('/');
    let (_, html) = http_request("GET", base);
    let token = extract_session_token(&html);
    let headers = [("X-Native-Whisperx-Session-Token", token.as_str())];
    let request =
        serde_json::json!({"input":"video.mp4","modelDir":models,"device":"cpu"}).to_string();
    let (status, body) = http_request_with_body(
        "POST",
        &format!("{base}/api/workbench/preflight"),
        &headers,
        Some(&request),
    );
    assert_eq!(status, 200, "{body}");
    let report: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(report["ready"], false);
    assert!(
        report["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|check| check["resource"] == "media"
                && check["available"] == false
                && check["message"].as_str().unwrap().contains("FFmpeg")),
        "{body}"
    );
    let (status, body) = http_request_with_body(
        "GET",
        &format!("{base}/api/workbench/state"),
        &headers,
        None,
    );
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap()["status"],
        "idle"
    );
    assert!(!root.path().join(".native-whisperx-workbench").exists());
    child.stop();
}
