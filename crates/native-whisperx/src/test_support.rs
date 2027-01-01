//! Fixtures shared by the unit tests of several modules.

#[cfg(feature = "media-decode")]
use std::path::Path;

#[cfg(feature = "diarization")]
use audio_analysis_speakers::SpeakerLibrary;
#[cfg(feature = "diarization")]
use audio_analysis_transcription::LoadedAudio;
#[cfg(feature = "diarization")]
use media_core::TranscriptionContract;

use crate::workflow::{
    CancellationHandle, TranscriptionProgressEvent, TranscriptionProgressObserver,
    TranscriptionProgressTask,
};

#[cfg(feature = "media-decode")]
pub(crate) fn assert_selected_media_test_runtime() {
    let ffmpeg = std::process::Command::new("ffmpeg")
        .arg("-version")
        .output();
    let ffprobe = std::process::Command::new("ffprobe")
        .arg("-version")
        .output();
    let flite = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-h", "filter=flite"])
        .output();
    assert!(
        ffmpeg.is_ok_and(|output| output.status.success()),
        "selected-media tests require ffmpeg on PATH"
    );
    assert!(
        ffprobe.is_ok_and(|output| output.status.success()),
        "selected-media tests require ffprobe on PATH"
    );
    assert!(
        flite.is_ok_and(|output| {
            output.status.success()
                && String::from_utf8_lossy(&output.stdout).contains("Filter flite")
        }),
        "selected-media tests require FFmpeg's deterministic flite speech filter"
    );
}

#[cfg(feature = "media-decode")]
pub(crate) fn write_two_spoken_audio_track_media(
    path: &Path,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let output = std::process::Command::new("ffmpeg")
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
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "ffmpeg failed to create spoken selected-media fixture: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(())
}

#[cfg(feature = "media-decode")]
pub(crate) fn write_video_only_media(
    path: &Path,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let output = std::process::Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=16x16:d=0.2",
            "-an",
            "-c:v",
            "ffv1",
        ])
        .arg(path)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "ffmpeg failed to create video-only fixture: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct RecordingProgressObserver {
    pub(crate) events: Vec<TranscriptionProgressEvent>,
}

impl TranscriptionProgressObserver for RecordingProgressObserver {
    fn observe(&mut self, event: TranscriptionProgressEvent) {
        self.events.push(event);
    }
}

pub(crate) struct CancellingProgressObserver {
    pub(crate) cancellation: CancellationHandle,
    pub(crate) cancel_at: TranscriptionProgressTask,
    pub(crate) after_task: bool,
    pub(crate) events: Vec<TranscriptionProgressEvent>,
}

impl TranscriptionProgressObserver for CancellingProgressObserver {
    fn observe(&mut self, event: TranscriptionProgressEvent) {
        let should_cancel = if self.after_task {
            matches!(
                event,
                TranscriptionProgressEvent::TaskEnd { task, .. } if task == self.cancel_at
            )
        } else {
            matches!(
                event,
                TranscriptionProgressEvent::TaskStart { task, .. } if task == self.cancel_at
            )
        };
        if should_cancel {
            self.cancellation.cancel();
        }
        self.events.push(event);
    }
}

#[cfg(feature = "diarization")]
pub(crate) fn other_model_library(
) -> std::result::Result<SpeakerLibrary, Box<dyn std::error::Error>> {
    use audio_analysis_speakers::{
        SpeakerEmbedding, SpeakerEmbeddingModel, SpeakerEmbeddingModelFamily, SpeakerId,
        SpeakerLabel, SpeakerProfile,
    };

    let model = SpeakerEmbeddingModel::new(
        SpeakerEmbeddingModelFamily::Pyannote,
        "pyannote/speaker-diarization-community-1",
        "community-1",
        2,
    )?;
    let mut library = SpeakerLibrary::new();
    library.add_profile(
        SpeakerProfile::new(SpeakerId::new("alice")?, SpeakerLabel::new("Alice")?)
            .with_embedding(SpeakerEmbedding::new(vec![1.0, 0.0], model, 16_000)?)?,
    )?;
    Ok(library)
}

#[cfg(feature = "diarization")]
pub(crate) fn two_speaker_loaded_audio() -> LoadedAudio {
    let sample_rate = 16_000;
    let mut samples = vec![0.0_f32; sample_rate as usize * 2];
    let first_start = (0.20 * sample_rate as f32) as usize;
    let first_end = (0.50 * sample_rate as f32) as usize;
    let second_start = (1.00 * sample_rate as f32) as usize;
    let second_end = (1.40 * sample_rate as f32) as usize;
    sine_into(
        &mut samples[first_start..first_end],
        sample_rate,
        0.20,
        220.0,
    );
    sine_into(
        &mut samples[second_start..second_end],
        sample_rate,
        1.00,
        1_200.0,
    );
    LoadedAudio {
        samples,
        sample_rate,
        channels: 1,
        source: Some("synthetic-two-speaker".to_string()),
    }
}

pub(crate) fn sine_into(samples: &mut [f32], sample_rate: u32, start_seconds: f32, freq_hz: f32) {
    for (offset, sample) in samples.iter_mut().enumerate() {
        let t = start_seconds + offset as f32 / sample_rate as f32;
        *sample = (2.0 * std::f32::consts::PI * freq_hz * t).sin() * 0.5;
    }
}

#[cfg(feature = "diarization")]
pub(crate) fn timed_transcript(
    words: Vec<(&str, f64, f64)>,
) -> std::result::Result<TranscriptionContract, Box<dyn std::error::Error>> {
    let end_seconds = words.iter().map(|(_, _, end)| *end).fold(2.0, f64::max);
    let mut segment = media_core::TranscriptSegmentContract::new(
        0,
        words
            .iter()
            .map(|(word, _, _)| *word)
            .collect::<Vec<_>>()
            .join(" "),
    )
    .with_time_range(Some(0.0), Some(end_seconds))?;
    for (text, start_seconds, end_seconds) in words {
        segment.push_word(
            media_core::TranscriptWordContract::new(text)
                .with_time_range(Some(start_seconds), Some(end_seconds))?,
        )?;
    }
    let mut transcript = TranscriptionContract::new(vec![segment]);
    transcript.language = Some("en".to_string());
    Ok(transcript)
}
