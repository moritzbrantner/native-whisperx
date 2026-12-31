//! The audio a Speaker Library profile is learned from, and the embedding
//! model that turns it into the profile's embedding.

use audio_analysis_speakers::{
    OnnxSpeakerEmbedder, OnnxSpeakerEmbeddingConfig, SpeakerAudio, SpeakerEmbedding,
    SpeakerEmbeddingExtractor, SpeakerEmbeddingModel,
};
use audio_analysis_transcription::LoadedAudio;

use crate::config::OnnxSpeakerEmbeddingModel;
use crate::speaker_directory::SpeakerCorrectionRange;

/// Most audio of one speaker that becomes one profile embedding. An embedding
/// model reads its input in one piece, so an hour of one speaker must not
/// become one input.
const ENROLLMENT_SECONDS: f64 = 30.0;

pub(crate) fn onnx_speaker_embedder(
    model: &OnnxSpeakerEmbeddingModel,
) -> media_core::Result<OnnxSpeakerEmbedder> {
    OnnxSpeakerEmbedder::from_config(OnnxSpeakerEmbeddingConfig {
        bundle_path: model.bundle.clone(),
        model_file: model.model_file.clone(),
        embedding_dimension: model.dimension,
        sample_rate: model.sample_rate.unwrap_or(16_000),
        ..OnnxSpeakerEmbeddingConfig::default()
    })
}

/// One speaker's embedding and how much audio it was learned from.
pub(crate) struct Enrollment {
    pub(crate) embedding: SpeakerEmbedding,
    pub(crate) seconds: f64,
}

/// Embeds the speaker heard in `ranges` of `audio`: the longest ranges first,
/// up to [`ENROLLMENT_SECONDS`]. `None` when the ranges hold no audio.
pub(crate) fn enroll_speaker(
    embedder: &mut impl SpeakerEmbeddingExtractor,
    audio: &LoadedAudio,
    ranges: &[SpeakerCorrectionRange],
) -> media_core::Result<Option<Enrollment>> {
    let sample_rate = f64::from(audio.sample_rate);
    let mut stretches = ranges
        .iter()
        .map(|range| {
            let start =
                ((range.start_seconds * sample_rate).floor() as usize).min(audio.samples.len());
            let end = ((range.end_seconds * sample_rate).ceil() as usize).min(audio.samples.len());
            start..end
        })
        .filter(|stretch| !stretch.is_empty())
        .collect::<Vec<_>>();
    // Ties go to the earlier stretch, so the choice does not depend on the
    // order of `ranges`.
    stretches.sort_by(|left, right| {
        right
            .len()
            .cmp(&left.len())
            .then(left.start.cmp(&right.start))
    });
    let mut remaining = (ENROLLMENT_SECONDS * sample_rate) as usize;
    let mut chosen = Vec::new();
    for stretch in stretches {
        if remaining == 0 {
            break;
        }
        let length = stretch.len().min(remaining);
        chosen.push(stretch.start..stretch.start + length);
        remaining -= length;
    }
    chosen.sort_by_key(|stretch| stretch.start);

    let samples = chosen
        .into_iter()
        .flat_map(|stretch| &audio.samples[stretch])
        .copied()
        .collect::<Vec<_>>();
    if samples.is_empty() {
        return Ok(None);
    }
    let embedding = embedder.embed_speaker(&SpeakerAudio::mono(&samples, audio.sample_rate)?)?;
    Ok(Some(Enrollment {
        embedding,
        seconds: samples.len() as f64 / sample_rate,
    }))
}

/// What to tell someone whose Speaker Library was built with another model.
/// Embeddings of different models cannot be compared, so one library holds
/// one model.
pub(crate) fn other_model_message(
    library: &SpeakerEmbeddingModel,
    requested: &SpeakerEmbeddingModel,
) -> String {
    format!(
        "the Speaker Library holds embeddings of {}, not of {}, and embeddings of different \
         models cannot be compared; use the library's model, or start a library for this model \
         in another Speaker Directory (--speaker-directory)",
        model_name(library),
        model_name(requested),
    )
}

fn model_name(model: &SpeakerEmbeddingModel) -> String {
    format!(
        "`{}@{}` ({} values)",
        model.name, model.version, model.dimensions
    )
}

#[cfg(test)]
pub(crate) mod test_support {
    use audio_analysis_speakers::{
        SpeakerAudio, SpeakerEmbedding, SpeakerEmbeddingExtractor, SpeakerEmbeddingModel,
        SpeakerEmbeddingModelFamily, SpectralSpeakerEmbedder,
    };

    /// Stands in for an ONNX speaker embedding model: the spectral baseline's
    /// values under a model of its own, as `OnnxSpeakerEmbedder` names one.
    pub(crate) struct StandInOnnxEmbedder {
        spectral: SpectralSpeakerEmbedder,
    }

    impl StandInOnnxEmbedder {
        pub(crate) fn new() -> Self {
            Self {
                spectral: SpectralSpeakerEmbedder::default(),
            }
        }
    }

    impl SpeakerEmbeddingExtractor for StandInOnnxEmbedder {
        fn model_info(&self) -> SpeakerEmbeddingModel {
            SpeakerEmbeddingModel::new(
                SpeakerEmbeddingModelFamily::Custom("onnx-speaker-embedding".to_string()),
                "stand-in-speaker-model",
                "1",
                self.spectral.model_info().dimensions,
            )
            .expect("valid stand-in model")
        }

        fn embed_speaker(
            &mut self,
            audio: &SpeakerAudio<'_>,
        ) -> media_core::Result<SpeakerEmbedding> {
            let embedding = self.spectral.embed_speaker(audio)?;
            SpeakerEmbedding::new(
                embedding.values().to_vec(),
                self.model_info(),
                audio.sample_rate(),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use audio_analysis_speakers::SpectralSpeakerEmbedder;

    fn range(start_seconds: f64, end_seconds: f64) -> SpeakerCorrectionRange {
        SpeakerCorrectionRange {
            start_seconds,
            end_seconds,
        }
    }

    #[test]
    fn enrollment_takes_the_longest_stretches_up_to_its_limit(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let sample_rate = 16_000_u32;
        let audio = LoadedAudio {
            samples: (0..sample_rate * 50)
                .map(|index| ((index % 400) as f32 / 400.0) - 0.5)
                .collect(),
            sample_rate,
            channels: 1,
            source: None,
        };
        let mut embedder = SpectralSpeakerEmbedder::default();

        // 5 s, 20 s and 15 s: the limit takes the 20 s, then 10 s of the 15 s.
        let enrollment = enroll_speaker(
            &mut embedder,
            &audio,
            &[range(0.0, 5.0), range(10.0, 30.0), range(35.0, 50.0)],
        )?
        .expect("audio");

        let rate = sample_rate as usize;
        let expected = [
            &audio.samples[10 * rate..30 * rate],
            &audio.samples[35 * rate..45 * rate],
        ]
        .concat();
        assert_eq!(enrollment.seconds, ENROLLMENT_SECONDS);
        assert_eq!(
            enrollment.embedding,
            embedder.embed_speaker(&SpeakerAudio::mono(&expected, sample_rate)?)?
        );
        Ok(())
    }

    #[test]
    fn ranges_outside_the_audio_enroll_nobody(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let audio = LoadedAudio {
            samples: vec![0.25; 16_000],
            sample_rate: 16_000,
            channels: 1,
            source: None,
        };

        let enrollment = enroll_speaker(
            &mut SpectralSpeakerEmbedder::default(),
            &audio,
            &[range(2.0, 3.0)],
        )?;

        assert!(enrollment.is_none());
        Ok(())
    }
}
