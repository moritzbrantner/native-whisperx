use media_core::{TranscriptSegmentContract, TranscriptionContract};

pub(crate) trait TranscriptionContractExt {
    fn joined_text(&self) -> String;
    fn text_or_joined(&self) -> String;
}

/// Only segment-level facts carry over to translated text.
pub(crate) fn translated_segment(
    segment: &TranscriptSegmentContract,
    text: String,
    language: &str,
) -> media_core::Result<TranscriptSegmentContract> {
    let mut replacement = TranscriptSegmentContract::new(segment.index, text)
        .with_time_range(segment.start_seconds(), segment.end_seconds())?
        .with_confidence(segment.confidence())?;
    replacement.language = Some(language.to_owned());
    replacement.speaker = segment.speaker.clone();
    replacement.is_final = segment.is_final;
    replacement.attributes = segment.attributes.clone();
    Ok(replacement)
}

impl TranscriptionContractExt for TranscriptionContract {
    fn joined_text(&self) -> String {
        let parts = self
            .segments
            .iter()
            .map(|segment| segment.text.trim())
            .filter(|text| !text.is_empty());
        let bytes = parts.clone().map(|text| text.len() + 1).sum::<usize>();
        let mut joined = String::with_capacity(bytes.saturating_sub(1));
        for part in parts {
            if !joined.is_empty() {
                joined.push(' ');
            }
            joined.push_str(part);
        }
        joined
    }

    fn text_or_joined(&self) -> String {
        self.text
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.joined_text())
    }
}
