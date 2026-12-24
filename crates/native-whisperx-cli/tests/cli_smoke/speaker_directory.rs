//! `speakers` commands and the Speaker Directory pages of the local UI.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command as ProcessCommand, Stdio};

use assert_cmd::Command;
use predicates::prelude::*;

use crate::support::{
    extract_session_token, http_request, http_request_with_body, http_response, ChildGuard,
};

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
fn local_library_export_requires_a_session_and_explicit_voice_data_confirmation() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("speakers");
    fs::create_dir(&directory).unwrap();
    fs::write(
        directory.join("library.json"),
        include_bytes!("../../../../tests/fixtures/speaker-library-with-drafts.json"),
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
    let original = include_bytes!("../../../../tests/fixtures/speaker-library-with-drafts.json");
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
    let original = include_bytes!("../../../../tests/fixtures/speaker-library-with-drafts.json");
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

fn html_asset_path(html: &str, attribute: &str) -> String {
    let start = html.find(attribute).expect("asset attribute") + attribute.len();
    let rest = &html[start..];
    let end = rest.find('"').expect("asset attribute end");
    rest[..end].to_string()
}
