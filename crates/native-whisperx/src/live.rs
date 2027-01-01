use std::io::Read;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use audio_analysis_transcription::{
    BoundedPcmWindow as UpstreamPcmWindow, BoundedPcmWindowConfig, BoundedPcmWindowSession,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::workflow::CancellationHandle;

const DEFAULT_STABILITY_TOLERANCE_SECONDS: f64 = 0.4;
pub const LIVE_PCM_SAMPLE_RATE: u32 = 16_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveWindowingConfig {
    pub window_seconds: f64,
    pub hop_seconds: f64,
    /// How far behind the end of the newest window a word must lie before it
    /// can become final.
    pub finalize_lag_seconds: f64,
    pub max_buffer_lag_seconds: f64,
    /// How far word times are trusted. A window can revise a word that starts
    /// at least this long after the window does. One word that two windows
    /// share counts as agreement if they place it this close together. A
    /// longer silence between two words starts a new segment.
    pub stability_tolerance_seconds: f64,
}

impl Default for LiveWindowingConfig {
    fn default() -> Self {
        Self {
            window_seconds: 5.0,
            hop_seconds: 2.5,
            finalize_lag_seconds: 5.0,
            max_buffer_lag_seconds: 30.0,
            stability_tolerance_seconds: DEFAULT_STABILITY_TOLERANCE_SECONDS,
        }
    }
}

#[derive(Debug, Error, Clone, PartialEq)]
pub enum LiveWindowingError {
    #[error("{field} must be finite and greater than zero")]
    InvalidPositiveSeconds { field: &'static str },
    #[error("hop_seconds must not exceed window_seconds")]
    HopExceedsWindow,
    #[error("invalid bounded Near-Live Window configuration: {message}")]
    InvalidBoundedWindowConfig { message: String },
}

/// The Local Ingest Clock: the UTC wall-clock time of each feed-relative second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalIngestClock {
    ingest_started_at: SystemTime,
}

impl LocalIngestClock {
    pub fn starting_at(ingest_started_at: SystemTime) -> Self {
        Self { ingest_started_at }
    }

    /// RFC 3339 UTC timestamp with milliseconds of a feed-relative second.
    pub fn utc_at(&self, feed_seconds: f64) -> String {
        let offset = Duration::from_millis((feed_seconds.max(0.0) * 1000.0).round() as u64);
        let since_epoch = (self.ingest_started_at + offset)
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let total_seconds = since_epoch.as_secs() as i64;
        let millis = since_epoch.subsec_millis();
        let (year, month, day) = civil_from_days(total_seconds.div_euclid(86_400));
        let seconds_of_day = total_seconds.rem_euclid(86_400);
        let hour = seconds_of_day / 3_600;
        let minute = (seconds_of_day % 3_600) / 60;
        let second = seconds_of_day % 60;
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
    }
}

fn civil_from_days(days_since_unix_epoch: i64) -> (i32, u32, u32) {
    let z = days_since_unix_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as i32, m as u32, d as u32)
}

/// One segment a Near-Live Window heard, in feed-relative seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveAsrSegmentCandidate {
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub text: String,
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveWindowTranscriptObservation {
    pub window_start_seconds: f64,
    pub window_end_seconds: f64,
    pub latest_ingested_audio_seconds: f64,
    pub segments: Vec<LiveAsrSegmentCandidate>,
}

/// One ordered progress observation from a Live Feed Transcription session.
///
/// These events are operational telemetry for embedding applications. They are
/// intentionally separate from [`LiveTranscriptEvent`], which remains the
/// transcript output contract.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum LiveTranscriptionProgressEvent {
    SessionStart {
        session_id: String,
    },
    WindowStart {
        session_id: String,
        window_index: usize,
        start_seconds: f64,
        end_seconds: f64,
    },
    ModelResolutionStart {
        session_id: String,
        window_index: usize,
        provider: String,
        model_id: String,
    },
    ModelResolutionEnd {
        session_id: String,
        window_index: usize,
        provider: String,
        model_id: String,
        source: String,
    },
    ModelDownloadStart {
        session_id: String,
        window_index: usize,
        provider: String,
        model_id: String,
    },
    ModelDownloadEnd {
        session_id: String,
        window_index: usize,
        provider: String,
        model_id: String,
        duration_seconds: f64,
    },
    ModelLoadStart {
        session_id: String,
        window_index: usize,
        provider: String,
        model_id: String,
    },
    ModelLoadEnd {
        session_id: String,
        window_index: usize,
        provider: String,
        model_id: String,
        duration_seconds: f64,
    },
    ModelReuse {
        session_id: String,
        window_index: usize,
        provider: String,
        model_id: String,
    },
    WindowEnd {
        session_id: String,
        window_index: usize,
        start_seconds: f64,
        end_seconds: f64,
        duration_seconds: f64,
    },
    Completed {
        session_id: String,
        processed_audio_seconds: f64,
        window_count: usize,
        final_segment_count: u64,
        duration_seconds: f64,
    },
    Failure {
        session_id: String,
        window_index: Option<usize>,
        message: String,
        duration_seconds: f64,
    },
    Cancelled {
        session_id: String,
        next_window_index: usize,
        processed_audio_seconds: f64,
        final_segment_count: u64,
        duration_seconds: f64,
    },
}

pub trait LiveTranscriptionProgressObserver {
    fn observe(&mut self, event: LiveTranscriptionProgressEvent);
}

#[derive(Debug, Default)]
pub struct NoopLiveTranscriptionProgressObserver;

impl LiveTranscriptionProgressObserver for NoopLiveTranscriptionProgressObserver {
    fn observe(&mut self, _event: LiveTranscriptionProgressEvent) {}
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("{message}")]
pub struct LiveWindowProcessingError {
    message: String,
}

impl LiveWindowProcessingError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl From<LiveWindowingError> for LiveWindowProcessingError {
    fn from(error: LiveWindowingError) -> Self {
        Self::new(error.to_string())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LivePcmWindow {
    pub window_index: usize,
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub latest_ingested_audio_seconds: f64,
    pub samples: Vec<f32>,
}

pub trait LivePcmWindowProcessor {
    fn process_window(
        &mut self,
        window: LivePcmWindow,
        progress: &mut dyn LiveTranscriptionProgressObserver,
    ) -> Result<Vec<LiveTranscriptEvent>, LiveWindowProcessingError>;

    /// Called once after the last window of a feed that ended without an error
    /// or a cancellation. Returns the events for what no later window will
    /// confirm any more, see [`LiveWindowState::finish_feed`].
    fn finish_feed(&mut self) -> Result<Vec<LiveTranscriptEvent>, LiveWindowProcessingError> {
        Ok(Vec::new())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LivePcmIngestionReport {
    pub processed_audio_seconds: f64,
    pub processed_sample_count: usize,
    pub window_count: usize,
    pub events: Vec<LiveTranscriptEvent>,
}

impl LivePcmIngestionReport {
    pub fn failed(&self) -> bool {
        self.events.iter().any(|event| {
            matches!(
                event,
                LiveTranscriptEvent::Error(_)
                    | LiveTranscriptEvent::SessionEnded(LiveSessionEnded {
                        reason: LiveSessionEndReason::Error,
                        ..
                    })
            )
        })
    }
}

#[derive(Debug)]
pub struct LivePcmIngestionSession {
    session_id: String,
    windows: BoundedPcmWindowSession,
    next_sequence: u64,
    final_segment_count: u64,
    failed: bool,
    active_window_index: Option<usize>,
}

struct LiveIngestionContext<'a> {
    processor: &'a mut dyn LivePcmWindowProcessor,
    events: &'a mut Vec<LiveTranscriptEvent>,
    sink: &'a mut dyn FnMut(&LiveTranscriptEvent) -> Result<(), LiveWindowProcessingError>,
    progress: &'a mut dyn LiveTranscriptionProgressObserver,
    cancellation: &'a CancellationHandle,
    started: Instant,
}

struct LiveProductWindowState<'a> {
    session_id: &'a str,
    next_sequence: &'a mut u64,
    final_segment_count: &'a mut u64,
    failed: &'a mut bool,
    active_window_index: &'a mut Option<usize>,
}

impl LivePcmIngestionSession {
    pub fn new(
        session_id: impl Into<String>,
        config: LiveWindowingConfig,
    ) -> Result<Self, LiveWindowingError> {
        validate_config(config)?;
        let windows =
            BoundedPcmWindowSession::new(bounded_pcm_window_config(config)?).map_err(|error| {
                LiveWindowingError::InvalidBoundedWindowConfig {
                    message: error.to_string(),
                }
            })?;
        Ok(Self {
            session_id: session_id.into(),
            windows,
            next_sequence: 1,
            final_segment_count: 0,
            failed: false,
            active_window_index: None,
        })
    }

    pub fn ingest_reader(
        &mut self,
        reader: &mut dyn Read,
        processor: &mut dyn LivePcmWindowProcessor,
    ) -> LivePcmIngestionReport {
        let cancellation = CancellationHandle::new();
        let mut progress = NoopLiveTranscriptionProgressObserver;
        self.ingest_reader_with_control(
            reader,
            processor,
            &mut |_| Ok(()),
            &mut progress,
            &cancellation,
        )
    }

    pub fn ingest_reader_with_event_sink(
        &mut self,
        reader: &mut dyn Read,
        processor: &mut dyn LivePcmWindowProcessor,
        sink: &mut dyn FnMut(&LiveTranscriptEvent) -> Result<(), LiveWindowProcessingError>,
    ) -> LivePcmIngestionReport {
        let cancellation = CancellationHandle::new();
        let mut progress = NoopLiveTranscriptionProgressObserver;
        self.ingest_reader_with_control(reader, processor, sink, &mut progress, &cancellation)
    }

    pub fn ingest_reader_with_observer(
        &mut self,
        reader: &mut dyn Read,
        processor: &mut dyn LivePcmWindowProcessor,
        sink: &mut dyn FnMut(&LiveTranscriptEvent) -> Result<(), LiveWindowProcessingError>,
        progress: &mut dyn LiveTranscriptionProgressObserver,
    ) -> LivePcmIngestionReport {
        let cancellation = CancellationHandle::new();
        self.ingest_reader_with_control(reader, processor, sink, progress, &cancellation)
    }

    pub fn ingest_reader_with_control(
        &mut self,
        reader: &mut dyn Read,
        processor: &mut dyn LivePcmWindowProcessor,
        sink: &mut dyn FnMut(&LiveTranscriptEvent) -> Result<(), LiveWindowProcessingError>,
        progress: &mut dyn LiveTranscriptionProgressObserver,
        cancellation: &CancellationHandle,
    ) -> LivePcmIngestionReport {
        let started = Instant::now();
        progress.observe(LiveTranscriptionProgressEvent::SessionStart {
            session_id: self.session_id.clone(),
        });

        let mut events = Vec::new();
        if cancellation.is_cancelled() {
            self.finish_cancelled(&mut events, sink, progress, started);
            return self.report(events);
        }

        let mut pending_bytes = Vec::new();
        let mut read_buffer = [0_u8; 8192];
        loop {
            if cancellation.is_cancelled() {
                break;
            }
            match reader.read(&mut read_buffer) {
                Ok(0) => {
                    if !pending_bytes.is_empty() {
                        self.emit_error(
                            &mut events,
                            sink,
                            progress,
                            started,
                            format!(
                                "truncated f32le PCM frame: {} trailing byte(s)",
                                pending_bytes.len()
                            ),
                        );
                    } else {
                        if self.has_unheard_tail() {
                            let mut context = LiveIngestionContext {
                                processor,
                                events: &mut events,
                                sink,
                                progress,
                                cancellation,
                                started,
                            };
                            let flushed = self.process_samples(None, &mut context);
                            if let Err(message) = flushed {
                                if !cancellation.is_cancelled() {
                                    self.emit_error(&mut events, sink, progress, started, message);
                                }
                            }
                        }
                        if !self.failed && !cancellation.is_cancelled() {
                            self.finish_feed(processor, &mut events, sink, progress, started);
                        }
                    }
                    break;
                }
                Ok(read_len) => {
                    let mut bytes = Vec::with_capacity(pending_bytes.len() + read_len);
                    bytes.extend_from_slice(&pending_bytes);
                    bytes.extend_from_slice(&read_buffer[..read_len]);
                    let complete_len = bytes.len() - (bytes.len() % 4);
                    pending_bytes.clear();
                    pending_bytes.extend_from_slice(&bytes[complete_len..]);
                    let samples = decode_f32le_samples(&bytes[..complete_len]);
                    let ingest_result = {
                        let mut context = LiveIngestionContext {
                            processor,
                            events: &mut events,
                            sink,
                            progress,
                            cancellation,
                            started,
                        };
                        self.process_samples(Some(&samples), &mut context)
                    };
                    if let Err(message) = ingest_result {
                        if cancellation.is_cancelled() {
                            break;
                        }
                        self.emit_error(&mut events, sink, progress, started, message);
                        break;
                    }
                    // The window reported an error event of its own.
                    if self.failed {
                        break;
                    }
                }
                Err(error) => {
                    self.emit_error(
                        &mut events,
                        sink,
                        progress,
                        started,
                        format!("live PCM reader failed: {error}"),
                    );
                    break;
                }
            }
        }

        if cancellation.is_cancelled() && !self.failed {
            self.finish_cancelled(&mut events, sink, progress, started);
        } else {
            self.finish(&mut events, sink, progress, started);
        }
        self.report(events)
    }

    /// Whether the buffer holds audio that no processed window contained.
    /// Between windows it always retains the overlap of the previous one.
    fn has_unheard_tail(&self) -> bool {
        let stats = self.windows.stats();
        let config = self.windows.config();
        let heard = if stats.windows_processed == 0 {
            0
        } else {
            config.window_samples - config.hop_samples
        };
        stats.buffered_samples > heard
    }

    /// Processes every window that `samples` completes, or with `None` the
    /// remaining audio at the end of the feed as one shorter window.
    fn process_samples(
        &mut self,
        samples: Option<&[f32]>,
        context: &mut LiveIngestionContext<'_>,
    ) -> Result<(), String> {
        let new_samples = samples.map_or(0, <[f32]>::len) as u64;
        let latest_ingested_audio_seconds = (self.windows.stats().samples_ingested + new_samples)
            as f64
            / LIVE_PCM_SAMPLE_RATE as f64;
        let Self {
            session_id,
            windows,
            next_sequence,
            final_segment_count,
            failed,
            active_window_index,
            ..
        } = self;
        let hop_samples = windows.config().hop_samples;
        let mut state = LiveProductWindowState {
            session_id,
            next_sequence,
            final_segment_count,
            failed,
            active_window_index,
        };
        let cancellation = context.cancellation;
        let mut callback_error = None;
        let mut product_stopped = false;
        let mut process = |window| match process_live_pcm_window(
            hop_samples,
            window,
            latest_ingested_audio_seconds,
            &mut state,
            context,
        ) {
            Ok(()) if *state.failed => {
                product_stopped = true;
                Err(media_core::DetectError::InvalidArgument(
                    "Native WhisperX live session stopped after a transcript error".to_string(),
                ))
            }
            Ok(()) => Ok(()),
            Err(message) => {
                callback_error = Some(message.clone());
                Err(media_core::DetectError::InvalidArgument(message))
            }
        };
        let cancelled = || cancellation.is_cancelled();
        let result = match samples {
            Some(samples) => windows.ingest(samples, &mut process, &cancelled),
            None => windows.flush(&mut process, &cancelled),
        };
        finish_bounded_window_call(result, callback_error, product_stopped, cancellation)
    }

    /// Emits what the processor still held back when the feed ended.
    fn finish_feed(
        &mut self,
        processor: &mut dyn LivePcmWindowProcessor,
        events: &mut Vec<LiveTranscriptEvent>,
        sink: &mut dyn FnMut(&LiveTranscriptEvent) -> Result<(), LiveWindowProcessingError>,
        progress: &mut dyn LiveTranscriptionProgressObserver,
        started: Instant,
    ) {
        match processor.finish_feed() {
            Ok(feed_end_events) => {
                for mut event in feed_end_events {
                    if matches!(event, LiveTranscriptEvent::Final(_)) {
                        self.final_segment_count += 1;
                    }
                    set_live_event_sequence(
                        &mut event,
                        take_next_sequence(&mut self.next_sequence),
                    );
                    self.push_event(events, sink, event);
                }
            }
            Err(error) => self.emit_error(
                events,
                sink,
                progress,
                started,
                format!("live PCM window processing failed: {error}"),
            ),
        }
    }

    fn emit_error(
        &mut self,
        events: &mut Vec<LiveTranscriptEvent>,
        sink: &mut dyn FnMut(&LiveTranscriptEvent) -> Result<(), LiveWindowProcessingError>,
        progress: &mut dyn LiveTranscriptionProgressObserver,
        started: Instant,
        message: String,
    ) {
        self.failed = true;
        progress.observe(LiveTranscriptionProgressEvent::Failure {
            session_id: self.session_id.clone(),
            window_index: self.active_window_index,
            message: message.clone(),
            duration_seconds: started.elapsed().as_secs_f64(),
        });
        let sequence = self.next_sequence();
        self.push_event(
            events,
            sink,
            LiveTranscriptEvent::Error(LiveTranscriptError {
                session_id: self.session_id.clone(),
                sequence,
                message,
                recoverable: false,
            }),
        );
    }

    fn finish_cancelled(
        &mut self,
        events: &mut Vec<LiveTranscriptEvent>,
        sink: &mut dyn FnMut(&LiveTranscriptEvent) -> Result<(), LiveWindowProcessingError>,
        progress: &mut dyn LiveTranscriptionProgressObserver,
        started: Instant,
    ) {
        progress.observe(LiveTranscriptionProgressEvent::Cancelled {
            session_id: self.session_id.clone(),
            next_window_index: self.window_count(),
            processed_audio_seconds: self.processed_audio_seconds(),
            final_segment_count: self.final_segment_count,
            duration_seconds: started.elapsed().as_secs_f64(),
        });
        self.push_session_end(events, sink, LiveSessionEndReason::Cancelled);
    }

    fn finish(
        &mut self,
        events: &mut Vec<LiveTranscriptEvent>,
        sink: &mut dyn FnMut(&LiveTranscriptEvent) -> Result<(), LiveWindowProcessingError>,
        progress: &mut dyn LiveTranscriptionProgressObserver,
        started: Instant,
    ) {
        let reason = if self.failed {
            LiveSessionEndReason::Error
        } else {
            progress.observe(LiveTranscriptionProgressEvent::Completed {
                session_id: self.session_id.clone(),
                processed_audio_seconds: self.processed_audio_seconds(),
                window_count: self.window_count(),
                final_segment_count: self.final_segment_count,
                duration_seconds: started.elapsed().as_secs_f64(),
            });
            LiveSessionEndReason::Completed
        };
        self.push_session_end(events, sink, reason);
    }

    fn push_session_end(
        &mut self,
        events: &mut Vec<LiveTranscriptEvent>,
        sink: &mut dyn FnMut(&LiveTranscriptEvent) -> Result<(), LiveWindowProcessingError>,
        reason: LiveSessionEndReason,
    ) {
        let sequence = self.next_sequence();
        self.push_event(
            events,
            sink,
            LiveTranscriptEvent::SessionEnded(LiveSessionEnded {
                session_id: self.session_id.clone(),
                sequence,
                reason,
                processed_audio_seconds: self.processed_audio_seconds(),
                final_segment_count: self.final_segment_count,
            }),
        );
    }

    fn push_event(
        &mut self,
        events: &mut Vec<LiveTranscriptEvent>,
        sink: &mut dyn FnMut(&LiveTranscriptEvent) -> Result<(), LiveWindowProcessingError>,
        event: LiveTranscriptEvent,
    ) {
        let _ = sink(&event);
        events.push(event);
    }

    fn report(&self, events: Vec<LiveTranscriptEvent>) -> LivePcmIngestionReport {
        LivePcmIngestionReport {
            processed_audio_seconds: self.processed_audio_seconds(),
            processed_sample_count: self.windows.stats().samples_ingested as usize,
            window_count: self.window_count(),
            events,
        }
    }

    fn next_sequence(&mut self) -> u64 {
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        sequence
    }

    fn processed_audio_seconds(&self) -> f64 {
        self.windows.stats().input_duration_seconds
    }

    fn window_count(&self) -> usize {
        let processed = self.windows.stats().windows_processed as usize;
        if self.failed && self.active_window_index.is_some() {
            processed.saturating_sub(1)
        } else {
            processed
        }
    }
}

fn seconds_to_sample_index(seconds: f64) -> usize {
    (seconds * LIVE_PCM_SAMPLE_RATE as f64).round() as usize
}

fn bounded_pcm_window_config(
    config: LiveWindowingConfig,
) -> Result<BoundedPcmWindowConfig, LiveWindowingError> {
    if config.hop_seconds > config.window_seconds {
        return Err(LiveWindowingError::HopExceedsWindow);
    }
    let window_samples = seconds_to_sample_index(config.window_seconds);
    let hop_samples = seconds_to_sample_index(config.hop_seconds);
    if window_samples == 0 {
        return Err(LiveWindowingError::InvalidPositiveSeconds {
            field: "window_seconds",
        });
    }
    if hop_samples == 0 {
        return Err(LiveWindowingError::InvalidPositiveSeconds {
            field: "hop_seconds",
        });
    }
    BoundedPcmWindowConfig::new(
        LIVE_PCM_SAMPLE_RATE,
        window_samples,
        hop_samples,
        window_samples,
    )
    .map_err(|error| LiveWindowingError::InvalidBoundedWindowConfig {
        message: error.to_string(),
    })
}

fn decode_f32le_samples(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|sample_bytes| {
            f32::from_le_bytes([
                sample_bytes[0],
                sample_bytes[1],
                sample_bytes[2],
                sample_bytes[3],
            ])
        })
        .collect()
}

fn process_live_pcm_window(
    hop_samples: usize,
    window: UpstreamPcmWindow,
    latest_ingested_audio_seconds: f64,
    state: &mut LiveProductWindowState<'_>,
    context: &mut LiveIngestionContext<'_>,
) -> Result<(), String> {
    let window_index = (window.start_sample / hop_samples as u64) as usize;
    let start_seconds = window.start_sample as f64 / LIVE_PCM_SAMPLE_RATE as f64;
    let end_seconds = start_seconds + window.duration_seconds(LIVE_PCM_SAMPLE_RATE);
    let window_started = Instant::now();
    context
        .progress
        .observe(LiveTranscriptionProgressEvent::WindowStart {
            session_id: state.session_id.to_string(),
            window_index,
            start_seconds,
            end_seconds,
        });
    *state.active_window_index = Some(window_index);
    let window_events = context
        .processor
        .process_window(
            LivePcmWindow {
                window_index,
                start_seconds,
                end_seconds,
                latest_ingested_audio_seconds,
                samples: window.samples,
            },
            context.progress,
        )
        .map_err(|error| format!("live PCM window processing failed: {error}"))?;
    let cancelled_during_window = context.cancellation.is_cancelled();
    *state.final_segment_count += window_events
        .iter()
        .filter(|event| matches!(event, LiveTranscriptEvent::Final(_)))
        .count() as u64;
    for mut event in window_events {
        if cancelled_during_window && matches!(event, LiveTranscriptEvent::Partial(_)) {
            continue;
        }
        let error_message = match &event {
            LiveTranscriptEvent::Error(error) => Some(error.message.clone()),
            _ => None,
        };
        set_live_event_sequence(&mut event, take_next_sequence(state.next_sequence));
        if let Some(message) = error_message {
            *state.failed = true;
            context
                .progress
                .observe(LiveTranscriptionProgressEvent::Failure {
                    session_id: state.session_id.to_string(),
                    window_index: *state.active_window_index,
                    message,
                    duration_seconds: context.started.elapsed().as_secs_f64(),
                });
        }
        let _ = (context.sink)(&event);
        context.events.push(event);
        if *state.failed {
            break;
        }
    }
    if *state.failed {
        return Ok(());
    }
    context
        .progress
        .observe(LiveTranscriptionProgressEvent::WindowEnd {
            session_id: state.session_id.to_string(),
            window_index,
            start_seconds,
            end_seconds,
            duration_seconds: window_started.elapsed().as_secs_f64(),
        });
    *state.active_window_index = None;
    Ok(())
}

fn finish_bounded_window_call(
    result: media_core::Result<()>,
    callback_error: Option<String>,
    product_stopped: bool,
    cancellation: &CancellationHandle,
) -> Result<(), String> {
    if let Some(message) = callback_error {
        return Err(message);
    }
    if product_stopped || cancellation.is_cancelled() {
        return Ok(());
    }
    result.map_err(map_bounded_window_error)
}

fn map_bounded_window_error(error: media_core::DetectError) -> String {
    match error {
        media_core::DetectError::InvalidArgument(message)
            if message == "PCM samples must be finite" =>
        {
            "non-finite f32le PCM sample".to_string()
        }
        other => format!("live PCM ingestion failed: {other}"),
    }
}

fn take_next_sequence(next_sequence: &mut u64) -> u64 {
    let sequence = *next_sequence;
    *next_sequence += 1;
    sequence
}

fn set_live_event_sequence(event: &mut LiveTranscriptEvent, sequence: u64) {
    match event {
        LiveTranscriptEvent::SessionStarted(event) => event.sequence = sequence,
        LiveTranscriptEvent::Partial(event) => event.sequence = sequence,
        LiveTranscriptEvent::Final(event) => event.sequence = sequence,
        LiveTranscriptEvent::Error(event) => event.sequence = sequence,
        LiveTranscriptEvent::SessionEnded(event) => event.sequence = sequence,
    }
}

/// Turns the transcripts of overlapping Near-Live Windows into one stream of
/// final words.
///
/// Every window cuts the speech at different points, so whole segments of two
/// windows rarely match. The state therefore works on words. It keeps the words
/// that are not final yet and lines each new window up with them on the longest
/// run of words both have. Up to the end of that run the known words stay; the
/// window's words after it replace the rest. A window hears its first and last
/// words worst, so the earlier window decides before the run and the later one
/// after it. A window that shares no run with the known words replaces those it
/// contains.
///
/// A word becomes final once it is older than the finalize lag and settled:
/// two consecutive windows agreed on it or on words after it, or the windows
/// have moved past it, so that none can revise it any more. Final words are
/// never repeated or revised.
#[derive(Debug, Clone)]
pub struct LiveWindowState {
    session_id: String,
    config: LiveWindowingConfig,
    clock: LocalIngestClock,
    next_sequence: u64,
    final_segment_count: u64,
    /// Words heard but not final yet, in feed order.
    pending_words: Vec<LiveWord>,
    /// Final words a later window can still hear, kept to recognise repeats.
    final_tail: Vec<LiveWord>,
    final_until_seconds: f64,
    failed: bool,
}

impl LiveWindowState {
    pub fn new(
        session_id: impl Into<String>,
        config: LiveWindowingConfig,
        clock: LocalIngestClock,
    ) -> Result<Self, LiveWindowingError> {
        validate_config(config)?;

        Ok(Self {
            session_id: session_id.into(),
            config,
            clock,
            next_sequence: 1,
            final_segment_count: 0,
            pending_words: Vec::new(),
            final_tail: Vec::new(),
            final_until_seconds: f64::NEG_INFINITY,
            failed: false,
        })
    }

    /// Returns the segments that became final with this window, in feed order,
    /// followed by one partial transcript of the words that are not final yet.
    pub fn observe_window(
        &mut self,
        observation: LiveWindowTranscriptObservation,
    ) -> Result<Vec<LiveTranscriptEvent>, LiveWindowingError> {
        let buffer_lag_seconds =
            observation.latest_ingested_audio_seconds - observation.window_end_seconds;
        if buffer_lag_seconds > self.config.max_buffer_lag_seconds {
            self.failed = true;
            return Ok(vec![LiveTranscriptEvent::Error(LiveTranscriptError {
                session_id: self.session_id.clone(),
                sequence: self.next_sequence(),
                message: format!(
                    "processing fell behind live input by {buffer_lag_seconds:.3} seconds"
                ),
                recoverable: false,
            })]);
        }

        self.merge_window(&observation);

        let final_before = observation.window_end_seconds - self.config.finalize_lag_seconds;
        let revisable_from = self.revisable_from(observation.window_start_seconds);
        let ready = self
            .pending_words
            .iter()
            .take_while(|word| {
                word.end_seconds <= final_before
                    && (word.settled || word.start_seconds < revisable_from)
            })
            .count();
        let mut events = self.finalize_words(ready);
        let audible_from = self.audible_from(observation.window_start_seconds);
        self.final_tail
            .retain(|word| word.end_seconds > audible_from);

        let tolerance = self.config.stability_tolerance_seconds;
        let segments = spoken_groups(&self.pending_words, tolerance)
            .map(|group| LivePartialSegment {
                start_seconds: group[0].start_seconds,
                end_seconds: group[group.len() - 1].end_seconds,
                text: joined_text(group),
                language: group[0].language.clone(),
            })
            .collect();
        let sequence = self.next_sequence();
        events.push(LiveTranscriptEvent::Partial(LivePartialTranscript {
            session_id: self.session_id.clone(),
            sequence,
            window_start_seconds: observation.window_start_seconds,
            window_end_seconds: observation.window_end_seconds,
            window_start_at_utc: self.clock.utc_at(observation.window_start_seconds),
            window_end_at_utc: self.clock.utc_at(observation.window_end_seconds),
            text: joined_text(&self.pending_words),
            segments,
        }));

        Ok(events)
    }

    /// Makes final what is still pending. Call it once when the feed has ended:
    /// no later window will confirm or revise these words.
    pub fn finish_feed(&mut self) -> Vec<LiveTranscriptEvent> {
        self.finalize_words(self.pending_words.len())
    }

    pub fn final_segment_count(&self) -> u64 {
        self.final_segment_count
    }

    pub fn has_failed(&self) -> bool {
        self.failed
    }

    fn next_sequence(&mut self) -> u64 {
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        sequence
    }

    /// A window can hear at least part of a word that ends after this time.
    fn audible_from(&self, window_start_seconds: f64) -> f64 {
        window_start_seconds - self.config.stability_tolerance_seconds
    }

    /// A window hears a word in full, and so can revise it, when the word
    /// starts at or after this time.
    fn revisable_from(&self, window_start_seconds: f64) -> f64 {
        window_start_seconds + self.config.stability_tolerance_seconds
    }

    /// Replaces the pending words the window revises with the words it heard.
    fn merge_window(&mut self, observation: &LiveWindowTranscriptObservation) {
        let tolerance = self.config.stability_tolerance_seconds;
        let window_start = observation.window_start_seconds;
        let mut heard = heard_words(&observation.segments);
        let final_len = self.final_tail.len();

        let anchor = {
            let audible_from = self.audible_from(window_start);
            let known = self
                .final_tail
                .iter()
                .chain(&self.pending_words)
                .skip_while(|word| word.end_seconds <= audible_from)
                .collect::<Vec<_>>();
            let skipped = final_len + self.pending_words.len() - known.len();
            find_anchor(&known, &heard, tolerance).map(|anchor| WindowAnchor {
                known_start: skipped + anchor.known_start,
                ..anchor
            })
        };

        let (keep, continuation_from) = match anchor {
            Some(anchor) => {
                let run_end = anchor.known_start + anchor.len;
                let settled = run_end.saturating_sub(final_len);
                for word in &mut self.pending_words[..settled] {
                    word.settled = true;
                }
                for offset in 0..anchor.len {
                    let Some(index) = (anchor.known_start + offset).checked_sub(final_len) else {
                        continue;
                    };
                    let known_word = &mut self.pending_words[index];
                    // The earlier window may have cut its last word short.
                    if known_word.ends_window {
                        let heard_word = &heard[anchor.heard_start + offset].word;
                        known_word.text.clone_from(&heard_word.text);
                        known_word.ends_window = heard_word.ends_window;
                    }
                }
                (run_end.max(final_len), anchor.heard_start + anchor.len)
            }
            None => {
                let revisable_from = self.revisable_from(window_start);
                let kept = self
                    .pending_words
                    .iter()
                    .position(|word| word.start_seconds >= revisable_from)
                    .unwrap_or(self.pending_words.len());
                (final_len + kept, 0)
            }
        };
        self.pending_words.truncate(keep - final_len);
        let covered_until = self
            .pending_words
            .last()
            .map_or(self.final_until_seconds, |word| word.end_seconds);

        let continues_the_run =
            anchor.is_some_and(|anchor| anchor.known_start + anchor.len == keep);
        let mut continuation = heard.split_off(continuation_from);
        if continues_the_run {
            // The run ended at `covered_until`, so what the window heard next
            // in the same segment lies between there and the segment's end.
            if let Some(run_end) = heard.last() {
                let same_segment = continuation
                    .iter()
                    .take_while(|heard_word| heard_word.segment == run_end.segment)
                    .count();
                if run_end.segment_end_seconds > covered_until {
                    spread_words(
                        &mut continuation[..same_segment],
                        covered_until,
                        run_end.segment_end_seconds,
                    );
                }
            }
        } else {
            // Without a shared run only the clock tells which of the window's
            // words lie in the stretch the kept words already cover.
            let covered = continuation
                .iter()
                .take_while(|heard_word| {
                    (heard_word.word.start_seconds + heard_word.word.end_seconds) / 2.0
                        < covered_until
                })
                .count();
            continuation.drain(..covered);
        }

        let mut previous_end = covered_until;
        for HeardWord { mut word, .. } in continuation {
            word.start_seconds = word.start_seconds.max(previous_end);
            word.end_seconds = word.end_seconds.max(word.start_seconds);
            previous_end = word.end_seconds;
            self.pending_words.push(word);
        }
    }

    /// Emits the first `count` pending words as final segments.
    fn finalize_words(&mut self, count: usize) -> Vec<LiveTranscriptEvent> {
        let words = self.pending_words.drain(..count).collect::<Vec<_>>();
        let mut events = Vec::new();
        for group in spoken_groups(&words, self.config.stability_tolerance_seconds) {
            let start_seconds = group[0].start_seconds;
            let end_seconds = group[group.len() - 1].end_seconds;
            self.final_segment_count += 1;
            let sequence = self.next_sequence();
            events.push(LiveTranscriptEvent::Final(LiveFinalTranscriptSegment {
                session_id: self.session_id.clone(),
                sequence,
                segment_id: format!("seg-{:06}", self.final_segment_count),
                start_seconds,
                end_seconds,
                start_at_utc: self.clock.utc_at(start_seconds),
                end_at_utc: self.clock.utc_at(end_seconds),
                text: joined_text(group),
                language: group[0].language.clone(),
            }));
        }
        if let Some(last) = words.last() {
            self.final_until_seconds = last.end_seconds;
        }
        self.final_tail.extend(words);
        events
    }
}

/// One word of the feed on the Local Ingest Clock.
#[derive(Debug, Clone, PartialEq)]
struct LiveWord {
    text: String,
    /// The letters and digits of `text` in lower case: what two windows must
    /// both have heard to agree on the word.
    key: String,
    start_seconds: f64,
    end_seconds: f64,
    language: Option<String>,
    /// Two consecutive windows agreed on this word or on words after it.
    settled: bool,
    /// The last word its window heard, where the window may have cut it short.
    ends_window: bool,
}

/// A word of the window being merged, with the segment it came from.
#[derive(Debug, Clone, PartialEq)]
struct HeardWord {
    word: LiveWord,
    segment: usize,
    segment_end_seconds: f64,
}

/// A run of `len` words that the known words and a window share.
#[derive(Debug, Clone, Copy, PartialEq)]
struct WindowAnchor {
    known_start: usize,
    heard_start: usize,
    len: usize,
}

/// The words of a window in feed order. The ASR times segments, not words, so
/// each word gets a share of its segment in proportion to its length.
fn heard_words(segments: &[LiveAsrSegmentCandidate]) -> Vec<HeardWord> {
    let mut ordered = segments.iter().collect::<Vec<_>>();
    ordered.sort_by(|left, right| left.start_seconds.total_cmp(&right.start_seconds));

    let mut heard = Vec::new();
    for (segment, candidate) in ordered.into_iter().enumerate() {
        let first = heard.len();
        heard.extend(
            word_texts(&candidate.text)
                .into_iter()
                .map(|text| HeardWord {
                    word: LiveWord {
                        key: word_key(&text),
                        text,
                        start_seconds: candidate.start_seconds,
                        end_seconds: candidate.end_seconds,
                        language: candidate.language.clone(),
                        settled: false,
                        ends_window: false,
                    },
                    segment,
                    segment_end_seconds: candidate.end_seconds,
                }),
        );
        spread_words(
            &mut heard[first..],
            candidate.start_seconds,
            candidate.end_seconds,
        );
    }
    if let Some(last) = heard.last_mut() {
        last.word.ends_window = true;
    }
    heard
}

/// Places words one after the other between two times, each in proportion to
/// its length.
fn spread_words(words: &mut [HeardWord], start_seconds: f64, end_seconds: f64) {
    let total_chars = words
        .iter()
        .map(|heard_word| heard_word.word.text.chars().count())
        .sum::<usize>();
    let end_seconds = end_seconds.max(start_seconds);
    // Exact at both ends, so the first word starts and the last one ends
    // where the segment does.
    let time_after = |chars: usize| {
        let share = chars as f64 / total_chars as f64;
        start_seconds * (1.0 - share) + end_seconds * share
    };
    let mut chars_before = 0;
    for HeardWord { word, .. } in words {
        word.start_seconds = time_after(chars_before);
        chars_before += word.text.chars().count();
        word.end_seconds = time_after(chars_before);
    }
}

/// Splits a transcript at whitespace. A token without a letter or digit, such
/// as a dash, is not a word: it stays with the word before it, or with the
/// next one at the start of the text.
fn word_texts(text: &str) -> Vec<String> {
    let mut words = Vec::<String>::new();
    let mut leading = String::new();
    for token in text.split_whitespace() {
        if !word_key(token).is_empty() {
            words.push(std::mem::take(&mut leading) + token);
        } else if let Some(previous) = words.last_mut() {
            previous.push(' ');
            previous.push_str(token);
        } else {
            leading.push_str(token);
            leading.push(' ');
        }
    }
    words
}

fn word_key(text: &str) -> String {
    text.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The longest run of words that the known words and a window share. Two
/// windows place the same word at different times, because word times are
/// estimates, so a run of several words counts wherever it lies. A single
/// shared word counts only if both place it within the tolerance. Among runs
/// of equal length the one placed closest together wins.
fn find_anchor(known: &[&LiveWord], heard: &[HeardWord], tolerance: f64) -> Option<WindowAnchor> {
    let mut best: Option<(WindowAnchor, f64)> = None;
    // Length of the shared run that ends before each heard word.
    let mut previous_runs = vec![0_usize; heard.len() + 1];
    for (known_index, known_word) in known.iter().enumerate() {
        let mut runs = vec![0_usize; heard.len() + 1];
        for (heard_index, heard_word) in heard.iter().enumerate() {
            if known_word.key != heard_word.word.key {
                continue;
            }
            let len = previous_runs[heard_index] + 1;
            runs[heard_index + 1] = len;
            let anchor = WindowAnchor {
                known_start: known_index + 1 - len,
                heard_start: heard_index + 1 - len,
                len,
            };
            let distance = (known[anchor.known_start].start_seconds
                - heard[anchor.heard_start].word.start_seconds)
                .abs();
            if len == 1 && distance > tolerance {
                continue;
            }
            let better = best.is_none_or(|(best_anchor, best_distance)| {
                len > best_anchor.len || (len == best_anchor.len && distance < best_distance)
            });
            if better {
                best = Some((anchor, distance));
            }
        }
        previous_runs = runs;
    }
    best.map(|(anchor, _)| anchor)
}

/// Splits words where the speaker paused or the language changed.
fn spoken_groups(words: &[LiveWord], pause_seconds: f64) -> impl Iterator<Item = &[LiveWord]> {
    words.chunk_by(move |previous, next| {
        next.start_seconds - previous.end_seconds <= pause_seconds
            && next.language == previous.language
    })
}

fn joined_text(words: &[LiveWord]) -> String {
    words
        .iter()
        .map(|word| word.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

fn validate_config(config: LiveWindowingConfig) -> Result<(), LiveWindowingError> {
    validate_positive_seconds("window_seconds", config.window_seconds)?;
    validate_positive_seconds("hop_seconds", config.hop_seconds)?;
    validate_positive_seconds("finalize_lag_seconds", config.finalize_lag_seconds)?;
    validate_positive_seconds("max_buffer_lag_seconds", config.max_buffer_lag_seconds)?;
    validate_positive_seconds(
        "stability_tolerance_seconds",
        config.stability_tolerance_seconds,
    )
}

fn validate_positive_seconds(field: &'static str, value: f64) -> Result<(), LiveWindowingError> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(LiveWindowingError::InvalidPositiveSeconds { field })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "event")]
pub enum LiveTranscriptEvent {
    SessionStarted(LiveSessionStarted),
    Partial(LivePartialTranscript),
    Final(LiveFinalTranscriptSegment),
    Error(LiveTranscriptError),
    SessionEnded(LiveSessionEnded),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSessionStarted {
    pub session_id: String,
    pub sequence: u64,
    pub source: String,
    pub ingest_started_at_utc: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub model_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LivePartialTranscript {
    pub session_id: String,
    pub sequence: u64,
    pub window_start_seconds: f64,
    pub window_end_seconds: f64,
    pub window_start_at_utc: String,
    pub window_end_at_utc: String,
    pub text: String,
    pub segments: Vec<LivePartialSegment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LivePartialSegment {
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveFinalTranscriptSegment {
    pub session_id: String,
    pub sequence: u64,
    pub segment_id: String,
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub start_at_utc: String,
    pub end_at_utc: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveTranscriptError {
    pub session_id: String,
    pub sequence: u64,
    pub message: String,
    pub recoverable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSessionEnded {
    pub session_id: String,
    pub sequence: u64,
    pub reason: LiveSessionEndReason,
    pub processed_audio_seconds: f64,
    pub final_segment_count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LiveSessionEndReason {
    Completed,
    Error,
    Cancelled,
}

pub fn live_transcript_events_to_jsonl(
    events: &[LiveTranscriptEvent],
) -> Result<String, serde_json::Error> {
    let mut jsonl = String::new();
    for event in events {
        jsonl.push_str(&serde_json::to_string(event)?);
        jsonl.push('\n');
    }
    Ok(jsonl)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_emits_one_partial_and_no_final_before_the_lag() {
        let mut state = state(LiveWindowingConfig::default());

        let events = state
            .observe_window(observation(
                0.0,
                5.0,
                vec![candidate(0.4, 1.8, "hello wor")],
            ))
            .expect("window is accepted");

        assert_eq!(events.len(), 1);
        assert_eq!(partial_text(&events), "hello wor");
        assert_eq!(state.final_segment_count(), 0);
    }

    #[test]
    fn final_and_partial_events_carry_feed_and_clock_times() {
        let mut state = state(LiveWindowingConfig::default());

        let first = state
            .observe_window(observation(
                0.0,
                5.0,
                vec![candidate(0.4, 1.8, " hello   world ")],
            ))
            .expect("first window accepted");
        let second = state
            .observe_window(observation(2.5, 7.5, Vec::new()))
            .expect("second window accepted");

        assert_eq!(
            first,
            vec![LiveTranscriptEvent::Partial(LivePartialTranscript {
                session_id: "session-1".to_string(),
                sequence: 1,
                window_start_seconds: 0.0,
                window_end_seconds: 5.0,
                window_start_at_utc: "2026-06-22T15:30:00.000Z".to_string(),
                window_end_at_utc: "2026-06-22T15:30:05.000Z".to_string(),
                text: "hello world".to_string(),
                segments: vec![LivePartialSegment {
                    start_seconds: 0.4,
                    end_seconds: 1.8,
                    text: "hello world".to_string(),
                    language: Some("en".to_string()),
                }],
            })]
        );
        assert_eq!(
            second,
            vec![
                LiveTranscriptEvent::Final(LiveFinalTranscriptSegment {
                    session_id: "session-1".to_string(),
                    sequence: 2,
                    segment_id: "seg-000001".to_string(),
                    start_seconds: 0.4,
                    end_seconds: 1.8,
                    start_at_utc: "2026-06-22T15:30:00.400Z".to_string(),
                    end_at_utc: "2026-06-22T15:30:01.800Z".to_string(),
                    text: "hello world".to_string(),
                    language: Some("en".to_string()),
                }),
                LiveTranscriptEvent::Partial(LivePartialTranscript {
                    session_id: "session-1".to_string(),
                    sequence: 3,
                    window_start_seconds: 2.5,
                    window_end_seconds: 7.5,
                    window_start_at_utc: "2026-06-22T15:30:02.500Z".to_string(),
                    window_end_at_utc: "2026-06-22T15:30:07.500Z".to_string(),
                    text: String::new(),
                    segments: Vec::new(),
                }),
            ]
        );
        assert_eq!(state.final_segment_count(), 1);
    }

    #[test]
    fn lag_failure_emits_error_instead_of_dropping_speech() {
        let mut state = state(LiveWindowingConfig {
            max_buffer_lag_seconds: 3.0,
            ..LiveWindowingConfig::default()
        });

        let events = state
            .observe_window(LiveWindowTranscriptObservation {
                latest_ingested_audio_seconds: 9.1,
                ..observation(0.0, 5.0, vec![candidate(0.4, 1.8, "hello world")])
            })
            .expect("lag is reported as an event");

        assert_eq!(
            events,
            vec![LiveTranscriptEvent::Error(LiveTranscriptError {
                session_id: "session-1".to_string(),
                sequence: 1,
                message: "processing fell behind live input by 4.100 seconds".to_string(),
                recoverable: false,
            })]
        );
        assert!(state.has_failed());
    }

    /// Words spoken one after the other from second 0, each 0.4 s long, as one
    /// window hears them: a word the window cuts loses the part outside it.
    fn heard_between(words: &[String], start: f64, end: f64) -> String {
        let mut heard = Vec::new();
        for (index, word) in words.iter().enumerate() {
            let word_start = index as f64 * 0.4;
            let word_end = word_start + 0.4;
            if word_end <= start + 1e-9 || word_start >= end - 1e-9 {
                continue;
            }
            if word_start < start - 1e-9 {
                heard.push(word[1..].to_string());
            } else if word_end > end + 1e-9 {
                heard.push(word[..word.len() - 1].to_string());
            } else {
                heard.push(word.clone());
            }
        }
        heard.join(" ")
    }

    #[test]
    fn continuous_speech_cut_differently_by_each_window_becomes_final_once() {
        let words = (0..50)
            .map(|index| format!("w{index:03}"))
            .collect::<Vec<_>>();
        let mut state = state(LiveWindowingConfig::default());
        let mut finals = Vec::<LiveFinalTranscriptSegment>::new();

        for index in 0..7 {
            let start = index as f64 * 2.5;
            let end = start + 5.0;
            // One segment that spans the window, as Whisper reports speech
            // without a pause.
            let text = heard_between(&words, start, end);
            let events = state
                .observe_window(observation(start, end, vec![candidate(start, end, &text)]))
                .expect("window accepted");
            finals.extend(final_segments(&events).into_iter().cloned());

            // What is final plus what is partial is the speech so far, except
            // for the word the window cut at its end.
            let mut so_far = finals
                .iter()
                .flat_map(|segment| segment.text.split(' '))
                .chain(partial_text(&events).split(' '))
                .collect::<Vec<_>>();
            if end < 20.0 {
                so_far.pop();
            }
            assert_eq!(so_far, words[..so_far.len()], "after the window to {end}");
        }
        assert!(
            finals.len() >= 5,
            "only {} finals while the feed ran",
            finals.len()
        );
        finals.extend(final_segments(&state.finish_feed()).into_iter().cloned());

        let final_text = finals
            .iter()
            .map(|segment| segment.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(final_text, words.join(" "));
        for pair in finals.windows(2) {
            assert!(
                pair[0].end_seconds <= pair[1].start_seconds,
                "{:?} overlaps {:?}",
                pair[0],
                pair[1]
            );
        }
        assert_eq!(state.final_segment_count(), finals.len() as u64);
    }

    #[test]
    fn the_end_of_the_feed_makes_pending_words_final() {
        let mut state = state(LiveWindowingConfig::default());
        let events = state
            .observe_window(observation(
                0.0,
                5.0,
                vec![candidate(1.0, 4.0, "still being said")],
            ))
            .expect("window accepted");
        assert!(final_segments(&events).is_empty());

        let feed_end = state.finish_feed();

        assert_eq!(final_texts(&feed_end), ["still being said"]);
        assert_eq!(feed_end.len(), 1);
        assert!(state.finish_feed().is_empty());
    }

    /// Feeds windows whose candidates lie inside them, as native ASR windows
    /// do, and returns the finals as (window end, start, text).
    fn finals_for(
        config: LiveWindowingConfig,
        window_count: usize,
        heard: impl Fn(f64, f64) -> Vec<LiveAsrSegmentCandidate>,
    ) -> (Vec<(f64, f64, String)>, LiveWindowState) {
        let mut state = state(config);
        let mut finals = Vec::new();
        for index in 0..window_count {
            let start = index as f64 * config.hop_seconds;
            let end = start + config.window_seconds;
            let events = state
                .observe_window(observation(start, end, heard(start, end)))
                .expect("window accepted");
            for segment in final_segments(&events) {
                finals.push((end, segment.start_seconds, segment.text.clone()));
            }
        }
        (finals, state)
    }

    /// The candidates of `speech` that lie inside the window.
    fn inside(
        speech: &[LiveAsrSegmentCandidate],
        start: f64,
        end: f64,
    ) -> Vec<LiveAsrSegmentCandidate> {
        speech
            .iter()
            .filter(|candidate| start <= candidate.start_seconds && candidate.end_seconds <= end)
            .cloned()
            .collect()
    }

    #[test]
    fn confirmed_speech_becomes_final_after_the_lag_moved_past_its_windows() {
        let speech = [candidate(3.0, 4.5, "hello world")];
        let (finals, _) = finals_for(LiveWindowingConfig::default(), 4, |start, end| {
            inside(&speech, start, end)
        });

        assert_eq!(finals, vec![(10.0, 3.0, "hello world".to_string())]);
    }

    #[test]
    fn speech_heard_in_many_windows_becomes_final_once() {
        let config = LiveWindowingConfig {
            hop_seconds: 1.0,
            finalize_lag_seconds: 2.0,
            ..LiveWindowingConfig::default()
        };
        let speech = [candidate(4.0, 4.5, "yes")];
        let (finals, _) = finals_for(config, 8, |start, end| inside(&speech, start, end));

        assert_eq!(finals, vec![(7.0, 4.0, "yes".to_string())]);
    }

    #[test]
    fn a_later_window_that_disagrees_withdraws_the_earlier_text() {
        let config = LiveWindowingConfig {
            hop_seconds: 1.0,
            ..LiveWindowingConfig::default()
        };
        let (finals, _) = finals_for(config, 8, |start, end| {
            if start > 4.0 {
                Vec::new()
            } else if end < 7.0 {
                vec![candidate(4.0, 4.5, "yes")]
            } else {
                vec![candidate(4.0, 4.5, "yet")]
            }
        });

        assert_eq!(finals, vec![(10.0, 4.0, "yet".to_string())]);
    }

    #[test]
    fn speech_heard_in_only_one_window_becomes_final() {
        let (finals, state) = finals_for(LiveWindowingConfig::default(), 200, |start, _| {
            vec![candidate(start + 0.5, start + 1.5, "only in this window")]
        });

        // Each utterance lies before the next window, which is the one that
        // moves the lag past it.
        assert_eq!(finals.len(), 199);
        assert_eq!(finals[0], (7.5, 0.5, "only in this window".to_string()));
        assert_eq!(
            finals[198],
            (502.5, 495.5, "only in this window".to_string())
        );
        assert_eq!(joined_text(&state.pending_words), "only in this window");
        assert!(
            state.final_tail.len() <= 8,
            "{} final words kept",
            state.final_tail.len()
        );
    }

    #[test]
    fn silence_between_utterances_keeps_them_apart() {
        let speech = [
            candidate(0.5, 1.2, "good morning"),
            candidate(2.0, 2.4, "everyone"),
            candidate(11.0, 12.5, "see you later"),
        ];
        let (finals, _) = finals_for(LiveWindowingConfig::default(), 7, |start, end| {
            inside(&speech, start, end)
        });

        assert_eq!(
            finals,
            vec![
                (7.5, 0.5, "good morning".to_string()),
                (7.5, 2.0, "everyone".to_string()),
                (17.5, 11.0, "see you later".to_string()),
            ]
        );
    }

    /// One second of hop and of lag, so that three windows hear each word and
    /// the lag alone never holds a word back.
    fn short_lag() -> LiveWindowingConfig {
        LiveWindowingConfig {
            hop_seconds: 1.0,
            finalize_lag_seconds: 1.0,
            ..LiveWindowingConfig::default()
        }
    }

    #[test]
    fn words_two_windows_disagree_on_stay_partial_until_the_next_window_agrees() {
        let mut state = state(short_lag());

        let first = state
            .observe_window(observation(0.0, 5.0, vec![candidate(3.0, 4.0, "red fox")]))
            .expect("first window accepted");
        let second = state
            .observe_window(observation(1.0, 6.0, vec![candidate(3.0, 4.0, "red box")]))
            .expect("second window accepted");
        let third = state
            .observe_window(observation(2.0, 7.0, vec![candidate(3.0, 4.0, "red box")]))
            .expect("third window accepted");

        assert!(final_segments(&first).is_empty());
        assert_eq!(partial_text(&first), "red fox");
        // Both windows heard "red"; the second one decides what follows, but
        // only tentatively.
        assert_eq!(final_texts(&second), ["red"]);
        assert_eq!(partial_text(&second), "box");
        assert_eq!(final_texts(&third), ["box"]);
        assert_eq!(partial_text(&third), "");
    }

    #[test]
    fn words_two_windows_disagree_on_become_final_when_the_feed_ends() {
        let mut state = state(short_lag());

        state
            .observe_window(observation(0.0, 5.0, vec![candidate(3.0, 4.0, "red fox")]))
            .expect("first window accepted");
        let second = state
            .observe_window(observation(1.0, 6.0, vec![candidate(3.0, 4.0, "red box")]))
            .expect("second window accepted");
        let feed_end = state.finish_feed();

        assert_eq!(final_texts(&second), ["red"]);
        assert_eq!(final_texts(&feed_end), ["box"]);
    }

    #[test]
    fn a_disputed_word_the_windows_moved_past_takes_the_last_version() {
        // With the default hop only two windows hear each word, so a third
        // opinion never comes.
        let (finals, _) = finals_for(LiveWindowingConfig::default(), 4, |start, _| {
            if start == 0.0 {
                vec![candidate(3.0, 4.0, "red fox")]
            } else if start == 2.5 {
                vec![candidate(3.0, 4.0, "red box")]
            } else {
                Vec::new()
            }
        });

        assert_eq!(finals, vec![(10.0, 3.0, "red box".to_string())]);
    }

    #[test]
    fn final_words_are_not_revised_by_later_windows() {
        let mut state = state(short_lag());
        let mut finals = Vec::new();
        let mut partials = Vec::new();
        for (start, text) in [
            (0.0, "hello world"),
            (1.0, "hello world"),
            (2.0, "changed text"),
            (3.0, ""),
        ] {
            let segments = if text.is_empty() {
                Vec::new()
            } else {
                vec![candidate(3.0, 4.0, text)]
            };
            let events = state
                .observe_window(observation(start, start + 5.0, segments))
                .expect("window accepted");
            finals.extend(final_texts(&events).into_iter().map(str::to_string));
            partials.push(partial_text(&events).to_string());
        }
        finals.extend(
            final_texts(&state.finish_feed())
                .into_iter()
                .map(str::to_string),
        );

        assert_eq!(finals, ["hello world"]);
        assert_eq!(partials, ["hello world", "", "", ""]);
    }

    #[test]
    fn a_window_that_repeats_final_words_adds_only_what_follows() {
        let mut state = state(short_lag());
        let finals = final_texts_of_feed(
            &mut state,
            [
                (0.0, candidate(3.0, 4.0, "hello world")),
                (1.0, candidate(3.0, 4.0, "hello world")),
                (2.0, candidate(3.0, 6.0, "Hello world, here we are")),
                (3.0, candidate(3.2, 6.0, "world here we are")),
            ],
        );

        assert_eq!(finals, ["hello world", "here we are"]);
    }

    #[test]
    fn text_at_a_window_edge_takes_the_spelling_of_the_window_that_heard_it_inside() {
        let mut state = state(LiveWindowingConfig::default());
        // Whisper ends a window with a full stop and starts the next one with
        // a capital letter, wherever the cut falls in the sentence.
        let finals = final_texts_of_feed(
            &mut state,
            [
                (0.0, candidate(1.0, 5.0, "So then we came home.")),
                (2.5, candidate(2.5, 7.5, "Then we came home and slept.")),
            ],
        );

        assert_eq!(finals.join(" "), "So then we came home and slept.");
    }

    #[test]
    fn a_repeated_phrase_lines_up_with_its_nearest_occurrence() {
        let mut state = state(LiveWindowingConfig {
            hop_seconds: 1.0,
            ..LiveWindowingConfig::default()
        });

        // The second window missed the first "go home now".
        let finals = final_texts_of_feed(
            &mut state,
            [
                (0.0, candidate(1.0, 5.0, "and go home now then go home now")),
                (1.0, candidate(3.5, 6.0, "go home now okay")),
            ],
        );

        assert_eq!(finals.join(" "), "and go home now then go home now okay");
    }

    #[test]
    fn a_token_without_letters_stays_with_its_neighbour() {
        let mut state = state(LiveWindowingConfig::default());
        state
            .observe_window(observation(
                0.0,
                5.0,
                vec![candidate(1.0, 4.0, "- wait — what ?")],
            ))
            .expect("window accepted");

        assert_eq!(joined_keys(&state.pending_words), ["wait", "what"]);
        assert_eq!(final_texts(&state.finish_feed()), ["- wait — what ?"]);
    }

    /// The windows of a 30 s clip of continuous synthetic speech as Whisper
    /// `tiny.en` heard them, as (window start, segment start, segment end,
    /// text): one segment per window, each with its own mishearings at the
    /// start and the end. The sixth window missed nearly all of its speech.
    const WINDOWS_AS_HEARD: [(f64, f64, f64, &str); 11] = [
        (0.0, 0.17, 5.0, "The old lighthouse keeper climbed the winding stairs every evening before the sun went down"),
        (2.5, 2.5, 7.5, "The sun went down and he checked the great lamp carefully because"),
        (5.0, 5.0, 10.0, "The show is a great one and he checked the great lamp carefully because the ships that passed the rocky coast depended on it"),
        (7.5, 7.5, 12.5, "The ships that passed the rocky coast depended on its steady light during the long winter storms and the"),
        (10.0, 10.0, 15.0, "The United States Study Life During the Long Winter Storms East 808 through the night, listening to the winter"),
        (12.5, 12.5, 17.5, "the next day to wake"),
        (15.0, 15.0, 20.0, "and the waves and riding short notes in a worn leather book about the weather, the tithes and the"),
        (17.5, 17.5, 22.5, "the other book about the weather, the tides and the vessels he had seen when spring finally returned."),
        (20.0, 20.0, 25.0, "He had seen, when spring finally returned, the fisherman from the village brought him fresh air, and the man"),
        (22.5, 22.5, 27.3, "The fisherman from the village brought him fresh bread and told him stories about the harbor"),
        (25.0, 25.0, 30.0, "The story is about the harbor, the market, and the children who are learning to sail with the people who are in the world."),
    ];

    #[test]
    fn windows_as_whisper_heard_them_become_one_transcript() {
        let mut state = state(LiveWindowingConfig::default());

        let finals = final_texts_of_feed(
            &mut state,
            WINDOWS_AS_HEARD.map(|(window_start, start, end, text)| {
                (window_start, candidate(start, end, text))
            }),
        );

        // One final per window, and the feed end makes the rest final. No
        // window's mishearing at its start or end survives, except the sixth
        // window's: no other window agreed with it, so its words stand where
        // only it and the fifth window heard the speech.
        assert_eq!(
            finals,
            [
                "The old lighthouse keeper climbed the",
                "winding stairs every evening before the sun went down",
                "and he checked the great lamp carefully because",
                "the ships that passed the rocky coast depended on",
                "its steady light during the long winter storms East",
                "808 through next",
                "day and riding short notes in a worn",
                "leather book about the weather, the tides and the",
                "vessels he had seen when spring finally returned,",
                "the fisherman from the village brought him fresh bread",
                "and told him stories about the harbor, the market, and the children who are learning to sail with the people who are in the world.",
            ]
        );
    }

    /// The text of every final that windows of the default size give, each
    /// with the one segment it heard, and that the end of the feed gives.
    fn final_texts_of_feed<const N: usize>(
        state: &mut LiveWindowState,
        windows: [(f64, LiveAsrSegmentCandidate); N],
    ) -> Vec<String> {
        let mut finals = Vec::new();
        for (window_start, heard) in windows {
            let events = state
                .observe_window(observation(window_start, window_start + 5.0, vec![heard]))
                .expect("window accepted");
            finals.extend(final_texts(&events).into_iter().map(str::to_string));
        }
        finals.extend(
            final_texts(&state.finish_feed())
                .into_iter()
                .map(str::to_string),
        );
        finals
    }

    /// 2026-06-22T15:30:00Z.
    fn clock() -> LocalIngestClock {
        LocalIngestClock::starting_at(UNIX_EPOCH + Duration::from_secs(1_782_142_200))
    }

    fn state(config: LiveWindowingConfig) -> LiveWindowState {
        LiveWindowState::new("session-1", config, clock()).expect("valid config")
    }

    fn observation(
        window_start_seconds: f64,
        window_end_seconds: f64,
        segments: Vec<LiveAsrSegmentCandidate>,
    ) -> LiveWindowTranscriptObservation {
        LiveWindowTranscriptObservation {
            window_start_seconds,
            window_end_seconds,
            latest_ingested_audio_seconds: window_end_seconds,
            segments,
        }
    }

    fn candidate(start_seconds: f64, end_seconds: f64, text: &str) -> LiveAsrSegmentCandidate {
        LiveAsrSegmentCandidate {
            start_seconds,
            end_seconds,
            text: text.to_string(),
            language: Some("en".to_string()),
        }
    }

    fn final_segments(events: &[LiveTranscriptEvent]) -> Vec<&LiveFinalTranscriptSegment> {
        events
            .iter()
            .filter_map(|event| match event {
                LiveTranscriptEvent::Final(segment) => Some(segment),
                _ => None,
            })
            .collect()
    }

    fn final_texts(events: &[LiveTranscriptEvent]) -> Vec<&str> {
        final_segments(events)
            .into_iter()
            .map(|segment| segment.text.as_str())
            .collect()
    }

    /// The text of the one partial transcript a window emits, after its finals.
    fn partial_text(events: &[LiveTranscriptEvent]) -> &str {
        match events.last() {
            Some(LiveTranscriptEvent::Partial(partial)) => &partial.text,
            other => panic!("a window must end with a partial transcript, got {other:?}"),
        }
    }

    fn joined_keys(words: &[LiveWord]) -> Vec<&str> {
        words.iter().map(|word| word.key.as_str()).collect()
    }

    #[test]
    fn session_started_serializes_camel_case_event_contract() {
        let event = LiveTranscriptEvent::SessionStarted(LiveSessionStarted {
            session_id: "session-1".to_string(),
            sequence: 1,
            source: "rtsp://camera/live".to_string(),
            ingest_started_at_utc: "2026-06-22T15:30:00Z".to_string(),
            sample_rate: 16_000,
            channels: 1,
            model_id: "tiny.en".to_string(),
            language: Some("en".to_string()),
        });

        let json = serde_json::to_value(&event).expect("event serializes");

        assert_eq!(
            json,
            serde_json::json!({
                "event": "sessionStarted",
                "sessionId": "session-1",
                "sequence": 1,
                "source": "rtsp://camera/live",
                "ingestStartedAtUtc": "2026-06-22T15:30:00Z",
                "sampleRate": 16000,
                "channels": 1,
                "modelId": "tiny.en",
                "language": "en"
            })
        );
    }

    #[test]
    fn live_transcript_events_serialize_all_jsonl_shapes() {
        let events = vec![
            LiveTranscriptEvent::Partial(LivePartialTranscript {
                session_id: "session-1".to_string(),
                sequence: 2,
                window_start_seconds: 0.0,
                window_end_seconds: 5.0,
                window_start_at_utc: "2026-06-22T15:30:00Z".to_string(),
                window_end_at_utc: "2026-06-22T15:30:05Z".to_string(),
                text: "hello wor".to_string(),
                segments: vec![LivePartialSegment {
                    start_seconds: 0.4,
                    end_seconds: 1.8,
                    text: "hello wor".to_string(),
                    language: Some("en".to_string()),
                }],
            }),
            LiveTranscriptEvent::Final(LiveFinalTranscriptSegment {
                session_id: "session-1".to_string(),
                sequence: 3,
                segment_id: "seg-000001".to_string(),
                start_seconds: 0.4,
                end_seconds: 1.9,
                start_at_utc: "2026-06-22T15:30:00.400Z".to_string(),
                end_at_utc: "2026-06-22T15:30:01.900Z".to_string(),
                text: "hello world".to_string(),
                language: Some("en".to_string()),
            }),
            LiveTranscriptEvent::Error(LiveTranscriptError {
                session_id: "session-1".to_string(),
                sequence: 4,
                message: "processing fell behind live input".to_string(),
                recoverable: false,
            }),
            LiveTranscriptEvent::SessionEnded(LiveSessionEnded {
                session_id: "session-1".to_string(),
                sequence: 5,
                reason: LiveSessionEndReason::Error,
                processed_audio_seconds: 12.5,
                final_segment_count: 1,
            }),
        ];

        let jsonl = live_transcript_events_to_jsonl(&events).expect("events serialize");
        let lines = jsonl.lines().collect::<Vec<_>>();

        assert_eq!(lines.len(), 4);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(lines[0]).expect("partial json"),
            serde_json::json!({
                "event": "partial",
                "sessionId": "session-1",
                "sequence": 2,
                "windowStartSeconds": 0.0,
                "windowEndSeconds": 5.0,
                "windowStartAtUtc": "2026-06-22T15:30:00Z",
                "windowEndAtUtc": "2026-06-22T15:30:05Z",
                "text": "hello wor",
                "segments": [{
                    "startSeconds": 0.4,
                    "endSeconds": 1.8,
                    "text": "hello wor",
                    "language": "en"
                }]
            })
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(lines[1]).expect("final json"),
            serde_json::json!({
                "event": "final",
                "sessionId": "session-1",
                "sequence": 3,
                "segmentId": "seg-000001",
                "startSeconds": 0.4,
                "endSeconds": 1.9,
                "startAtUtc": "2026-06-22T15:30:00.400Z",
                "endAtUtc": "2026-06-22T15:30:01.900Z",
                "text": "hello world",
                "language": "en"
            })
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(lines[2]).expect("error json"),
            serde_json::json!({
                "event": "error",
                "sessionId": "session-1",
                "sequence": 4,
                "message": "processing fell behind live input",
                "recoverable": false
            })
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(lines[3]).expect("ended json"),
            serde_json::json!({
                "event": "sessionEnded",
                "sessionId": "session-1",
                "sequence": 5,
                "reason": "error",
                "processedAudioSeconds": 12.5,
                "finalSegmentCount": 1
            })
        );
        assert!(jsonl.ends_with('\n'));
    }
}
