//! Runs one parity case in a child process so a timeout can stop it.

use serde::{de::DeserializeOwned, Serialize};

use super::*;

/// How often a waiting parent looks at its worker.
const WORKER_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// One case for a hidden `__parity-*` subcommand of this executable.
pub(super) struct CaseWorker<'a> {
    pub(super) subcommand: &'static str,
    /// Names the case in messages, for example `parity benchmark case`.
    pub(super) kind: &'static str,
    pub(super) case_name: &'a str,
    pub(super) args: Vec<OsString>,
    pub(super) ort_dylib_path: Option<PathBuf>,
    pub(super) timeout: Duration,
}

/// The worker ended without a usable report.
pub(super) struct WorkerFailure {
    pub(super) message: String,
    pub(super) timed_out: bool,
}

impl CaseWorker<'_> {
    /// Hands `fixture` to the worker and returns the report it writes.
    pub(super) fn run<F: Serialize, R: DeserializeOwned>(
        &self,
        fixture: &F,
    ) -> anyhow::Result<Result<R, WorkerFailure>> {
        let Self {
            kind, case_name, ..
        } = self;
        if self.timeout.is_zero() {
            return Ok(Err(WorkerFailure {
                message: format!(
                    "{kind} `{case_name}` exceeded timeout of {}",
                    format_duration(self.timeout)
                ),
                timed_out: true,
            }));
        }

        let temp_prefix = case_temp_prefix(case_name);
        let fixture_path = temp_prefix.with_extension("fixture.json");
        let report_path = temp_prefix.with_extension("report.json");
        fs::write(&fixture_path, serde_json::to_vec(fixture)?)?;
        let status = self.wait(&fixture_path, &report_path);
        let report = fs::read(&report_path);
        let _ = fs::remove_file(&fixture_path);
        let _ = fs::remove_file(&report_path);

        match status? {
            None => Ok(Err(WorkerFailure {
                message: format!(
                    "{kind} worker exceeded timeout of {}",
                    format_duration(self.timeout)
                ),
                timed_out: true,
            })),
            Some(status) if !status.success() => Ok(Err(WorkerFailure {
                message: format!("{kind} `{case_name}` worker exited with status {status}"),
                timed_out: false,
            })),
            Some(_) => {
                let report = report.with_context(|| {
                    format!(
                        "{kind} `{case_name}` worker did not write {}",
                        report_path.display()
                    )
                })?;
                Ok(Ok(serde_json::from_slice(&report)?))
            }
        }
    }

    /// Returns `None` after stopping a worker that ran out of time.
    fn wait(&self, fixture_path: &Path, report_path: &Path) -> anyhow::Result<Option<ExitStatus>> {
        let mut command = ProcessCommand::new(std::env::current_exe()?);
        command
            .arg(self.subcommand)
            .arg("--fixture")
            .arg(fixture_path)
            .arg("--report")
            .arg(report_path)
            .args(&self.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(path) = &self.ort_dylib_path {
            command.env(ORT_DYLIB_PATH, path);
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("failed to spawn {} worker", self.kind))?;

        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(Some(status));
            }
            if start.elapsed() >= self.timeout {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(None);
            }
            std::thread::sleep(WORKER_POLL_INTERVAL);
        }
    }
}

fn case_temp_prefix(case_name: &str) -> PathBuf {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let safe_name = case_name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect::<String>();
    std::env::temp_dir().join(format!(
        "native-whisperx-parity-{safe_name}-{}-{millis}",
        std::process::id()
    ))
}
