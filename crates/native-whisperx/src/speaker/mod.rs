//! Speaker correction and draft Speaker Library profile persistence.

use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};
#[cfg(feature = "diarization")]
use std::{collections::BTreeSet, path::Path};

use audio_analysis_speakers::{
    SpeakerAudio, SpeakerEmbedding, SpeakerEmbeddingExtractor, SpectralSpeakerEmbedder,
};
use audio_analysis_transcription::{LoadedAudio, TranscriptionPipelineResponse};
use media_core::TranscriptionContract;

#[cfg(feature = "diarization")]
use crate::config::is_pyannote_diarization_model;
use crate::config::{
    NativeWhisperxConfig, NativeWhisperxError, OutputConfig, SelectedMediaInput,
    SpeakerCorrectionReport, SpeakerCorrectionRequest,
};
use crate::config_mapping::map_input_source;
#[cfg(feature = "diarization")]
use crate::config_mapping::map_input_source_with_selected_media;
use crate::output::write_outputs;

#[cfg(feature = "diarization")]
pub(crate) fn save_draft_speakers_from_response(
    response: &mut TranscriptionPipelineResponse,
    config: &NativeWhisperxConfig,
    selected_media: Option<SelectedMediaInput>,
) -> Result<(), NativeWhisperxError> {
    if config.asr.provider != crate::config::AsrProvider::Native || !config.diarization.enabled {
        return Ok(());
    }
    if config.diarization.disable_speaker_library {
        clear_internal_speaker_embeddings(response, config);
        return Ok(());
    }

    if !config.diarization.save_draft_speakers {
        response
            .diagnostics
            .push("speakerLibraryDraftProfilesSaved=0".to_string());
        clear_internal_speaker_embeddings(response, config);
        return Ok(());
    }

    let Some(diarization) = &response.diarization else {
        response
            .diagnostics
            .push("speakerLibraryDraftProfilesSaved=0".to_string());
        clear_internal_speaker_embeddings(response, config);
        return Ok(());
    };
    let is_pyannote = is_pyannote_diarization_model(&config.diarization.model_id);
    let segments = diarization.segments.clone();
    let pyannote_embeddings = if is_pyannote {
        diarization.speaker_embeddings.clone()
    } else {
        None
    };

    let current_dir = std::env::current_dir()?;
    let resolved =
        crate::resolve_speaker_directory(&config.diarization.speaker_directory, &current_dir)?;
    let mut library = crate::speaker_directory::load_speaker_library_if_present(&resolved.path)?
        .unwrap_or_default();
    let existing_labels = library
        .profiles()
        .map(|profile| profile.id().as_str().to_string())
        .collect::<BTreeSet<_>>();
    let labels = segments
        .iter()
        .filter(|segment| is_transient_speaker_label(&segment.speaker))
        .map(|segment| segment.speaker.clone())
        .collect::<BTreeSet<_>>();
    if labels.is_empty() {
        response
            .diagnostics
            .push("speakerLibraryDraftProfilesSaved=0".to_string());
        clear_internal_speaker_embeddings(response, config);
        return Ok(());
    }

    let draft_model = if is_pyannote {
        pyannote_embeddings
            .as_ref()
            .and_then(|embeddings| embeddings.values().next())
            .map(|embedding| embedding.model().clone())
    } else {
        Some(SpectralSpeakerEmbedder::default().model_info())
    };
    if let (Some(expected), Some(actual)) = (library.embedding_model(), &draft_model) {
        if expected != actual {
            response
                .diagnostics
                .push("speakerLibraryDraftProfilesSkipped=embedding-model-mismatch".to_string());
            response
                .diagnostics
                .push("speakerLibraryDraftProfilesSaved=0".to_string());
            clear_internal_speaker_embeddings(response, config);
            return Ok(());
        }
    }

    if is_pyannote && pyannote_embeddings.is_none() {
        response
            .diagnostics
            .push("speakerLibraryDraftProfilesSkipped=missing-pyannote-embeddings".to_string());
        response
            .diagnostics
            .push("speakerLibraryDraftProfilesSaved=0".to_string());
        clear_internal_speaker_embeddings(response, config);
        return Ok(());
    }

    let audio = if is_pyannote {
        None
    } else {
        Some(
            LoadedAudio::mono_16khz_from_source(&map_input_source_with_selected_media(
                &config.input,
                selected_media,
            ))
            .map_err(|error| NativeWhisperxError::Transcription(error.to_string()))?,
        )
    };
    let mut saved = 0usize;
    let mut missing_embeddings = 0usize;
    for label in labels {
        if existing_labels.contains(&label) {
            continue;
        }
        let ranges = segments
            .iter()
            .filter(|segment| segment.speaker == label)
            .map(|segment| crate::SpeakerCorrectionRange {
                start_seconds: segment.start_seconds as f64,
                end_seconds: segment.end_seconds as f64,
            })
            .collect::<Vec<_>>();
        let embedding = if is_pyannote {
            let Some(embedding) = pyannote_embeddings
                .as_ref()
                .and_then(|embeddings| embeddings.get(&label))
                .cloned()
            else {
                missing_embeddings += 1;
                continue;
            };
            embedding
        } else {
            speaker_embedding_for_ranges(
                audio.as_ref().expect("non-pyannote audio is loaded"),
                &ranges,
            )?
        };
        let draft_id = format!(
            "draft-{}-{}",
            slug_speaker_id(&label),
            current_unix_seconds()
        );
        let draft_label = format!("draft_{}", slug_speaker_id(&label));
        let mut metadata = BTreeMap::new();
        metadata.insert("status".to_string(), "draft".to_string());
        metadata.insert("detectedLabel".to_string(), label);
        metadata.insert(
            "embeddingProvider".to_string(),
            if is_pyannote {
                "pyannote".to_string()
            } else {
                "spectral-baseline".to_string()
            },
        );
        let now = current_unix_seconds_string();
        metadata.insert("createdAt".to_string(), now.clone());
        metadata.insert("updatedAt".to_string(), now);
        let (updated, _) = crate::speaker_directory::upsert_speaker_profile_embedding(
            &library,
            &draft_id,
            &draft_label,
            embedding,
            metadata,
        )?;
        library = updated;
        saved += 1;
    }
    if saved > 0 {
        crate::speaker_directory::save_speaker_library(&resolved.path, &library)?;
    }
    if missing_embeddings > 0 {
        response.diagnostics.push(format!(
            "speakerLibraryDraftProfilesMissingEmbeddings={missing_embeddings}"
        ));
    }
    response
        .diagnostics
        .push(format!("speakerLibraryDraftProfilesSaved={saved}"));
    clear_internal_speaker_embeddings(response, config);
    Ok(())
}

#[cfg(feature = "diarization")]
fn clear_internal_speaker_embeddings(
    response: &mut TranscriptionPipelineResponse,
    config: &NativeWhisperxConfig,
) {
    if config.diarization.return_speaker_embeddings {
        return;
    }
    if let Some(diarization) = response.diarization.as_mut() {
        diarization.speaker_embeddings = None;
    }
}

#[cfg(not(feature = "diarization"))]
pub(crate) fn save_draft_speakers_from_response(
    _response: &mut TranscriptionPipelineResponse,
    _config: &NativeWhisperxConfig,
    _selected_media: Option<SelectedMediaInput>,
) -> Result<(), NativeWhisperxError> {
    Ok(())
}

#[cfg(feature = "diarization")]
fn is_transient_speaker_label(label: &str) -> bool {
    ["speaker_", "SPEAKER_"].iter().any(|prefix| {
        label.strip_prefix(prefix).is_some_and(|suffix| {
            !suffix.is_empty() && suffix.chars().all(|ch| ch.is_ascii_digit())
        })
    })
}

pub fn correct_speaker(
    request: SpeakerCorrectionRequest,
) -> Result<SpeakerCorrectionReport, NativeWhisperxError> {
    let current_dir = std::env::current_dir()?;
    let resolved = crate::resolve_speaker_directory(&request.speaker_directory, &current_dir)?;
    let ranges =
        speaker_correction_ranges(&request.transcript, &request.from_speaker, &request.ranges)?;
    let audio = LoadedAudio::mono_16khz_from_source(&map_input_source(&request.audio))
        .map_err(|error| NativeWhisperxError::Transcription(error.to_string()))?;
    let embedding = speaker_embedding_for_ranges(&audio, &ranges)?;
    let library = crate::speaker_directory::load_speaker_library_if_present(&resolved.path)?
        .unwrap_or_default();
    let profile_id = request
        .speaker_id
        .clone()
        .unwrap_or_else(|| slug_speaker_id(&request.to_label));
    let mut metadata = BTreeMap::new();
    metadata.insert("status".to_string(), "confirmed".to_string());
    metadata.insert("correctedFrom".to_string(), request.from_speaker.clone());
    metadata.insert("updatedAt".to_string(), current_unix_seconds_string());
    let (library, updated_existing_profile) =
        crate::speaker_directory::upsert_speaker_profile_embedding(
            &library,
            &profile_id,
            &request.to_label,
            embedding,
            metadata,
        )?;
    crate::speaker_directory::save_speaker_library(&resolved.path, &library)?;

    let mut transcript = request.transcript;
    replace_speaker_labels(
        &mut transcript,
        &request.from_speaker,
        &request.to_label,
        &request.ranges,
    )?;
    let response = speaker_correction_response(transcript.clone());
    let output_files = write_outputs(&response, &request.output)?
        .into_iter()
        .map(|file| file.path)
        .collect();

    Ok(SpeakerCorrectionReport {
        transcript,
        speaker_directory_path: resolved.path,
        profile_id,
        label: request.to_label,
        corrected_from: request.from_speaker,
        enrolled_seconds: ranges
            .iter()
            .map(|range| range.end_seconds - range.start_seconds)
            .sum(),
        updated_existing_profile,
        output_files,
    })
}

fn speaker_correction_response(transcript: TranscriptionContract) -> TranscriptionPipelineResponse {
    TranscriptionPipelineResponse {
        accepted: true,
        operation: "audio.transcription.correctSpeakers".to_string(),
        provider: "native-whisperx".to_string(),
        model_id: "speaker-correction".to_string(),
        transcript,
        vad_segments: Vec::new(),
        alignment: None,
        diarization: None,
        artifacts: Vec::new(),
        diagnostics: Vec::new(),
    }
}

fn speaker_correction_ranges(
    transcript: &TranscriptionContract,
    from_speaker: &str,
    filters: &[crate::SpeakerCorrectionRange],
) -> Result<Vec<crate::SpeakerCorrectionRange>, NativeWhisperxError> {
    let mut ranges = Vec::new();
    for filter in filters {
        validate_speaker_correction_range(*filter)?;
    }
    for segment in &transcript.segments {
        if segment.speaker.as_deref() != Some(from_speaker) {
            continue;
        }
        let Some((start_seconds, end_seconds)) = segment.start_seconds().zip(segment.end_seconds())
        else {
            continue;
        };
        let segment_range = crate::SpeakerCorrectionRange {
            start_seconds,
            end_seconds,
        };
        validate_speaker_correction_range(segment_range)?;
        if filters.is_empty()
            || filters
                .iter()
                .any(|filter| filter.overlaps(start_seconds, end_seconds))
        {
            ranges.push(segment_range);
        }
    }
    if ranges.is_empty() {
        return Err(NativeWhisperxError::InvalidConfig(format!(
            "speaker correction found no timed transcript segments for speaker `{from_speaker}`"
        )));
    }
    Ok(ranges)
}

fn validate_speaker_correction_range(
    range: crate::SpeakerCorrectionRange,
) -> Result<(), NativeWhisperxError> {
    if !range.start_seconds.is_finite()
        || !range.end_seconds.is_finite()
        || range.start_seconds < 0.0
        || range.end_seconds <= range.start_seconds
    {
        return Err(NativeWhisperxError::InvalidConfig(
            "speaker correction ranges must be finite, non-negative, and have positive duration"
                .to_string(),
        ));
    }
    Ok(())
}

fn speaker_embedding_for_ranges(
    audio: &LoadedAudio,
    ranges: &[crate::SpeakerCorrectionRange],
) -> Result<SpeakerEmbedding, NativeWhisperxError> {
    let mut samples = Vec::new();
    for range in ranges {
        validate_speaker_correction_range(*range)?;
        let start = ((range.start_seconds * audio.sample_rate as f64).floor() as usize)
            .min(audio.samples.len());
        let end = ((range.end_seconds * audio.sample_rate as f64).ceil() as usize)
            .min(audio.samples.len());
        if end > start {
            samples.extend_from_slice(&audio.samples[start..end]);
        }
    }
    if samples.is_empty() {
        return Err(NativeWhisperxError::InvalidConfig(
            "speaker correction did not select any audio samples".to_string(),
        ));
    }
    let speaker_audio = SpeakerAudio::mono(&samples, audio.sample_rate).map_err(|error| {
        NativeWhisperxError::Transcription(format!("speaker correction audio invalid: {error}"))
    })?;
    let mut embedder = SpectralSpeakerEmbedder::default();
    embedder
        .embed_speaker(&speaker_audio)
        .map_err(|error| NativeWhisperxError::Transcription(error.to_string()))
}

fn replace_speaker_labels(
    transcript: &mut TranscriptionContract,
    from_speaker: &str,
    to_label: &str,
    filters: &[crate::SpeakerCorrectionRange],
) -> Result<(), NativeWhisperxError> {
    for segment in &mut transcript.segments {
        if segment.speaker.as_deref() != Some(from_speaker) {
            continue;
        }
        let selected = if filters.is_empty() {
            true
        } else {
            segment
                .start_seconds()
                .zip(segment.end_seconds())
                .is_some_and(|(start, end)| {
                    filters.iter().any(|filter| filter.overlaps(start, end))
                })
        };
        if !selected {
            continue;
        }
        let confidence = segment.confidence();
        let mut replacement =
            media_core::TranscriptSegmentContract::new(segment.index, segment.text.clone())
                .with_time_range(segment.start_seconds(), segment.end_seconds())
                .and_then(|segment| segment.with_confidence(confidence))
                .map_err(|error| NativeWhisperxError::Transcription(error.to_string()))?;
        replacement.language = segment.language.clone();
        replacement.speaker = Some(to_label.to_string());
        replacement.is_final = segment.is_final;
        replacement.attributes = segment.attributes.clone();
        for original in segment.words() {
            let mut word = original.clone();
            if word.speaker.as_deref() == Some(from_speaker) {
                word.speaker = Some(to_label.to_string());
            }
            replacement
                .push_word(word)
                .map_err(|error| NativeWhisperxError::Transcription(error.to_string()))?;
        }
        for character in segment.chars() {
            replacement
                .push_char(character.clone())
                .map_err(|error| NativeWhisperxError::Transcription(error.to_string()))?;
        }
        *segment = replacement;
    }
    Ok(())
}

fn slug_speaker_id(value: &str) -> String {
    let slug = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if slug.is_empty() {
        "speaker".to_string()
    } else {
        slug
    }
}

fn current_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

fn current_unix_seconds_string() -> String {
    current_unix_seconds().to_string()
}

#[cfg(feature = "diarization")]
#[allow(dead_code)]
pub(crate) fn read_whisperx_directory_state_for_ui(
    path: &Path,
) -> Result<crate::SpeakerDirectoryState, NativeWhisperxError> {
    let resolved = crate::speaker_directory::read_speaker_directory_state(
        &crate::speaker_directory::ResolvedSpeakerDirectory {
            path: path.to_path_buf(),
            scope: crate::speaker_directory::ResolvedSpeakerDirectoryScope::Local,
        },
    )?;
    Ok(resolved)
}

#[cfg(feature = "diarization")]
#[allow(dead_code)]
pub(crate) fn ensure_output_format_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

impl From<&NativeWhisperxConfig> for OutputConfig {
    fn from(_value: &NativeWhisperxConfig) -> Self {
        OutputConfig::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "diarization")]
    use crate::config::{
        AlignmentConfig, AsrConfig, DiarizationConfig, TranslationConfig, VadConfig,
    };
    use crate::config::{InputSource, OutputFormat};
    use crate::speaker_directory::{
        speaker_library_path, SpeakerCorrectionRange, SpeakerDirectoryScope,
        SpeakerDirectorySelection,
    };
    use crate::test_support::sine_into;
    #[cfg(all(feature = "diarization", feature = "media-decode"))]
    use crate::test_support::{
        assert_selected_media_test_runtime, write_two_spoken_audio_track_media,
    };
    #[cfg(feature = "diarization")]
    use crate::test_support::{other_model_library, timed_transcript, two_speaker_loaded_audio};
    #[cfg(all(feature = "diarization", feature = "media-decode"))]
    use audio_analysis_speakers::SpeakerLibrary;
    #[cfg(feature = "diarization")]
    use audio_analysis_transcription::SpeakerDiarizationResponse;
    use std::fs;

    #[cfg(feature = "diarization")]
    #[test]
    fn drafts_are_skipped_for_a_library_from_another_embedding_model(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let audio = two_speaker_loaded_audio();
        let library_path = speaker_library_path(temp.path());
        other_model_library()?.save(&library_path)?;
        let before = fs::read(&library_path)?;

        let response = save_drafts(
            InputSource::Samples {
                samples: audio.samples,
                sample_rate: audio.sample_rate,
                channels: 1,
                source: None,
            },
            None,
            temp.path(),
        )?;

        assert!(response
            .diagnostics
            .contains(&"speakerLibraryDraftProfilesSkipped=embedding-model-mismatch".to_string()));
        assert_eq!(fs::read(&library_path)?, before);
        Ok(())
    }

    #[cfg(all(feature = "diarization", feature = "media-decode"))]
    #[test]
    fn drafts_are_enrolled_from_the_selected_audio_track(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        assert_selected_media_test_runtime();
        let temp = tempfile::tempdir()?;
        let input = temp.path().join("two-spoken-audio-tracks.mkv");
        write_two_spoken_audio_track_media(&input)?;

        for track in [0, 1] {
            let directory = temp.path().join(format!("speakers-{track}"));
            save_drafts(
                InputSource::Path {
                    path: input.clone(),
                },
                Some(SelectedMediaInput::new(track)),
                &directory,
            )?;
            let library = SpeakerLibrary::from_json_str(&fs::read_to_string(
                speaker_library_path(&directory),
            )?)?;
            let enrolled = library.profiles().next().expect("draft").embeddings()[0].clone();

            let audio = LoadedAudio::mono_16khz_from_source(
                &audio_analysis_transcription::TranscriptionSource::Media {
                    path: input.clone(),
                    audio_stream: track,
                },
            )?;
            let expected = audio_analysis_speakers::SpeakerEmbeddingExtractor::embed_speaker(
                &mut SpectralSpeakerEmbedder::default(),
                &SpeakerAudio::mono(&audio.samples[3_200..8_000], audio.sample_rate)?,
            )?;
            assert_eq!(enrolled, expected, "track {track}");
        }
        Ok(())
    }

    /// Saves the draft for one anonymous speaker heard from 0.2 to 0.5 s.
    #[cfg(feature = "diarization")]
    fn save_drafts(
        input: InputSource,
        selected_media: Option<SelectedMediaInput>,
        speaker_directory: &Path,
    ) -> std::result::Result<
        audio_analysis_transcription::TranscriptionPipelineResponse,
        Box<dyn std::error::Error>,
    > {
        let mut response = serde_json::from_value(serde_json::json!({
            "accepted": true,
            "operation": "transcribe",
            "provider": "native",
            "modelId": "fixture",
            "transcript": timed_transcript(vec![("hello", 0.2, 0.5)])?,
            "vadSegments": [],
            "alignment": null,
            "diarization": null,
            "artifacts": [],
            "diagnostics": []
        }))
        .map(
            |mut response: audio_analysis_transcription::TranscriptionPipelineResponse| {
                response.diarization = Some(SpeakerDiarizationResponse {
                    accepted: true,
                    operation: "audio.speakers.diarize".to_string(),
                    model_id: "native-spectral-speaker-baseline".to_string(),
                    runtime: audio_analysis_speakers::AudioRuntime::Heuristic,
                    segments: vec![audio_analysis_speakers::SpeakerSegmentPrediction {
                        speaker: "speaker_0".to_string(),
                        start_seconds: 0.2,
                        end_seconds: 0.5,
                        score: Some(1.0),
                    }],
                    speaker_embeddings: None,
                    diagnostics: Vec::new(),
                });
                response
            },
        )?;
        crate::save_draft_speakers_from_response(
            &mut response,
            &NativeWhisperxConfig {
                input,
                asr: AsrConfig::default(),
                translation: TranslationConfig::default(),
                vad: VadConfig::default(),
                alignment: AlignmentConfig::default(),
                diarization: DiarizationConfig {
                    enabled: true,
                    model_id: "native-spectral-speaker-baseline".to_string(),
                    save_draft_speakers: true,
                    speaker_directory: SpeakerDirectorySelection {
                        explicit_path: Some(speaker_directory.to_path_buf()),
                        ..SpeakerDirectorySelection::default()
                    },
                    ..DiarizationConfig::default()
                },
                output: OutputConfig::default(),
            },
            selected_media,
        )?;
        Ok(response)
    }

    #[test]
    fn correct_speaker_persists_confirmed_profile_and_writes_corrected_output() {
        let temp = tempfile::tempdir().expect("tempdir");
        let speaker_directory = temp.path().join("speakers");
        let output_dir = temp.path().join("out");

        let report = correct_speaker(SpeakerCorrectionRequest {
            transcript: correction_transcript(),
            audio: InputSource::Samples {
                samples: correction_samples(),
                sample_rate: 16_000,
                channels: 1,
                source: Some("sample.wav".to_string()),
            },
            from_speaker: "speaker_0".to_string(),
            to_label: "Alice".to_string(),
            speaker_id: Some("alice".to_string()),
            ranges: Vec::new(),
            speaker_directory: SpeakerDirectorySelection {
                scope: SpeakerDirectoryScope::Auto,
                explicit_path: Some(speaker_directory.clone()),
            },
            output: OutputConfig {
                output_dir: Some(output_dir.clone()),
                basename: Some("sample.corrected".to_string()),
                formats: vec![OutputFormat::Json],
                ..OutputConfig::default()
            },
        })
        .expect("correction should succeed");

        assert_eq!(report.profile_id, "alice");
        assert_eq!(report.label, "Alice");
        assert_eq!(report.corrected_from, "speaker_0");
        assert!(!report.updated_existing_profile);
        assert!(report.enrolled_seconds > 0.9);
        assert_eq!(
            report.transcript.segments[0].speaker.as_deref(),
            Some("Alice")
        );
        assert_eq!(
            report.transcript.segments[1].speaker.as_deref(),
            Some("speaker_1")
        );
        assert!(speaker_library_path(&speaker_directory).is_file());
        let library =
            fs::read_to_string(speaker_library_path(&speaker_directory)).expect("library");
        assert!(library.contains(r#""id": "alice""#));
        assert!(library.contains(r#""status": "confirmed""#));
        let corrected = output_dir.join("sample.corrected.json");
        assert!(corrected.is_file());
        assert!(fs::read_to_string(corrected)
            .expect("corrected")
            .contains("Alice"));
    }

    #[test]
    fn correct_speaker_range_limits_relabeling() {
        let temp = tempfile::tempdir().expect("tempdir");
        let speaker_directory = temp.path().join("speakers");
        let mut transcript = correction_transcript();
        transcript.segments[1].speaker = Some("speaker_0".to_string());

        let report = correct_speaker(SpeakerCorrectionRequest {
            transcript,
            audio: InputSource::Samples {
                samples: correction_samples(),
                sample_rate: 16_000,
                channels: 1,
                source: Some("sample.wav".to_string()),
            },
            from_speaker: "speaker_0".to_string(),
            to_label: "Alice".to_string(),
            speaker_id: Some("alice".to_string()),
            ranges: vec![SpeakerCorrectionRange {
                start_seconds: 0.0,
                end_seconds: 1.0,
            }],
            speaker_directory: SpeakerDirectorySelection {
                scope: SpeakerDirectoryScope::Auto,
                explicit_path: Some(speaker_directory),
            },
            output: OutputConfig::default(),
        })
        .expect("correction should succeed");

        assert_eq!(
            report.transcript.segments[0].speaker.as_deref(),
            Some("Alice")
        );
        assert_eq!(
            report.transcript.segments[1].speaker.as_deref(),
            Some("speaker_0")
        );
    }

    #[test]
    fn correct_speaker_rejects_empty_selected_audio() {
        let temp = tempfile::tempdir().expect("tempdir");
        let error = correct_speaker(SpeakerCorrectionRequest {
            transcript: correction_transcript(),
            audio: InputSource::Samples {
                samples: correction_samples(),
                sample_rate: 16_000,
                channels: 1,
                source: Some("sample.wav".to_string()),
            },
            from_speaker: "missing".to_string(),
            to_label: "Alice".to_string(),
            speaker_id: Some("alice".to_string()),
            ranges: Vec::new(),
            speaker_directory: SpeakerDirectorySelection {
                scope: SpeakerDirectoryScope::Auto,
                explicit_path: Some(temp.path().join("speakers")),
            },
            output: OutputConfig::default(),
        })
        .expect_err("missing source speaker should fail");

        assert!(error
            .to_string()
            .contains("found no timed transcript segments"));
    }

    fn correction_transcript() -> TranscriptionContract {
        let mut first = media_core::TranscriptSegmentContract::new(0, "hello")
            .with_time_range(Some(0.0), Some(1.0))
            .expect("valid first segment timing");
        first.speaker = Some("speaker_0".to_string());
        let mut word = media_core::TranscriptWordContract::new("hello")
            .with_time_range(Some(0.1), Some(0.9))
            .expect("valid word timing")
            .with_confidence(Some(0.9))
            .expect("valid word confidence");
        word.speaker = Some("speaker_0".to_string());
        first.push_word(word).expect("word should fit segment");
        let mut second = media_core::TranscriptSegmentContract::new(1, "world")
            .with_time_range(Some(1.0), Some(2.0))
            .expect("valid second segment timing");
        second.speaker = Some("speaker_1".to_string());
        TranscriptionContract::new(vec![first, second])
    }

    fn correction_samples() -> Vec<f32> {
        let sample_rate = 16_000;
        let mut samples = vec![0.0_f32; sample_rate as usize * 2];
        sine_into(
            &mut samples[0..sample_rate as usize],
            sample_rate,
            0.0,
            220.0,
        );
        sine_into(
            &mut samples[sample_rate as usize..sample_rate as usize * 2],
            sample_rate,
            1.0,
            440.0,
        );
        samples
    }
}
