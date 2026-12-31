//! Native diarization provider wiring and Speaker Library runtime loading.

#[cfg(feature = "diarization")]
use std::{collections::BTreeMap, fs, io::ErrorKind, path::PathBuf};

#[cfg(feature = "diarization")]
use audio_analysis_speakers::{
    AudioRuntime, DiarizationSegment, DiarizedSpeaker, EnergyVoiceActivityDetector, SpeakerAudio,
    SpeakerDiarizer, SpeakerEmbedding, SpeakerEmbeddingExtractor, SpeakerEmbeddingModel,
    SpeakerIdentificationOptions, SpeakerLibrary, SpeakerSegmentPrediction,
    SpectralSpeakerEmbedder, SpeechSpan, VadOptions, WindowedSpeakerDiarizer,
};
#[cfg(feature = "diarization")]
use audio_analysis_transcription::{
    DiarizationOptions, LoadedAudio, NativeSpeakerDiarizationProvider,
    NoopTranscriptionPipelineObserver, SpeakerDiarizationResponse, TranscriptDiarizationProvider,
    TranscriptionPipelineObserver,
};

#[cfg(feature = "diarization")]
use crate::config::{AsrProvider, NativeWhisperxConfig, NativeWhisperxError};

#[cfg(feature = "diarization")]
#[derive(Debug, Clone)]
pub(crate) struct RuntimeSpeakerLibrary {
    pub(crate) path: PathBuf,
    pub(crate) profile_count: usize,
    pub(crate) filtered_draft_profiles: usize,
    pub(crate) use_draft_profiles: bool,
    pub(crate) library: SpeakerLibrary,
}

#[cfg(feature = "diarization")]
#[derive(Debug, Clone)]
pub(crate) enum RuntimeSpeakerLibraryStatus {
    NotRequested,
    Disabled,
    ExternalWhisperX,
    Missing(PathBuf),
    Loaded(RuntimeSpeakerLibrary),
}

#[cfg(feature = "diarization")]
impl RuntimeSpeakerLibraryStatus {
    pub(crate) fn is_loaded(&self) -> bool {
        matches!(self, Self::Loaded(_))
    }

    pub(crate) fn library(&self) -> Option<SpeakerLibrary> {
        match self {
            Self::Loaded(library) => Some(library.library.clone()),
            _ => None,
        }
    }

    pub(crate) fn diagnostics(&self) -> Vec<String> {
        match self {
            Self::NotRequested => Vec::new(),
            Self::Disabled => vec!["speakerLibraryStatus=disabled".to_string()],
            Self::ExternalWhisperX => {
                vec!["speakerLibraryStatus=ignored-external-whisperx".to_string()]
            }
            Self::Missing(path) => vec![
                "speakerLibraryStatus=missing".to_string(),
                format!("speakerLibraryPath={}", path.display()),
            ],
            Self::Loaded(library) => vec![
                "speakerLibraryStatus=loaded".to_string(),
                format!("speakerLibraryPath={}", library.path.display()),
                format!("speakerLibraryProfiles={}", library.profile_count),
                format!(
                    "speakerLibraryDraftProfilesUsed={}",
                    library.use_draft_profiles
                ),
                format!(
                    "speakerLibraryDraftProfilesFiltered={}",
                    library.filtered_draft_profiles
                ),
            ],
        }
    }
}

#[cfg(feature = "diarization")]
pub(crate) fn runtime_speaker_library_status(
    config: &NativeWhisperxConfig,
) -> Result<RuntimeSpeakerLibraryStatus, NativeWhisperxError> {
    if !config.diarization.enabled {
        return Ok(RuntimeSpeakerLibraryStatus::NotRequested);
    }
    if config.asr.provider != AsrProvider::Native {
        return Ok(RuntimeSpeakerLibraryStatus::ExternalWhisperX);
    }
    if config.diarization.disable_speaker_library {
        return Ok(RuntimeSpeakerLibraryStatus::Disabled);
    }

    let resolved = crate::speaker_directory::resolve_active_speaker_directory(
        &config.diarization.speaker_directory,
    )?;
    let path = crate::speaker_directory::speaker_library_path(&resolved.path);
    match fs::read_to_string(&path) {
        Ok(json) => {
            let library = SpeakerLibrary::from_json_str(&json).map_err(|error| {
                NativeWhisperxError::InvalidConfig(format!(
                    "Speaker Library `{}` is malformed or incompatible: {error}",
                    path.display()
                ))
            })?;
            let (library, filtered_draft_profiles) =
                crate::speaker_directory::filter_speaker_library_drafts(
                    &library,
                    config.diarization.use_draft_speakers,
                )?;
            Ok(RuntimeSpeakerLibraryStatus::Loaded(RuntimeSpeakerLibrary {
                path,
                profile_count: library.len(),
                filtered_draft_profiles,
                use_draft_profiles: config.diarization.use_draft_speakers,
                library,
            }))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            Ok(RuntimeSpeakerLibraryStatus::Missing(path))
        }
        Err(error) => Err(error.into()),
    }
}

#[cfg(feature = "diarization")]
#[derive(Debug, Clone)]
pub(crate) struct ConfiguredNativeDiarizationProvider {
    pub(crate) speaker_library: RuntimeSpeakerLibraryStatus,
    /// Whether the run saves Draft Speaker Profiles, which are learned from
    /// an embedding of every speaker the Speaker Library did not name.
    pub(crate) embeds_anonymous_speakers: bool,
}

#[cfg(feature = "diarization")]
pub(crate) fn native_diarization_provider(
    config: &NativeWhisperxConfig,
) -> Result<ConfiguredNativeDiarizationProvider, NativeWhisperxError> {
    Ok(ConfiguredNativeDiarizationProvider {
        speaker_library: runtime_speaker_library_status(config)?,
        embeds_anonymous_speakers: crate::speaker::saves_draft_speakers(config),
    })
}

#[cfg(feature = "diarization")]
impl TranscriptDiarizationProvider for ConfiguredNativeDiarizationProvider {
    fn provider_id(&self) -> &str {
        "native-speaker-diarization"
    }

    fn diarize(
        &mut self,
        audio: LoadedAudio,
        transcript: &media_core::TranscriptionContract,
        options: &DiarizationOptions,
    ) -> media_core::Result<SpeakerDiarizationResponse> {
        let mut observer = NoopTranscriptionPipelineObserver;
        self.diarize_with_observer(audio, transcript, options, &mut observer)
    }

    fn diarize_with_observer(
        &mut self,
        audio: LoadedAudio,
        transcript: &media_core::TranscriptionContract,
        options: &DiarizationOptions,
        observer: &mut dyn TranscriptionPipelineObserver,
    ) -> media_core::Result<SpeakerDiarizationResponse> {
        let mut response = if options.is_pyannote_model() {
            // Pyannote already computes global speaker embeddings for VBx clustering. Keep
            // them in the internal response so the same representation can be reused for
            // cross-recording identity and draft enrollment instead of re-embedding audio
            // with an unrelated model.
            let mut execution_options = options.clone();
            execution_options.return_speaker_embeddings = true;
            let mut provider = NativeSpeakerDiarizationProvider;
            let mut response =
                provider.diarize_with_observer(audio, transcript, &execution_options, observer)?;
            if let Some(library) = self.speaker_library.library() {
                identify_pyannote_speakers(&mut response, &library)?;
            }
            response
        } else if !self.speaker_library.is_loaded() && !self.embeds_anonymous_speakers {
            NativeSpeakerDiarizationProvider
                .diarize_with_observer(audio, transcript, options, observer)?
        } else if options.speaker_embedding_model_bundle.is_some() {
            let embedder = audio_analysis_speakers::OnnxSpeakerEmbedder::from_config(
                options.onnx_speaker_embedding_config()?,
            )?;
            self.diarize_with_embedder(
                embedder,
                WindowEmbeddings::Onnx,
                audio,
                transcript,
                options,
                observer,
            )?
        } else {
            self.diarize_with_embedder(
                SpectralSpeakerEmbedder::default(),
                WindowEmbeddings::SpectralBaseline,
                audio,
                transcript,
                options,
                observer,
            )?
        };
        response
            .diagnostics
            .extend(self.speaker_library.diagnostics());
        Ok(response)
    }
}

#[cfg(feature = "diarization")]
impl ConfiguredNativeDiarizationProvider {
    /// Diarizes by clustering embeddings of `embedder` and names the speakers
    /// that the Speaker Library knows. For every other speaker the response
    /// holds an embedding from `embedder` when the run saves drafts, so that
    /// a draft is of the model that diarized and the next run can recognize
    /// it.
    fn diarize_with_embedder<E: SpeakerEmbeddingExtractor>(
        &self,
        mut embedder: E,
        kind: WindowEmbeddings,
        audio: LoadedAudio,
        transcript: &media_core::TranscriptionContract,
        options: &DiarizationOptions,
        observer: &mut dyn TranscriptionPipelineObserver,
    ) -> media_core::Result<SpeakerDiarizationResponse> {
        let library = self.speaker_library.library();
        let model = embedder.model_info();
        let other_model = library
            .as_ref()
            .and_then(SpeakerLibrary::embedding_model)
            .filter(|library_model| **library_model != model)
            .cloned();
        let (mut response, audio) = match library.filter(|_| other_model.is_none()) {
            Some(library) => {
                validate_loaded_audio_for_diarization(&audio)?;
                let (response, used) = diarize_with_speaker_library(
                    embedder, kind, &audio, transcript, options, library,
                )?;
                embedder = used;
                (response, self.embeds_anonymous_speakers.then_some(audio))
            }
            None => {
                // The upstream provider takes the audio and builds its own
                // embedder of the same model.
                let kept = self.embeds_anonymous_speakers.then(|| audio.clone());
                let response = NativeSpeakerDiarizationProvider
                    .diarize_with_observer(audio, transcript, options, observer)?;
                (response, kept)
            }
        };
        if let Some(library_model) = other_model {
            response
                .diagnostics
                .extend(other_model_diagnostics(&library_model, &model));
        }
        if let Some(audio) = audio {
            embed_anonymous_speakers(&mut embedder, &audio, &mut response);
        }
        Ok(response)
    }
}

/// Says that the Speaker Library named nobody because it holds another model,
/// which models those are and what to do.
#[cfg(feature = "diarization")]
fn other_model_diagnostics(
    library_model: &SpeakerEmbeddingModel,
    run_model: &SpeakerEmbeddingModel,
) -> [String; 2] {
    [
        "speakerLibraryIdentification=skipped-embedding-model-mismatch".to_string(),
        format!(
            "speakerLibraryEmbeddingModelMismatch={}",
            crate::speaker::other_model_message(library_model, run_model)
        ),
    ]
}

/// Adds one embedding per speaker the Speaker Library did not name, from the
/// audio of that speaker's segments. A speaker whose audio cannot be embedded
/// stays without one: the transcript does not depend on a draft.
#[cfg(feature = "diarization")]
fn embed_anonymous_speakers(
    embedder: &mut impl SpeakerEmbeddingExtractor,
    audio: &LoadedAudio,
    response: &mut SpeakerDiarizationResponse,
) {
    let mut ranges = BTreeMap::<String, Vec<crate::SpeakerCorrectionRange>>::new();
    for segment in &response.segments {
        if crate::speaker::is_transient_speaker_label(&segment.speaker) {
            ranges.entry(segment.speaker.clone()).or_default().push(
                crate::SpeakerCorrectionRange {
                    start_seconds: f64::from(segment.start_seconds),
                    end_seconds: f64::from(segment.end_seconds),
                },
            );
        }
    }
    let mut embeddings = BTreeMap::new();
    for (speaker, ranges) in ranges {
        match crate::speaker::enroll_speaker(embedder, audio, &ranges) {
            Ok(Some(enrollment)) => {
                embeddings.insert(speaker, enrollment.embedding);
            }
            Ok(None) => {}
            Err(error) => response.diagnostics.push(format!(
                "speakerLibraryDraftEmbeddingFailed={speaker}: {error}"
            )),
        }
    }
    response.speaker_embeddings = Some(embeddings);
}

#[cfg(feature = "diarization")]
fn identify_pyannote_speakers(
    response: &mut SpeakerDiarizationResponse,
    library: &SpeakerLibrary,
) -> media_core::Result<()> {
    let Some(embeddings) = response.speaker_embeddings.as_ref() else {
        response
            .diagnostics
            .push("speakerLibraryIdentification=skipped-no-speaker-embeddings".to_string());
        return Ok(());
    };
    if embeddings.is_empty() || library.is_empty() {
        response
            .diagnostics
            .push("speakerLibraryIdentification=skipped-empty".to_string());
        return Ok(());
    }

    let Some(library_model) = library.embedding_model() else {
        response
            .diagnostics
            .push("speakerLibraryIdentification=skipped-empty".to_string());
        return Ok(());
    };
    if let Some(run_model) = embeddings
        .values()
        .map(SpeakerEmbedding::model)
        .find(|model| *model != library_model)
    {
        let diagnostics = other_model_diagnostics(library_model, run_model);
        response.diagnostics.extend(diagnostics);
        return Ok(());
    }

    let identification_options = SpeakerIdentificationOptions {
        min_margin: None,
        ..SpeakerIdentificationOptions::default()
    };
    let mut assignments = BTreeMap::<String, (String, f32)>::new();
    for (speaker, embedding) in embeddings {
        let result = library.identify(embedding, &identification_options)?;
        if let Some(best) = result.best_match {
            assignments.insert(
                speaker.clone(),
                (best.speaker_id.as_str().to_string(), best.score),
            );
        }
    }

    for segment in &mut response.segments {
        if let Some((speaker_id, _)) = assignments.get(&segment.speaker) {
            segment.speaker = speaker_id.clone();
        }
    }

    // Keep returned embedding keys aligned with the emitted speaker labels. If two
    // pyannote clusters resolve to the same persistent identity, retain the embedding
    // with the stronger accepted identity score as the representative signature.
    if let Some(original_embeddings) = response.speaker_embeddings.take() {
        let mut remapped = BTreeMap::<String, (f32, SpeakerEmbedding)>::new();
        for (speaker, embedding) in original_embeddings {
            let (target, score) = assignments
                .get(&speaker)
                .cloned()
                .unwrap_or((speaker, f32::NEG_INFINITY));
            match remapped.get_mut(&target) {
                Some((existing_score, existing_embedding)) if score > *existing_score => {
                    *existing_score = score;
                    *existing_embedding = embedding;
                }
                Some(_) => {}
                None => {
                    remapped.insert(target, (score, embedding));
                }
            }
        }
        response.speaker_embeddings = Some(
            remapped
                .into_iter()
                .map(|(speaker, (_, embedding))| (speaker, embedding))
                .collect(),
        );
    }

    response
        .diagnostics
        .push("speakerLibraryIdentification=pyannote-embeddings".to_string());
    response.diagnostics.push(format!(
        "speakerLibraryIdentifiedClusters={}",
        assignments.len()
    ));
    Ok(())
}

/// The kind of model whose window embeddings are clustered. Each kind gets
/// the settings the upstream provider uses for it without a library.
#[cfg(feature = "diarization")]
#[derive(Debug, Clone, Copy)]
enum WindowEmbeddings {
    SpectralBaseline,
    Onnx,
}

#[cfg(feature = "diarization")]
impl WindowEmbeddings {
    fn runtime(self) -> AudioRuntime {
        match self {
            Self::SpectralBaseline => AudioRuntime::Heuristic,
            Self::Onnx => AudioRuntime::Onnx,
        }
    }

    fn settings<E, V>(
        self,
        diarizer: WindowedSpeakerDiarizer<E, V>,
    ) -> media_core::Result<WindowedSpeakerDiarizer<E, V>> {
        match self {
            Self::SpectralBaseline => diarizer
                .cluster_threshold(0.95)?
                .min_speaker_evidence_seconds(0.0),
            Self::Onnx => Ok(diarizer),
        }
    }
}

/// Returns the embedder with the response, for the embeddings of the speakers
/// that `library` did not name.
#[cfg(feature = "diarization")]
fn diarize_with_speaker_library<E: SpeakerEmbeddingExtractor>(
    embedder: E,
    kind: WindowEmbeddings,
    audio: &LoadedAudio,
    transcript: &media_core::TranscriptionContract,
    options: &DiarizationOptions,
    library: SpeakerLibrary,
) -> media_core::Result<(SpeakerDiarizationResponse, E)> {
    let speaker_audio = SpeakerAudio::mono(&audio.samples, audio.sample_rate)?;
    let spans = speech_spans_from_transcript_for_diarization(transcript, audio.duration_seconds())?;
    let (result, embedder) = if spans.is_empty() {
        let vad = EnergyVoiceActivityDetector;
        let mut diarizer = kind
            .settings(runtime_library_diarizer(embedder, vad, library))?
            .speaker_bounds(options.min_speakers, options.max_speakers)?;
        let result = SpeakerDiarizer::diarize(&mut diarizer, &speaker_audio)?;
        (result, diarizer.extractor)
    } else {
        let vad = TranscriptSpeechSpanVad { spans };
        let mut diarizer = kind
            .settings(runtime_library_diarizer(embedder, vad, library))?
            .speaker_bounds(options.min_speakers, options.max_speakers)?;
        let result = SpeakerDiarizer::diarize(&mut diarizer, &speaker_audio)?;
        (result, diarizer.extractor)
    };

    Ok((
        SpeakerDiarizationResponse {
            accepted: true,
            operation: "audio.speakers.diarize".to_string(),
            model_id: options.model_id.clone(),
            runtime: kind.runtime(),
            segments: stable_speaker_predictions_from_diarization(result.segments)?,
            speaker_embeddings: None,
            diagnostics: Vec::new(),
        },
        embedder,
    ))
}

#[cfg(feature = "diarization")]
fn runtime_library_diarizer<E, V>(
    embedder: E,
    vad: V,
    library: SpeakerLibrary,
) -> WindowedSpeakerDiarizer<E, V> {
    let identification_options = SpeakerIdentificationOptions {
        min_margin: None,
        ..SpeakerIdentificationOptions::default()
    };
    let mut diarizer = WindowedSpeakerDiarizer::new(embedder, vad).library(library);
    diarizer.identification_options = identification_options;
    diarizer
}

#[cfg(feature = "diarization")]
fn validate_loaded_audio_for_diarization(audio: &LoadedAudio) -> media_core::Result<()> {
    if audio.sample_rate == 0 || audio.channels == 0 {
        return Err(media_core::DetectError::InvalidAudioFormat {
            sample_rate: audio.sample_rate,
            channels: audio.channels,
        });
    }
    if audio.samples.is_empty() {
        return Err(media_core::DetectError::InvalidArgument(
            "diarization audio samples must not be empty".to_string(),
        ));
    }
    if audio.samples.iter().any(|sample| !sample.is_finite()) {
        return Err(media_core::DetectError::InvalidArgument(
            "diarization audio samples must be finite".to_string(),
        ));
    }
    Ok(())
}

#[cfg(feature = "diarization")]
fn speech_spans_from_transcript_for_diarization(
    transcript: &media_core::TranscriptionContract,
    audio_duration_seconds: f64,
) -> media_core::Result<Vec<SpeechSpan>> {
    const AUDIO_DURATION_EPSILON: f64 = 1e-6;

    let has_timed_words = transcript.segments.iter().any(|segment| {
        segment.words().iter().any(|word| {
            !word.text.trim().is_empty()
                && word.start_seconds().is_some()
                && word.end_seconds().is_some()
        })
    });

    let mut spans = Vec::new();
    if has_timed_words {
        for segment in &transcript.segments {
            for word in segment.words() {
                if word.text.trim().is_empty() {
                    continue;
                }
                let Some((start, end)) = word.start_seconds().zip(word.end_seconds()) else {
                    continue;
                };
                if end > audio_duration_seconds + AUDIO_DURATION_EPSILON {
                    return Err(media_core::DetectError::InvalidArgument(format!(
                        "diarization word end {:.6} exceeds audio duration {:.6}",
                        end, audio_duration_seconds
                    )));
                }
                spans.push(SpeechSpan::new(start, end, 1.0)?);
            }
        }
        return Ok(merge_adjacent_spans(spans));
    }

    for segment in &transcript.segments {
        if segment.text.trim().is_empty() {
            continue;
        }
        let Some((start, end)) = segment.start_seconds().zip(segment.end_seconds()) else {
            continue;
        };
        if end > audio_duration_seconds + AUDIO_DURATION_EPSILON {
            return Err(media_core::DetectError::InvalidArgument(format!(
                "diarization segment end {:.6} exceeds audio duration {:.6}",
                end, audio_duration_seconds
            )));
        }
        spans.push(SpeechSpan::new(start, end, 1.0)?);
    }
    Ok(merge_adjacent_spans(spans))
}

/// Joins consecutive words into stretches of speech. A single word is often too
/// short to identify a speaker, and clustering time grows with the cube of the
/// number of spans.
#[cfg(feature = "diarization")]
fn merge_adjacent_spans(mut spans: Vec<SpeechSpan>) -> Vec<SpeechSpan> {
    let merge_gap_seconds = VadOptions::default().merge_gap_seconds;
    spans.sort_by(|left, right| left.start_seconds.total_cmp(&right.start_seconds));
    let mut merged: Vec<SpeechSpan> = Vec::new();
    for span in spans {
        match merged.last_mut() {
            Some(last) if span.start_seconds - last.end_seconds <= merge_gap_seconds => {
                last.end_seconds = last.end_seconds.max(span.end_seconds);
            }
            _ => merged.push(span),
        }
    }
    merged
}

#[cfg(feature = "diarization")]
fn stable_speaker_predictions_from_diarization(
    segments: Vec<DiarizationSegment>,
) -> media_core::Result<Vec<SpeakerSegmentPrediction>> {
    let mut unknown_labels: Vec<(String, String)> = Vec::new();
    let mut predictions = Vec::new();
    for segment in segments {
        let speaker = match segment.speaker {
            DiarizedSpeaker::Known(id) => id.as_str().to_string(),
            // Too short to embed: no speaker evidence, so no prediction.
            DiarizedSpeaker::Unresolved => continue,
            DiarizedSpeaker::Unknown(label) => {
                if let Some((_, stable)) = unknown_labels
                    .iter()
                    .find(|(existing, _)| existing == &label)
                {
                    stable.clone()
                } else {
                    let stable = format!("speaker_{}", unknown_labels.len());
                    unknown_labels.push((label.clone(), stable.clone()));
                    stable
                }
            }
        };
        predictions.push(SpeakerSegmentPrediction {
            speaker,
            start_seconds: segment.start_seconds as f32,
            end_seconds: segment.end_seconds as f32,
            score: Some(segment.score),
        });
    }
    Ok(predictions)
}

#[cfg(feature = "diarization")]
pub(crate) struct TranscriptSpeechSpanVad {
    spans: Vec<SpeechSpan>,
}

#[cfg(feature = "diarization")]
impl audio_analysis_speakers::VoiceActivityDetector for TranscriptSpeechSpanVad {
    fn provider_id(&self) -> &str {
        "transcript-speech-spans"
    }

    fn detect_speech(
        &mut self,
        _audio: &audio_analysis_speakers::SpeakerAudio<'_>,
        _options: &audio_analysis_speakers::VadOptions,
    ) -> media_core::Result<audio_analysis_speakers::VadResponse> {
        Ok(audio_analysis_speakers::VadResponse {
            segments: self.spans.clone(),
            diagnostics: Vec::new(),
        })
    }
}

#[cfg(all(test, feature = "diarization"))]
mod tests {
    use super::*;
    #[cfg(feature = "diarization")]
    use crate::config::{
        AlignmentConfig, AsrConfig, DiarizationConfig, InputSource, OutputConfig,
        TranslationConfig, VadConfig,
    };
    #[cfg(all(feature = "diarization", feature = "whisperx-compat"))]
    use crate::config_mapping::build_transcription_request;
    #[cfg(feature = "diarization")]
    use crate::speaker_directory::{SpeakerDirectoryScope, SpeakerDirectorySelection};
    #[cfg(feature = "diarization")]
    use crate::test_support::{
        other_model_library, sine_into, timed_transcript, two_speaker_loaded_audio,
    };
    use audio_analysis_speakers::{
        SpeakerEmbeddingModel, SpeakerEmbeddingModelFamily, SpeakerId, SpeakerLabel, SpeakerProfile,
    };
    #[cfg(feature = "diarization")]
    use audio_analysis_transcription::SpeakerDiarizationOptions;
    #[cfg(all(feature = "diarization", feature = "whisperx-compat"))]
    use audio_analysis_transcription::TranscriptionProviderSelection;

    fn model(name: &str) -> SpeakerEmbeddingModel {
        SpeakerEmbeddingModel::new(
            SpeakerEmbeddingModelFamily::Pyannote,
            name,
            "community-1",
            2,
        )
        .expect("model")
    }

    fn embedding(values: [f32; 2], model: &SpeakerEmbeddingModel) -> SpeakerEmbedding {
        SpeakerEmbedding::new(values.to_vec(), model.clone(), 16_000).expect("embedding")
    }

    #[test]
    fn pyannote_embeddings_relabel_compatible_enrolled_speaker() {
        let model = model("pyannote/speaker-diarization-community-1");
        let mut library = SpeakerLibrary::new();
        library
            .add_profile(
                SpeakerProfile::new(
                    SpeakerId::new("alice").expect("id"),
                    SpeakerLabel::new("Alice").expect("label"),
                )
                .with_embedding(embedding([1.0, 0.0], &model))
                .expect("profile"),
            )
            .expect("library");

        let mut response = SpeakerDiarizationResponse {
            accepted: true,
            operation: "audio.speakers.diarize".to_string(),
            model_id: model.name.clone(),
            runtime: AudioRuntime::Onnx,
            segments: vec![
                SpeakerSegmentPrediction {
                    speaker: "SPEAKER_00".to_string(),
                    start_seconds: 0.0,
                    end_seconds: 1.0,
                    score: Some(1.0),
                },
                SpeakerSegmentPrediction {
                    speaker: "SPEAKER_01".to_string(),
                    start_seconds: 1.0,
                    end_seconds: 2.0,
                    score: Some(1.0),
                },
            ],
            speaker_embeddings: Some(BTreeMap::from([
                ("SPEAKER_00".to_string(), embedding([0.99, 0.01], &model)),
                ("SPEAKER_01".to_string(), embedding([0.0, 1.0], &model)),
            ])),
            diagnostics: Vec::new(),
        };

        identify_pyannote_speakers(&mut response, &library).expect("identify");

        assert_eq!(response.segments[0].speaker, "alice");
        assert_eq!(response.segments[1].speaker, "SPEAKER_01");
        let embeddings = response.speaker_embeddings.expect("embeddings");
        assert!(embeddings.contains_key("alice"));
        assert!(embeddings.contains_key("SPEAKER_01"));
        assert!(response
            .diagnostics
            .iter()
            .any(|value| value == "speakerLibraryIdentifiedClusters=1"));
    }

    #[test]
    fn pyannote_identification_skips_incompatible_library_model() {
        let library_model = model("pyannote/other-model");
        let response_model = model("pyannote/speaker-diarization-community-1");
        let mut library = SpeakerLibrary::new();
        library
            .add_profile(
                SpeakerProfile::new(
                    SpeakerId::new("alice").expect("id"),
                    SpeakerLabel::new("Alice").expect("label"),
                )
                .with_embedding(embedding([1.0, 0.0], &library_model))
                .expect("profile"),
            )
            .expect("library");
        let mut response = SpeakerDiarizationResponse {
            accepted: true,
            operation: "audio.speakers.diarize".to_string(),
            model_id: response_model.name.clone(),
            runtime: AudioRuntime::Onnx,
            segments: vec![SpeakerSegmentPrediction {
                speaker: "SPEAKER_00".to_string(),
                start_seconds: 0.0,
                end_seconds: 1.0,
                score: Some(1.0),
            }],
            speaker_embeddings: Some(BTreeMap::from([(
                "SPEAKER_00".to_string(),
                embedding([1.0, 0.0], &response_model),
            )])),
            diagnostics: Vec::new(),
        };

        identify_pyannote_speakers(&mut response, &library).expect("mismatch is non-fatal");

        assert_eq!(response.segments[0].speaker, "SPEAKER_00");
        assert!(response.diagnostics.iter().any(|value| {
            value == "speakerLibraryIdentification=skipped-embedding-model-mismatch"
        }));
    }

    #[cfg(feature = "diarization")]
    #[test]
    fn native_diarization_with_runtime_speaker_library_labels_known_speaker(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let audio = two_speaker_loaded_audio();
        let library = speaker_library_matching_first_span(&audio)?;
        let transcript = timed_transcript(vec![("hello", 0.20, 0.50), ("world", 1.00, 1.40)])?;
        let mut provider = ConfiguredNativeDiarizationProvider {
            speaker_library: RuntimeSpeakerLibraryStatus::Loaded(RuntimeSpeakerLibrary {
                path: PathBuf::from("/project/.native-whisperx/speakers/library.json"),
                profile_count: 1,
                filtered_draft_profiles: 0,
                use_draft_profiles: true,
                library,
            }),
            embeds_anonymous_speakers: false,
        };

        let response = provider.diarize(
            audio,
            &transcript,
            &DiarizationOptions {
                enabled: true,
                speaker: SpeakerDiarizationOptions {
                    model_id: "native-spectral-speaker-baseline".to_string(),
                    ..SpeakerDiarizationOptions::default()
                },
            },
        )?;

        assert_eq!(response.segments[0].speaker, "known-speaker");
        assert!(response
            .diagnostics
            .contains(&"speakerLibraryStatus=loaded".to_string()));
        assert!(response
            .diagnostics
            .contains(&"speakerLibraryProfiles=1".to_string()));
        Ok(())
    }

    #[cfg(feature = "diarization")]
    #[test]
    fn native_diarization_missing_runtime_speaker_library_keeps_anonymous_labels(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let audio = two_speaker_loaded_audio();
        let transcript = timed_transcript(vec![("hello", 0.20, 0.50), ("world", 1.00, 1.40)])?;
        let mut provider = ConfiguredNativeDiarizationProvider {
            speaker_library: RuntimeSpeakerLibraryStatus::Missing(PathBuf::from(
                "/missing/library.json",
            )),
            embeds_anonymous_speakers: false,
        };

        let response = provider.diarize(
            audio,
            &transcript,
            &DiarizationOptions {
                enabled: true,
                speaker: SpeakerDiarizationOptions {
                    model_id: "native-spectral-speaker-baseline".to_string(),
                    ..SpeakerDiarizationOptions::default()
                },
            },
        )?;

        assert!(response
            .segments
            .iter()
            .all(|segment| segment.speaker.starts_with("speaker_")));
        assert!(response
            .diagnostics
            .contains(&"speakerLibraryStatus=missing".to_string()));
        Ok(())
    }

    /// Diarizes with a library and without one.
    #[cfg(feature = "diarization")]
    fn diarize_with_and_without_library(
        audio: &LoadedAudio,
        words: Vec<(&str, f64, f64)>,
        library: SpeakerLibrary,
    ) -> std::result::Result<[SpeakerDiarizationResponse; 2], Box<dyn std::error::Error>> {
        let transcript = timed_transcript(words)?;
        let options = DiarizationOptions {
            enabled: true,
            speaker: SpeakerDiarizationOptions {
                model_id: "native-spectral-speaker-baseline".to_string(),
                ..SpeakerDiarizationOptions::default()
            },
        };
        let path = PathBuf::from("library.json");
        let diarize = |speaker_library| {
            ConfiguredNativeDiarizationProvider {
                speaker_library,
                embeds_anonymous_speakers: false,
            }
            .diarize(audio.clone(), &transcript, &options)
        };
        Ok([
            diarize(RuntimeSpeakerLibraryStatus::Loaded(RuntimeSpeakerLibrary {
                path: path.clone(),
                profile_count: library.len(),
                filtered_draft_profiles: 0,
                use_draft_profiles: true,
                library,
            }))?,
            diarize(RuntimeSpeakerLibraryStatus::Missing(path))?,
        ])
    }

    #[cfg(feature = "diarization")]
    #[test]
    fn library_without_a_match_does_not_change_diarization(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let audio = two_speaker_loaded_audio();
        let mut stranger = audio.clone();
        sine_into(&mut stranger.samples, stranger.sample_rate, 0.0, 6_000.0);
        let library = speaker_library_matching_first_span(&stranger)?;

        // Adjacent words, most of them shorter than 0.2 s.
        let [with_library, without_library] = diarize_with_and_without_library(
            &audio,
            vec![
                ("so", 0.20, 0.30),
                ("it", 0.32, 0.40),
                ("is", 0.42, 0.50),
                ("yes", 1.00, 1.12),
                ("indeed", 1.14, 1.40),
            ],
            library,
        )?;

        assert_eq!(without_library.segments.len(), 2);
        assert_eq!(with_library.segments, without_library.segments);
        Ok(())
    }

    #[cfg(feature = "diarization")]
    #[test]
    fn library_from_another_embedding_model_is_skipped(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let [with_library, without_library] = diarize_with_and_without_library(
            &two_speaker_loaded_audio(),
            vec![("hello", 0.20, 0.50), ("world", 1.00, 1.40)],
            other_model_library()?,
        )?;

        assert_eq!(with_library.segments, without_library.segments);
        assert!(with_library.diagnostics.contains(
            &"speakerLibraryIdentification=skipped-embedding-model-mismatch".to_string()
        ));
        let message = with_library
            .diagnostics
            .iter()
            .find_map(|line| line.strip_prefix("speakerLibraryEmbeddingModelMismatch="))
            .expect("a message that names both models");
        assert!(message.contains("`pyannote/speaker-diarization-community-1@community-1`"));
        assert!(message.contains("`spectral-speaker-baseline@1`"));
        Ok(())
    }

    #[cfg(feature = "diarization")]
    #[test]
    fn runtime_speaker_library_can_be_disabled_explicitly() {
        let config = NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig {
                enabled: true,
                disable_speaker_library: true,
                speaker_directory: SpeakerDirectorySelection {
                    scope: SpeakerDirectoryScope::Local,
                    explicit_path: Some(PathBuf::from("/ignored")),
                },
                ..DiarizationConfig::default()
            },
            output: OutputConfig::default(),
        };

        assert!(matches!(
            runtime_speaker_library_status(&config).expect("status"),
            RuntimeSpeakerLibraryStatus::Disabled
        ));
    }

    #[cfg(all(feature = "diarization", feature = "whisperx-compat"))]
    #[test]
    fn external_whisperx_ignores_runtime_speaker_library_selection() {
        let config = NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("sample.wav"),
            },
            asr: AsrConfig {
                provider: AsrProvider::ExternalWhisperX,
                ..AsrConfig::default()
            },
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig {
                enabled: true,
                speaker_directory: SpeakerDirectorySelection {
                    scope: SpeakerDirectoryScope::Auto,
                    explicit_path: Some(PathBuf::from("/ignored")),
                },
                ..DiarizationConfig::default()
            },
            output: OutputConfig::default(),
        };

        assert!(matches!(
            runtime_speaker_library_status(&config).expect("status"),
            RuntimeSpeakerLibraryStatus::ExternalWhisperX
        ));
        let request = build_transcription_request(&config).expect("external request should build");
        match request.provider {
            TranscriptionProviderSelection::ExternalWhisperX(options) => {
                assert!(!options
                    .extra_args
                    .iter()
                    .any(|arg| arg.contains("speaker-library")
                        || arg.contains("speakerLibrary")
                        || arg.contains("speaker_directory")));
            }
            other => panic!("expected external provider, got {other:?}"),
        }
    }

    /// The issue's scenario, with a stand-in for the ONNX model: drafts of
    /// the first recording must name the same voices in the second.
    #[cfg(feature = "diarization")]
    #[test]
    fn a_speaker_of_one_recording_is_recognized_in_the_next(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;

        let first = diarize_and_save_drafts(
            temp.path(),
            two_speaker_loaded_audio(),
            vec![("hello", 0.20, 0.50), ("world", 1.00, 1.40)],
        )?;

        assert_eq!(speakers(&first), ["speaker_0", "speaker_1"]);
        assert!(first
            .diagnostics
            .contains(&"speakerLibraryDraftProfilesSaved=2".to_string()));

        // The same two voices, the other way round.
        let mut next = two_speaker_loaded_audio();
        next.samples.fill(0.0);
        sine_into(&mut next.samples[3_200..9_600], 16_000, 0.20, 1_200.0);
        sine_into(&mut next.samples[16_000..20_800], 16_000, 1.00, 220.0);
        let second = diarize_and_save_drafts(
            temp.path(),
            next,
            vec![("yes", 0.20, 0.60), ("indeed", 1.00, 1.30)],
        )?;

        let speakers = speakers(&second);
        assert!(speakers[0].starts_with("draft-speaker-1-"), "{speakers:?}");
        assert!(speakers[1].starts_with("draft-speaker-0-"), "{speakers:?}");
        assert!(second
            .diagnostics
            .contains(&"speakerLibraryDraftProfilesSaved=0".to_string()));
        Ok(())
    }

    #[cfg(feature = "diarization")]
    fn speakers(
        response: &audio_analysis_transcription::TranscriptionPipelineResponse,
    ) -> Vec<&str> {
        response
            .diarization
            .iter()
            .flat_map(|diarization| &diarization.segments)
            .map(|segment| segment.speaker.as_str())
            .collect()
    }

    /// The diarization and draft steps of one run whose speaker embedding
    /// model is the stand-in for an ONNX model.
    #[cfg(feature = "diarization")]
    fn diarize_and_save_drafts(
        speaker_directory: &std::path::Path,
        audio: LoadedAudio,
        words: Vec<(&str, f64, f64)>,
    ) -> std::result::Result<
        audio_analysis_transcription::TranscriptionPipelineResponse,
        Box<dyn std::error::Error>,
    > {
        let config = NativeWhisperxConfig {
            input: InputSource::Path {
                path: PathBuf::from("recording.wav"),
            },
            asr: AsrConfig::default(),
            translation: TranslationConfig::default(),
            vad: VadConfig::default(),
            alignment: AlignmentConfig::default(),
            diarization: DiarizationConfig {
                enabled: true,
                model_id: "native-spectral-speaker-baseline".to_string(),
                speaker_directory: SpeakerDirectorySelection {
                    explicit_path: Some(speaker_directory.to_path_buf()),
                    ..SpeakerDirectorySelection::default()
                },
                ..DiarizationConfig::default()
            },
            output: OutputConfig::default(),
        };
        let transcript = timed_transcript(words)?;
        let provider = native_diarization_provider(&config)?;
        let diarization = provider.diarize_with_embedder(
            crate::speaker::StandInOnnxEmbedder::new(),
            WindowEmbeddings::SpectralBaseline,
            audio,
            &transcript,
            &crate::config_mapping::map_diarization(&config.diarization),
            &mut NoopTranscriptionPipelineObserver,
        )?;
        let mut response = audio_analysis_transcription::TranscriptionPipelineResponse {
            accepted: true,
            operation: "transcribe".to_string(),
            provider: "native".to_string(),
            model_id: "fixture".to_string(),
            transcript,
            vad_segments: Vec::new(),
            alignment: None,
            diarization: Some(diarization),
            artifacts: Vec::new(),
            diagnostics: Vec::new(),
        };
        crate::save_draft_speakers_from_response(&mut response, &config)?;
        Ok(response)
    }

    /// The pipeline hands the provider the audio of the selected track, so
    /// this is the audio a draft is learned from.
    #[cfg(feature = "diarization")]
    #[test]
    fn anonymous_speakers_are_embedded_from_the_diarized_audio(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let audio = two_speaker_loaded_audio();
        let transcript = timed_transcript(vec![("hello", 0.20, 0.50), ("world", 1.00, 1.40)])?;
        let mut provider = ConfiguredNativeDiarizationProvider {
            speaker_library: RuntimeSpeakerLibraryStatus::Missing(PathBuf::from("library.json")),
            embeds_anonymous_speakers: true,
        };

        let response = provider.diarize(
            audio.clone(),
            &transcript,
            &DiarizationOptions {
                enabled: true,
                speaker: SpeakerDiarizationOptions {
                    model_id: "native-spectral-speaker-baseline".to_string(),
                    ..SpeakerDiarizationOptions::default()
                },
            },
        )?;

        let mut embedder = SpectralSpeakerEmbedder::default();
        let mut embed = |samples: &[f32]| {
            embedder.embed_speaker(&SpeakerAudio::mono(samples, audio.sample_rate)?)
        };
        assert_eq!(
            response.speaker_embeddings,
            Some(BTreeMap::from([
                (
                    "speaker_0".to_string(),
                    embed(&audio.samples[3_200..8_000])?
                ),
                (
                    "speaker_1".to_string(),
                    embed(&audio.samples[16_000..22_400])?
                ),
            ]))
        );
        Ok(())
    }

    #[cfg(feature = "diarization")]
    fn speaker_library_matching_first_span(
        audio: &LoadedAudio,
    ) -> std::result::Result<SpeakerLibrary, Box<dyn std::error::Error>> {
        use audio_analysis_speakers::{
            SpeakerEmbeddingExtractor, SpeakerId, SpeakerLabel, SpeakerProfile,
        };

        let start = (0.20 * audio.sample_rate as f32) as usize;
        let end = (0.50 * audio.sample_rate as f32) as usize;
        let speaker_audio = SpeakerAudio::mono(&audio.samples[start..end], audio.sample_rate)?;
        let mut embedder = SpectralSpeakerEmbedder::default();
        let embedding = embedder.embed_speaker(&speaker_audio)?;
        let mut library = SpeakerLibrary::new();
        library.add_profile(
            SpeakerProfile::new(
                SpeakerId::new("known-speaker")?,
                SpeakerLabel::new("Known Speaker")?,
            )
            .with_embedding(embedding)?,
        )?;
        Ok(library)
    }
}
