//! The local workbench: sessions, queue, history, presets and review.

use std::fs;
use std::io::{BufRead, BufReader};
#[cfg(feature = "native")]
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};

#[cfg(unix)]
use assert_cmd::Command;

use crate::support::{extract_session_token, http_request, http_request_with_body, ChildGuard};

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
    let bytes = include_bytes!("../../../../tests/fixtures/whisperx-parity-sample.json");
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
