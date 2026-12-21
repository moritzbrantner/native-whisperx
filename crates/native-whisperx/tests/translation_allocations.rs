//! Keep the counting allocator confined to this integration test binary.
use media_core::{TranscriptCharContract, TranscriptWordContract};
use native_whisperx::{
    translate_timed_text, SegmentTranslationProvider, TranscriptSegmentContract,
    TranscriptionContract, TranslationLeg, TranslationModelError, TranslationPlan,
};

struct Echo;

impl SegmentTranslationProvider for Echo {
    fn translate_segment(
        &mut self,
        _: &TranslationLeg,
        text: &str,
    ) -> Result<String, TranslationModelError> {
        Ok(text.to_owned())
    }
}

fn translation_bytes(source: &TranscriptionContract, plan: &TranslationPlan) -> u64 {
    let mut result = None;
    let measured = allocation_counter::measure(|| {
        result = Some(translate_timed_text(source, plan, &mut Echo).unwrap());
    });
    let translated = result.unwrap().into_transcript();
    assert_eq!(translated.segments.len(), source.segments.len());
    for (output, input) in translated.segments.iter().zip(&source.segments) {
        assert_eq!(output.text, input.text);
        assert!(output.chars().is_empty() && output.words().is_empty());
    }
    measured.bytes_total
}

#[test]
fn translation_allocations_are_independent_of_source_alignment() {
    let plain = TranscriptionContract::new(
        (0..64)
            .map(|id| TranscriptSegmentContract::new(id, "Guten Tag"))
            .collect(),
    );
    let mut aligned = plain.clone();
    for (segment, input) in aligned.segments.iter_mut().zip(&plain.segments) {
        for word in input.text.split_whitespace() {
            segment
                .push_word(TranscriptWordContract::new(word))
                .unwrap();
        }
        for ch in input.text.chars() {
            segment
                .push_char(TranscriptCharContract::new(ch.to_string()))
                .unwrap();
        }
    }

    for target in ["pt", "en"] {
        let plan = TranslationPlan::from_language_codes("de", target).unwrap();
        let plain_bytes = translation_bytes(&plain, &plan);
        let aligned_bytes = translation_bytes(&aligned, &plan);
        eprintln!("de -> {target}: plain={plain_bytes}, aligned={aligned_bytes}");
        assert_eq!(aligned_bytes, plain_bytes);
    }
}
