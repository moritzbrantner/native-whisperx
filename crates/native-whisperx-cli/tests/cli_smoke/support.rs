//! Helpers used by more than one module.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::path::{Path, PathBuf};
use std::process::Child;

use assert_cmd::Command;

pub(crate) const Q8_BUNDLE_FILES: [&str; 5] = [
    "config.json",
    "generation_config.json",
    "tokenizer.json",
    "preprocessor_config.json",
    "model.q8_0.gguf",
];

pub(crate) fn q8_bundle_without(missing: &[&str]) -> tempfile::TempDir {
    let bundle = tempfile::tempdir().expect("Q8 bundle tempdir");
    for name in Q8_BUNDLE_FILES {
        if !missing.contains(&name) {
            fs::write(bundle.path().join(name), []).expect("write empty Q8 bundle member");
        }
    }
    bundle
}

pub(crate) fn command_stdout<const N: usize>(args: [&str; N]) -> String {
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
pub(crate) struct FakeWhisperx {
    temp: tempfile::TempDir,
    argv_path: PathBuf,
}

#[cfg(unix)]
impl FakeWhisperx {
    pub(crate) fn new() -> Self {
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

    pub(crate) fn root(&self) -> &Path {
        self.temp.path()
    }

    pub(crate) fn argv_path(&self) -> &Path {
        &self.argv_path
    }

    pub(crate) fn command(&self) -> Command {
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

pub(crate) fn extract_session_token(html: &str) -> String {
    let marker = r#"window.nativeWhisperxSessionToken = ""#;
    let start = html.find(marker).expect("session token marker") + marker.len();
    let rest = &html[start..];
    let end = rest.find('"').expect("session token end");
    rest[..end].to_string()
}

pub(crate) fn http_request(method: &str, url: &str) -> (u16, String) {
    http_request_with_body(method, url, &[], None)
}

pub(crate) fn http_request_with_body(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> (u16, String) {
    let (status, _headers, body) = http_response(method, url, headers, body);
    (status, body)
}

pub(crate) fn http_response(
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

pub(crate) struct ChildGuard(pub(crate) Child);

impl ChildGuard {
    pub(crate) fn stop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.stop();
    }
}
