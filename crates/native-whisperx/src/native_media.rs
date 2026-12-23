//! Media input checks and decoding before any native provider starts.

use std::path::Path;
use std::time::Instant;

#[cfg(feature = "media-decode")]
use audio_analysis_io::{
    probe_streams, validate_audio_stream_selection, AudioStreamSelection,
    AudioStreamSelectionErrorReason, FfmpegError, MediaStream, MediaStreamInventory, MediaType,
};
use audio_analysis_transcription::{
    LoadedAudio, TranscriptionPipelineRequest, TranscriptionSource,
};

use crate::config::{
    AsrProvider, InputSource, NativeWhisperxConfig, NativeWhisperxError, SelectedMediaError,
    SelectedMediaInput,
};
#[cfg(feature = "media-decode")]
use crate::config::{
    SelectedMediaErrorReason, SelectedMediaStream, SelectedMediaStreamInventory, SelectedMediaType,
};

pub(crate) fn validate_selected_media_source(
    config: &NativeWhisperxConfig,
    selected_media: Option<SelectedMediaInput>,
) -> Result<(), SelectedMediaError> {
    let Some(selected_media) = selected_media else {
        return Ok(());
    };
    if config.asr.provider != AsrProvider::Native {
        return Ok(());
    }
    let InputSource::Path { path } = &config.input else {
        return Ok(());
    };
    #[cfg(not(feature = "media-decode"))]
    {
        let _ = selected_media;
        Err(NativeWhisperxError::InvalidConfig(format!(
            "native non-WAV media input `{}` requires the media-decode feature for FFmpeg-backed container/video input; enable media-decode, pass WAV or Samples",
            path.display()
        ))
        .into())
    }
    #[cfg(feature = "media-decode")]
    {
        let inventory = probe_streams(path)
            .map_err(|error| selected_media_error(path, selected_media.audio_track, error))?;
        validate_audio_stream_selection(
            &inventory,
            AudioStreamSelection::AudioOrdinal(selected_media.audio_track),
        )
        .map_err(|error| selected_media_error(path, selected_media.audio_track, error))?;
        Ok(())
    }
}

pub(crate) fn predecode_native_request_input(
    mut request: TranscriptionPipelineRequest,
) -> Result<(TranscriptionPipelineRequest, Vec<String>), NativeWhisperxError> {
    let (source, diagnostics) = predecode_native_source(request.source)?;
    request.source = source;
    Ok((request, diagnostics))
}

fn predecode_native_source(
    source: TranscriptionSource,
) -> Result<(TranscriptionSource, Vec<String>), NativeWhisperxError> {
    let TranscriptionSource::Path { path } = &source else {
        return Ok((source, Vec::new()));
    };
    let route = native_path_decode_route(path);
    #[cfg(not(feature = "media-decode"))]
    if route != "native-wav-reader" {
        return Err(NativeWhisperxError::InvalidConfig(format!(
            "native non-WAV media input `{}` requires the media-decode feature for FFmpeg-backed container/video input; enable media-decode, pass WAV or Samples",
            path.display()
        )));
    }

    let decode_started = Instant::now();
    #[cfg(feature = "media-decode")]
    let audio = LoadedAudio::mono_16khz_from_source(&source)
        .map_err(|error| native_path_decode_error(path, route, error))?;
    #[cfg(not(feature = "media-decode"))]
    let audio = LoadedAudio::mono_16khz_from_source(&source)
        .map_err(|error| native_path_decode_error(path, route, error))?;
    Ok(decoded_source_with_diagnostics(
        audio,
        path,
        route,
        None,
        decode_started,
    ))
}

fn decoded_source_with_diagnostics(
    audio: LoadedAudio,
    path: &Path,
    route: &'static str,
    audio_track: Option<usize>,
    decode_started: Instant,
) -> (TranscriptionSource, Vec<String>) {
    let mut diagnostics = vec![
        format!("nativeDecodeRoute={route}"),
        format!("nativeDecodeInput={}", path.display()),
        format!("nativeDecodeOutputSampleRate={}", audio.sample_rate),
        format!("nativeDecodeOutputChannels={}", audio.channels),
        format!(
            "phaseNativePredecodeSeconds={:.6}",
            decode_started.elapsed().as_secs_f64()
        ),
    ];
    if let Some(audio_track) = audio_track {
        diagnostics.push(format!("nativeDecodeAudioTrack={audio_track}"));
    }
    (
        TranscriptionSource::Samples {
            samples: audio.samples,
            sample_rate: audio.sample_rate,
            channels: audio.channels,
            source: audio.source,
        },
        diagnostics,
    )
}

fn native_path_decode_route(path: &Path) -> &'static str {
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"))
    {
        "native-wav-reader"
    } else {
        "audio-io-media-decode"
    }
}

#[cfg(feature = "media-decode")]
fn selected_media_error(path: &Path, audio_track: usize, error: FfmpegError) -> SelectedMediaError {
    match error {
        FfmpegError::InvalidAudioStreamSelection {
            reason,
            available_streams,
            ..
        } => SelectedMediaError::StreamSelection {
            path: path.to_path_buf(),
            audio_track,
            available_streams_summary: available_stream_context(&available_streams),
            reason: selected_media_error_reason(reason),
            available_streams: selected_media_stream_inventory(available_streams),
        },
        error => SelectedMediaError::Workflow(NativeWhisperxError::Transcription(format!(
            "native selected-media decode failed for `{}` before model loading: {error}",
            path.display()
        ))),
    }
}

#[cfg(feature = "media-decode")]
fn selected_media_error_reason(
    reason: AudioStreamSelectionErrorReason,
) -> SelectedMediaErrorReason {
    match reason {
        AudioStreamSelectionErrorReason::NoAudioStreams => SelectedMediaErrorReason::NoAudioStreams,
        AudioStreamSelectionErrorReason::OutOfRange => SelectedMediaErrorReason::OutOfRange,
        AudioStreamSelectionErrorReason::NotAudio => SelectedMediaErrorReason::NotAudio,
    }
}

#[cfg(feature = "media-decode")]
fn selected_media_stream_inventory(
    inventory: MediaStreamInventory,
) -> SelectedMediaStreamInventory {
    SelectedMediaStreamInventory {
        streams: inventory
            .streams
            .into_iter()
            .map(selected_media_stream)
            .collect(),
    }
}

#[cfg(feature = "media-decode")]
fn selected_media_stream(stream: MediaStream) -> SelectedMediaStream {
    SelectedMediaStream {
        index: stream.index,
        media_type: match stream.media_type {
            MediaType::Video => SelectedMediaType::Video,
            MediaType::Audio => SelectedMediaType::Audio,
            MediaType::Subtitle => SelectedMediaType::Subtitle,
            MediaType::Data => SelectedMediaType::Data,
            MediaType::Attachment => SelectedMediaType::Attachment,
            MediaType::Unknown(value) => SelectedMediaType::Unknown(value),
        },
        audio_stream_ordinal: stream.audio_stream_ordinal,
        codec: stream.codec,
        channels: stream.channels,
        sample_rate: stream.sample_rate,
        language: stream.language,
        default_disposition: stream.default_disposition,
    }
}

#[cfg(feature = "media-decode")]
fn available_stream_context(inventory: &MediaStreamInventory) -> String {
    if inventory.streams.is_empty() {
        return "none".to_string();
    }
    inventory
        .streams
        .iter()
        .map(|stream| {
            let audio_track = stream
                .audio_stream_ordinal
                .map(|ordinal| ordinal.to_string())
                .unwrap_or_else(|| "n/a".to_string());
            format!(
                "global-index={} type={:?} audio-track={} codec={} channels={} sample-rate={} language={} default={}",
                stream.index,
                stream.media_type,
                audio_track,
                stream.codec.as_deref().unwrap_or("unknown"),
                stream
                    .channels
                    .map(|channels| channels.to_string())
                    .unwrap_or_else(|| "n/a".to_string()),
                stream
                    .sample_rate
                    .map(|sample_rate| sample_rate.to_string())
                    .unwrap_or_else(|| "n/a".to_string()),
                stream.language.as_deref().unwrap_or("unknown"),
                stream
                    .default_disposition
                    .map(|default| default.to_string())
                    .unwrap_or_else(|| "unknown".to_string()),
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn native_path_decode_error(
    path: &Path,
    route: &'static str,
    error: media_core::DetectError,
) -> NativeWhisperxError {
    let hint = if route == "audio-io-media-decode" {
        "FFmpeg-backed media decode failed before ASR, alignment, diarization, translation, or output writing"
    } else {
        "native WAV decode failed before ASR, alignment, diarization, translation, or output writing"
    };
    NativeWhisperxError::Transcription(format!(
        "native decode failed for `{}` via {route}: {error}; {hint}",
        path.display()
    ))
}
