//! Live Feed Transcription CLI surface and FFmpeg command planning.

use super::*;
use std::io::Write;
use std::process::Child;

use native_whisperx::{
    run_live_asr_window_with_observer, validate_live_asr_config, CancellationHandle,
    LiveAsrSegmentCandidate, LivePcmIngestionSession, LivePcmWindow, LivePcmWindowProcessor,
    LiveSessionStarted, LiveTranscriptError, LiveTranscriptEvent,
    LiveTranscriptionProgressObserver, LiveWindowProcessingError, LiveWindowState,
    LiveWindowTranscriptObservation, LiveWindowingConfig, LocalIngestClock,
    NoopLiveTranscriptionProgressObserver, LIVE_PCM_SAMPLE_RATE,
};
#[cfg(test)]
use native_whisperx::{LiveSessionEndReason, LiveSessionEnded};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FfmpegCommandPlan {
    pub(crate) program: OsString,
    pub(crate) args: Vec<OsString>,
}

pub(crate) fn live_transcribe_command(args: LiveTranscribeArgs) -> anyhow::Result<()> {
    validate_live_transcribe_args(&args)?;
    let ffmpeg = plan_ffmpeg_command(&args);
    if args.print_ffmpeg_plan {
        println!("{}", ffmpeg.to_json()?);
        return Ok(());
    }

    let session_id = live_session_id();
    let clock = LocalIngestClock::starting_at(SystemTime::now());
    let mut stdout = std::io::stdout().lock();
    write_live_event(
        &mut stdout,
        &LiveTranscriptEvent::SessionStarted(LiveSessionStarted {
            session_id: session_id.clone(),
            sequence: 0,
            source: args.source.clone(),
            ingest_started_at_utc: clock.utc_at(0.0),
            sample_rate: LIVE_PCM_SAMPLE_RATE,
            channels: 1,
            model_id: args.model.clone(),
            language: args.language.clone(),
        }),
    )?;

    let config = live_windowing_config(&args);
    let mut session = LivePcmIngestionSession::new(session_id.clone(), config)?;
    let mut processor = live_window_processor(&args, session_id.clone(), clock)?;
    let mut child = match spawn_ffmpeg(&ffmpeg) {
        Ok(child) => child,
        Err(error) => {
            write_live_event(
                &mut stdout,
                &LiveTranscriptEvent::Error(LiveTranscriptError {
                    session_id,
                    sequence: 0,
                    message: error.to_string(),
                    recoverable: false,
                }),
            )?;
            return Err(error);
        }
    };
    let mut pcm = match child.stdout.take() {
        Some(stdout) => stdout,
        None => {
            let error = anyhow::anyhow!("FFmpeg stdout was not piped");
            write_live_event(
                &mut stdout,
                &LiveTranscriptEvent::Error(LiveTranscriptError {
                    session_id,
                    sequence: 0,
                    message: error.to_string(),
                    recoverable: false,
                }),
            )?;
            return Err(error);
        }
    };
    let cancellation = CancellationHandle::new();
    let mut write_error = None;
    let report = session.ingest_reader_with_control(
        &mut pcm,
        processor.as_mut(),
        &mut |event| {
            write_live_event(&mut stdout, event).map_err(|error| {
                // Nobody receives the events any more, so end the session.
                cancellation.cancel();
                let reason = LiveWindowProcessingError::new(error.to_string());
                write_error.get_or_insert(error);
                reason
            })
        },
        &mut NoopLiveTranscriptionProgressObserver,
        &cancellation,
    );
    if write_error.is_some() || report.failed() {
        // Reading stopped before the feed ended. FFmpeg would block on the full
        // pipe, so waiting for it without stopping it would never return.
        let _ = child.kill();
        let _ = child.wait();
        return Err(match write_error {
            Some(error) => error.context("failed to write live transcript events"),
            None => {
                anyhow::anyhow!("live-transcribe failed; see JSONL error event for details")
            }
        });
    }

    if let Err(error) = wait_for_ffmpeg(&mut child) {
        write_live_event(
            &mut stdout,
            &LiveTranscriptEvent::Error(LiveTranscriptError {
                session_id,
                sequence: 0,
                message: error.to_string(),
                recoverable: false,
            }),
        )?;
        return Err(error);
    }

    Ok(())
}

fn spawn_ffmpeg(plan: &FfmpegCommandPlan) -> anyhow::Result<Child> {
    ProcessCommand::new(&plan.program)
        .args(&plan.args)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .with_context(|| {
            format!(
                "failed to start FFmpeg command `{}`",
                plan.program.to_string_lossy()
            )
        })
}

fn wait_for_ffmpeg(child: &mut Child) -> anyhow::Result<()> {
    let status = child.wait().context("failed to wait for FFmpeg")?;
    if !status.success() {
        anyhow::bail!("FFmpeg exited with status {status}");
    }
    Ok(())
}

fn write_live_event(writer: &mut dyn Write, event: &LiveTranscriptEvent) -> anyhow::Result<()> {
    serde_json::to_writer(&mut *writer, event)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}

fn live_windowing_config(args: &LiveTranscribeArgs) -> LiveWindowingConfig {
    LiveWindowingConfig {
        window_seconds: args.window_seconds,
        hop_seconds: args.hop_seconds,
        finalize_lag_seconds: args.finalize_lag_seconds,
        max_buffer_lag_seconds: args.max_buffer_lag_seconds,
        ..LiveWindowingConfig::default()
    }
}

fn live_window_processor(
    args: &LiveTranscribeArgs,
    session_id: String,
    clock: LocalIngestClock,
) -> anyhow::Result<Box<dyn LivePcmWindowProcessor>> {
    let state = LiveWindowState::new(session_id.clone(), live_windowing_config(args), clock)?;
    if let Some(text) = &args.fake_live_asr_text {
        return Ok(Box::new(FakeLiveAsrWindowProcessor {
            state,
            text: text.clone(),
            language: args.language.clone(),
        }));
    }

    Ok(Box::new(NativeLiveAsrWindowProcessor {
        session_id,
        state,
        args: args.clone(),
        models: native_whisperx::TranscriptionSession::new(),
    }))
}

fn live_session_id() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    format!("live-{millis}-{}", std::process::id())
}

/// The ASR request of a live session for `samples` of its feed.
fn live_asr_config(args: &LiveTranscribeArgs, samples: Vec<f32>) -> NativeWhisperxConfig {
    NativeWhisperxConfig {
        input: InputSource::Samples {
            samples,
            sample_rate: LIVE_PCM_SAMPLE_RATE,
            channels: 1,
            source: Some(args.source.clone()),
        },
        asr: AsrConfig {
            provider: AsrProvider::Native,
            task: TranscriptionTask::Transcribe,
            model_id: args.model.clone(),
            model_dir: args.model_dir.clone(),
            model_cache_only: args.model_cache_only,
            language: args.language.clone(),
            ..AsrConfig::default()
        },
        vad: VadConfig {
            method: VadMethod::Energy,
            ..VadConfig::default()
        },
        alignment: native_whisperx::AlignmentConfig {
            enabled: false,
            ..native_whisperx::AlignmentConfig::default()
        },
        diarization: DiarizationConfig::default(),
        translation: TranslationConfig::default(),
        output: OutputConfig {
            formats: vec![OutputFormat::Json],
            ..OutputConfig::default()
        },
    }
}

struct NativeLiveAsrWindowProcessor {
    session_id: String,
    state: LiveWindowState,
    args: LiveTranscribeArgs,
    models: native_whisperx::TranscriptionSession,
}

impl LivePcmWindowProcessor for NativeLiveAsrWindowProcessor {
    fn process_window(
        &mut self,
        window: LivePcmWindow,
        progress: &mut dyn LiveTranscriptionProgressObserver,
    ) -> Result<Vec<LiveTranscriptEvent>, LiveWindowProcessingError> {
        let config = live_asr_config(&self.args, window.samples.clone());
        let transcript = run_live_asr_window_with_observer(
            &mut self.models,
            config,
            &self.session_id,
            window.window_index,
            progress,
        )
        .map_err(|error| LiveWindowProcessingError::new(error.to_string()))?;
        let segments = transcript
            .segments
            .iter()
            .filter_map(|segment| candidate_from_segment(segment, &window))
            .collect();

        Ok(self.state.observe_window(LiveWindowTranscriptObservation {
            window_start_seconds: window.start_seconds,
            window_end_seconds: window.end_seconds,
            latest_ingested_audio_seconds: window.latest_ingested_audio_seconds,
            segments,
        })?)
    }

    fn finish_feed(&mut self) -> Result<Vec<LiveTranscriptEvent>, LiveWindowProcessingError> {
        Ok(self.state.finish_feed())
    }
}

fn candidate_from_segment(
    segment: &native_whisperx::TranscriptSegmentContract,
    window: &LivePcmWindow,
) -> Option<LiveAsrSegmentCandidate> {
    let text = segment.text.trim();
    if text.is_empty() {
        return None;
    }
    let relative_start = segment.start_seconds().unwrap_or(0.0).max(0.0);
    let relative_end = segment
        .end_seconds()
        .unwrap_or(relative_start)
        .max(relative_start);
    Some(LiveAsrSegmentCandidate {
        start_seconds: window.start_seconds + relative_start,
        end_seconds: window.start_seconds + relative_end,
        text: text.to_string(),
        language: segment.language.clone(),
    })
}

/// Reports the same utterance near the start of the feed for every window.
struct FakeLiveAsrWindowProcessor {
    state: LiveWindowState,
    text: String,
    language: Option<String>,
}

impl LivePcmWindowProcessor for FakeLiveAsrWindowProcessor {
    fn process_window(
        &mut self,
        window: LivePcmWindow,
        _progress: &mut dyn LiveTranscriptionProgressObserver,
    ) -> Result<Vec<LiveTranscriptEvent>, LiveWindowProcessingError> {
        Ok(self.state.observe_window(LiveWindowTranscriptObservation {
            window_start_seconds: window.start_seconds,
            window_end_seconds: window.end_seconds,
            latest_ingested_audio_seconds: window.latest_ingested_audio_seconds,
            segments: vec![LiveAsrSegmentCandidate {
                start_seconds: 0.4,
                end_seconds: 1.8,
                text: self.text.clone(),
                language: self.language.clone(),
            }],
        })?)
    }

    fn finish_feed(&mut self) -> Result<Vec<LiveTranscriptEvent>, LiveWindowProcessingError> {
        Ok(self.state.finish_feed())
    }
}

pub(crate) fn plan_ffmpeg_command(args: &LiveTranscribeArgs) -> FfmpegCommandPlan {
    let mut ffmpeg_args = Vec::new();
    ffmpeg_args.extend(args.ffmpeg_input_options.iter().map(OsString::from));
    ffmpeg_args.push(OsString::from("-i"));
    ffmpeg_args.push(OsString::from(&args.source));
    ffmpeg_args.push(OsString::from("-vn"));
    ffmpeg_args.extend(args.ffmpeg_output_options.iter().map(OsString::from));
    ffmpeg_args.extend([
        OsString::from("-ac"),
        OsString::from("1"),
        OsString::from("-ar"),
        OsString::from("16000"),
        OsString::from("-f"),
        OsString::from("f32le"),
        OsString::from("pipe:1"),
    ]);

    FfmpegCommandPlan {
        program: OsString::from(&args.ffmpeg_bin),
        args: ffmpeg_args,
    }
}

#[cfg(test)]
fn seconds_to_sample_index(seconds: f64) -> usize {
    (seconds * LIVE_PCM_SAMPLE_RATE as f64).round() as usize
}

impl FfmpegCommandPlan {
    fn to_json(&self) -> anyhow::Result<String> {
        let program = self.program.to_string_lossy();
        let args = self
            .args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        Ok(serde_json::to_string_pretty(&serde_json::json!({
            "program": program.as_ref(),
            "args": args,
        }))?)
    }
}

fn validate_live_transcribe_args(args: &LiveTranscribeArgs) -> anyhow::Result<()> {
    for (name, value) in [
        ("--window-seconds", args.window_seconds),
        ("--hop-seconds", args.hop_seconds),
        ("--finalize-lag-seconds", args.finalize_lag_seconds),
        ("--max-buffer-lag-seconds", args.max_buffer_lag_seconds),
    ] {
        if !value.is_finite() || value <= 0.0 {
            anyhow::bail!("{name} must be a positive finite number");
        }
    }
    if args.fake_live_asr_text.is_none() {
        // A setting no window could run with fails here, before FFmpeg reads audio.
        validate_live_asr_config(&live_asr_config(args, Vec::new()))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Read};

    #[test]
    fn ffmpeg_plan_places_input_options_before_source_and_output_options_before_pcm_settings() {
        let args = live_args_with_options(["-rtsp_transport", "tcp"], ["-hide_banner", "-nostats"]);

        let plan = plan_ffmpeg_command(&args);
        let argv = plan_args(&plan);

        assert_eq!(plan.program, OsString::from("ffmpeg"));
        assert_eq!(
            argv,
            [
                "-rtsp_transport",
                "tcp",
                "-i",
                "rtsp://example.test/live",
                "-vn",
                "-hide_banner",
                "-nostats",
                "-ac",
                "1",
                "-ar",
                "16000",
                "-f",
                "f32le",
                "pipe:1",
            ]
        );
    }

    #[test]
    fn ffmpeg_plan_defaults_to_audio_only_stdout_pcm() {
        let args = live_args_with_options([], []);

        let plan = plan_ffmpeg_command(&args);
        let argv = plan_args(&plan);

        assert_eq!(
            argv,
            [
                "-i",
                "rtsp://example.test/live",
                "-vn",
                "-ac",
                "1",
                "-ar",
                "16000",
                "-f",
                "f32le",
                "pipe:1",
            ]
        );
    }

    #[test]
    fn an_english_only_model_with_another_language_fails_before_ffmpeg_starts() {
        let mut args = live_args_with_options([], []);
        validate_live_transcribe_args(&args).expect("the default request is valid");

        args.model = "tiny.en".to_string();
        args.language = Some("en".to_string());
        validate_live_transcribe_args(&args).expect("English is what the model transcribes");

        args.language = Some("de".to_string());
        let message = validate_live_transcribe_args(&args)
            .expect_err("an English-only model takes no other language")
            .to_string();
        assert!(
            message.contains("--model tiny.en transcribes English only")
                && message.contains("--language de"),
            "{message}"
        );
    }

    fn live_args_with_options<const I: usize, const O: usize>(
        input_options: [&str; I],
        output_options: [&str; O],
    ) -> LiveTranscribeArgs {
        LiveTranscribeArgs {
            source: "rtsp://example.test/live".to_string(),
            model: "small".to_string(),
            model_dir: None,
            model_cache_only: false,
            language: None,
            ffmpeg_bin: "ffmpeg".to_string(),
            ffmpeg_input_options: input_options.into_iter().map(ToString::to_string).collect(),
            ffmpeg_output_options: output_options
                .into_iter()
                .map(ToString::to_string)
                .collect(),
            window_seconds: 5.0,
            hop_seconds: 2.5,
            finalize_lag_seconds: 5.0,
            max_buffer_lag_seconds: 30.0,
            print_ffmpeg_plan: false,
            fake_live_asr_text: None,
        }
    }

    fn plan_args(plan: &FfmpegCommandPlan) -> Vec<&str> {
        plan.args
            .iter()
            .map(|arg| arg.to_str().expect("test args are utf8"))
            .collect()
    }

    #[test]
    fn pcm_ingestion_consumes_little_endian_f32le_chunks_and_tracks_feed_seconds() {
        let mut reader = io::Cursor::new(pcm_bytes(
            (0..seconds_to_sample_index(7.5))
                .map(|index| index as f32 / 1000.0)
                .collect(),
        ));
        let mut processor = RecordingWindowProcessor::default();
        let mut session = short_ingestion_session();

        let report = session.ingest_reader(&mut reader, &mut processor);

        assert_eq!(report.processed_sample_count, 120_000);
        assert_eq!(report.processed_audio_seconds, 7.5);
        assert_eq!(report.window_count, 2);
        assert_eq!(
            processor.windows,
            vec![
                WindowSummary {
                    start_seconds: 0.0,
                    end_seconds: 5.0,
                    sample_count: 80_000,
                    first_sample: 0.0,
                    last_sample: 79.999,
                },
                WindowSummary {
                    start_seconds: 2.5,
                    end_seconds: 7.5,
                    sample_count: 80_000,
                    first_sample: 40.0,
                    last_sample: 119.999,
                },
            ]
        );
        assert!(matches!(
            report.events.last(),
            Some(LiveTranscriptEvent::SessionEnded(LiveSessionEnded {
                reason: LiveSessionEndReason::Completed,
                processed_audio_seconds: 7.5,
                ..
            }))
        ));
    }

    #[test]
    fn pcm_ingestion_handles_reads_split_across_sample_boundaries() {
        let bytes = pcm_bytes(vec![1.25; seconds_to_sample_index(5.0)]);
        let mut reader = ChunkedReader {
            bytes,
            offset: 0,
            max_chunk_len: 3,
        };
        let mut processor = RecordingWindowProcessor::default();
        let mut session = short_ingestion_session();

        let report = session.ingest_reader(&mut reader, &mut processor);

        assert_eq!(report.processed_sample_count, 80_000);
        assert_eq!(report.window_count, 1);
        assert_eq!(processor.windows[0].first_sample, 1.25);
        assert_eq!(processor.windows[0].last_sample, 1.25);
        assert!(matches!(
            report.events.last(),
            Some(LiveTranscriptEvent::SessionEnded(LiveSessionEnded {
                reason: LiveSessionEndReason::Completed,
                ..
            }))
        ));
    }

    #[test]
    fn pcm_ingestion_emits_words_older_than_the_lag_as_final_while_the_feed_runs() {
        let mut reader = io::Cursor::new(pcm_bytes(vec![0.0; seconds_to_sample_index(7.5)]));
        let mut processor = hello_world_processor();
        let mut session = short_ingestion_session();

        let report = session.ingest_reader(&mut reader, &mut processor);

        assert_eq!(
            event_names(&report.events),
            ["partial", "final", "partial", "sessionEnded"]
        );
        assert!(matches!(
            report.events.last(),
            Some(LiveTranscriptEvent::SessionEnded(LiveSessionEnded {
                reason: LiveSessionEndReason::Completed,
                final_segment_count: 1,
                ..
            }))
        ));
    }

    #[test]
    fn pcm_ingestion_feed_end_makes_pending_words_final_before_session_end() {
        // One window: no word is older than the finalize lag when the feed ends.
        let mut reader = io::Cursor::new(pcm_bytes(vec![0.0; seconds_to_sample_index(5.0)]));
        let mut processor = hello_world_processor();
        let mut session = short_ingestion_session();

        let report = session.ingest_reader(&mut reader, &mut processor);

        assert_eq!(
            event_names(&report.events),
            ["partial", "final", "sessionEnded"]
        );
        assert!(matches!(
            &report.events[1],
            LiveTranscriptEvent::Final(segment)
                if segment.text == "hello world" && segment.sequence == 2
        ));
        assert!(matches!(
            report.events.last(),
            Some(LiveTranscriptEvent::SessionEnded(LiveSessionEnded {
                reason: LiveSessionEndReason::Completed,
                final_segment_count: 1,
                sequence: 3,
                ..
            }))
        ));
    }

    fn hello_world_processor() -> FakeLiveAsrWindowProcessor {
        FakeLiveAsrWindowProcessor {
            state: LiveWindowState::new(
                "session-1",
                LiveWindowingConfig::default(),
                LocalIngestClock::starting_at(UNIX_EPOCH),
            )
            .expect("valid window state"),
            text: "hello world".to_string(),
            language: Some("en".to_string()),
        }
    }

    fn event_names(events: &[LiveTranscriptEvent]) -> Vec<&'static str> {
        events
            .iter()
            .map(|event| match event {
                LiveTranscriptEvent::SessionStarted(_) => "sessionStarted",
                LiveTranscriptEvent::Partial(_) => "partial",
                LiveTranscriptEvent::Final(_) => "final",
                LiveTranscriptEvent::Error(_) => "error",
                LiveTranscriptEvent::SessionEnded(_) => "sessionEnded",
            })
            .collect()
    }

    #[test]
    fn pcm_ingestion_reports_truncated_sample_bytes() {
        let mut reader = io::Cursor::new(vec![0x00, 0x00, 0x80]);
        let mut processor = RecordingWindowProcessor::default();
        let mut session = short_ingestion_session();

        let report = session.ingest_reader(&mut reader, &mut processor);

        assert_eq!(report.window_count, 0);
        assert!(matches!(
            &report.events[0],
            LiveTranscriptEvent::Error(LiveTranscriptError {
                message,
                recoverable: false,
                ..
            }) if message == "truncated f32le PCM frame: 3 trailing byte(s)"
        ));
        assert!(matches!(
            report.events.last(),
            Some(LiveTranscriptEvent::SessionEnded(LiveSessionEnded {
                reason: LiveSessionEndReason::Error,
                ..
            }))
        ));
    }

    #[test]
    fn pcm_ingestion_reports_non_finite_samples_as_malformed_pcm() {
        let mut reader = io::Cursor::new(pcm_bytes(vec![0.0, f32::NAN]));
        let mut processor = RecordingWindowProcessor::default();
        let mut session = short_ingestion_session();

        let report = session.ingest_reader(&mut reader, &mut processor);

        assert!(matches!(
            &report.events[0],
            LiveTranscriptEvent::Error(LiveTranscriptError {
                message,
                recoverable: false,
                ..
            }) if message == "non-finite f32le PCM sample"
        ));
        assert_eq!(report.processed_sample_count, 0);
    }

    #[test]
    fn pcm_ingestion_propagates_reader_errors_as_error_events() {
        let mut reader = FailingReader { did_fail: false };
        let mut processor = RecordingWindowProcessor::default();
        let mut session = short_ingestion_session();

        let report = session.ingest_reader(&mut reader, &mut processor);

        assert!(matches!(
            &report.events[0],
            LiveTranscriptEvent::Error(LiveTranscriptError {
                message,
                recoverable: false,
                ..
            }) if message == "live PCM reader failed: injected read failure"
        ));
        assert!(matches!(
            report.events.last(),
            Some(LiveTranscriptEvent::SessionEnded(LiveSessionEnded {
                reason: LiveSessionEndReason::Error,
                ..
            }))
        ));
    }

    #[test]
    fn pcm_ingestion_propagates_window_processor_errors_as_error_events() {
        let mut reader = io::Cursor::new(pcm_bytes(vec![0.0; seconds_to_sample_index(5.0)]));
        let mut processor = FailingWindowProcessor;
        let mut session = short_ingestion_session();

        let report = session.ingest_reader(&mut reader, &mut processor);

        assert!(matches!(
            &report.events[0],
            LiveTranscriptEvent::Error(LiveTranscriptError {
                message,
                recoverable: false,
                ..
            }) if message == "live PCM window processing failed: injected processor failure"
        ));
    }

    fn short_ingestion_session() -> LivePcmIngestionSession {
        LivePcmIngestionSession::new(
            "session-1",
            LiveWindowingConfig {
                window_seconds: 5.0,
                hop_seconds: 2.5,
                finalize_lag_seconds: 5.0,
                max_buffer_lag_seconds: 30.0,
                stability_tolerance_seconds: 0.4,
            },
        )
        .expect("valid ingestion session")
    }

    fn pcm_bytes(samples: Vec<f32>) -> Vec<u8> {
        samples
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>()
    }

    #[derive(Debug, Clone, PartialEq)]
    struct WindowSummary {
        start_seconds: f64,
        end_seconds: f64,
        sample_count: usize,
        first_sample: f32,
        last_sample: f32,
    }

    #[derive(Default)]
    struct RecordingWindowProcessor {
        windows: Vec<WindowSummary>,
    }

    impl LivePcmWindowProcessor for RecordingWindowProcessor {
        fn process_window(
            &mut self,
            window: LivePcmWindow,
            _progress: &mut dyn LiveTranscriptionProgressObserver,
        ) -> Result<Vec<LiveTranscriptEvent>, LiveWindowProcessingError> {
            self.windows.push(WindowSummary {
                start_seconds: window.start_seconds,
                end_seconds: window.end_seconds,
                sample_count: window.samples.len(),
                first_sample: *window.samples.first().expect("window has samples"),
                last_sample: *window.samples.last().expect("window has samples"),
            });
            Ok(Vec::new())
        }
    }

    struct FailingReader {
        did_fail: bool,
    }

    struct ChunkedReader {
        bytes: Vec<u8>,
        offset: usize,
        max_chunk_len: usize,
    }

    impl Read for ChunkedReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.offset >= self.bytes.len() {
                return Ok(0);
            }

            let read_len = self
                .max_chunk_len
                .min(buf.len())
                .min(self.bytes.len() - self.offset);
            buf[..read_len].copy_from_slice(&self.bytes[self.offset..self.offset + read_len]);
            self.offset += read_len;
            Ok(read_len)
        }
    }

    impl Read for FailingReader {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            if self.did_fail {
                Ok(0)
            } else {
                self.did_fail = true;
                Err(io::Error::other("injected read failure"))
            }
        }
    }

    struct FailingWindowProcessor;

    impl LivePcmWindowProcessor for FailingWindowProcessor {
        fn process_window(
            &mut self,
            _window: LivePcmWindow,
            _progress: &mut dyn LiveTranscriptionProgressObserver,
        ) -> Result<Vec<LiveTranscriptEvent>, LiveWindowProcessingError> {
            Err(LiveWindowProcessingError::new("injected processor failure"))
        }
    }
}
