//! Compares written output files with recorded WhisperX outputs.

use std::fs;
use std::path::Path;

use crate::config::{
    ExpectedOutputComparison, ExpectedOutputFile, NativeWhisperxError, OutputComparisonMode,
    OutputFile, ParityTolerance,
};

pub(crate) fn compare_expected_outputs(
    actual_outputs: &[OutputFile],
    expected_outputs: &[ExpectedOutputFile],
) -> Result<Vec<ExpectedOutputComparison>, NativeWhisperxError> {
    expected_outputs
        .iter()
        .map(|expected| {
            let actual_path = actual_outputs
                .iter()
                .find(|actual| actual.format == expected.format)
                .map(|actual| actual.path.clone());
            let Some(actual_path_ref) = actual_path.as_ref() else {
                return Ok(ExpectedOutputComparison {
                    format: expected.format,
                    comparison: expected.comparison,
                    gating: expected.gating,
                    expected_path: expected.path.clone(),
                    actual_path,
                    passed: false,
                    difference: Some(format!("missing actual {:?} output", expected.format)),
                });
            };

            let comparison = match expected.comparison {
                OutputComparisonMode::Exact => {
                    compare_output_bytes(&expected.path, actual_path_ref)
                }
                OutputComparisonMode::JsonSemantic => {
                    compare_output_json(&expected.path, actual_path_ref)
                }
                OutputComparisonMode::SubtitleSemantic => {
                    compare_output_subtitles(&expected.path, actual_path_ref)
                }
            }?;

            Ok(ExpectedOutputComparison {
                format: expected.format,
                comparison: expected.comparison,
                gating: expected.gating,
                expected_path: expected.path.clone(),
                actual_path,
                passed: comparison.is_none(),
                difference: comparison,
            })
        })
        .collect()
}

fn compare_output_bytes(
    expected_path: &Path,
    actual_path: &Path,
) -> Result<Option<String>, NativeWhisperxError> {
    let expected = match fs::read(expected_path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Some(format!(
                "missing expected output {}",
                expected_path.display()
            )));
        }
        Err(error) => return Err(NativeWhisperxError::Io(error)),
    };
    let actual = fs::read(actual_path)?;
    if expected == actual {
        return Ok(None);
    }
    Ok(Some(first_output_difference(
        expected_path,
        actual_path,
        &expected,
        &actual,
    )))
}

pub(crate) fn compare_output_json(
    expected_path: &Path,
    actual_path: &Path,
) -> Result<Option<String>, NativeWhisperxError> {
    let expected = match fs::read(expected_path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Some(format!(
                "missing expected output {}",
                expected_path.display()
            )));
        }
        Err(error) => return Err(NativeWhisperxError::Io(error)),
    };
    let actual = fs::read(actual_path)?;
    let expected_json: serde_json::Value = serde_json::from_slice(&expected)?;
    let actual_json: serde_json::Value = serde_json::from_slice(&actual)?;
    if expected_json == actual_json {
        return Ok(None);
    }
    if looks_like_whisperx_transcript_json(&expected_json)
        && looks_like_whisperx_transcript_json(&actual_json)
    {
        return Ok(compare_whisperx_transcript_json(
            &expected_json,
            &actual_json,
            ParityTolerance::default(),
        ));
    }
    Ok(Some(format!(
        "JSON output differs: expected={} actual={}",
        expected_path.display(),
        actual_path.display()
    )))
}

#[derive(Debug, Clone, PartialEq)]
struct ParsedSubtitleCue {
    start: f64,
    end: f64,
    text: String,
}

fn compare_output_subtitles(
    expected_path: &Path,
    actual_path: &Path,
) -> Result<Option<String>, NativeWhisperxError> {
    let expected = match fs::read_to_string(expected_path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Some(format!(
                "missing expected output {}",
                expected_path.display()
            )));
        }
        Err(error) => return Err(NativeWhisperxError::Io(error)),
    };
    let actual = fs::read_to_string(actual_path)?;
    let expected_cues = parse_subtitle_cues(&expected);
    let actual_cues = parse_subtitle_cues(&actual);
    if expected_cues.len() != actual_cues.len() {
        return Ok(Some(format!(
            "subtitle cue count differs: expected={} actual={}",
            expected_cues.len(),
            actual_cues.len()
        )));
    }
    let tolerance = ParityTolerance::default().word_seconds;
    for (index, (expected, actual)) in expected_cues.iter().zip(actual_cues.iter()).enumerate() {
        if let Some(difference) =
            compare_subtitle_seconds(index, "start", expected.start, actual.start, tolerance)
        {
            return Ok(Some(difference));
        }
        if let Some(difference) =
            compare_subtitle_seconds(index, "end", expected.end, actual.end, tolerance)
        {
            return Ok(Some(difference));
        }
        if expected.text != actual.text {
            return Ok(Some(format!(
                "subtitle cue {index} text differs: expected {:?} actual {:?}",
                expected.text, actual.text
            )));
        }
    }
    Ok(None)
}

fn compare_subtitle_seconds(
    index: usize,
    field: &str,
    expected: f64,
    actual: f64,
    tolerance: f64,
) -> Option<String> {
    let delta = (expected - actual).abs();
    if delta <= tolerance {
        None
    } else {
        Some(format!(
            "subtitle cue {index} {field} differs: expected={expected:.3} actual={actual:.3} delta={delta:.3} tolerance={tolerance:.3}"
        ))
    }
}

fn parse_subtitle_cues(text: &str) -> Vec<ParsedSubtitleCue> {
    let normalized = text.replace("\r\n", "\n");
    normalized
        .split("\n\n")
        .filter_map(parse_subtitle_block)
        .collect()
}

fn parse_subtitle_block(block: &str) -> Option<ParsedSubtitleCue> {
    let mut lines = block
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && *line != "WEBVTT");
    let timing_line = lines.find(|line| line.contains("-->"))?;
    let (start, end) = parse_subtitle_timing_line(timing_line)?;
    let text = normalize_subtitle_text(&lines.collect::<Vec<_>>().join(" "));
    Some(ParsedSubtitleCue { start, end, text })
}

fn parse_subtitle_timing_line(line: &str) -> Option<(f64, f64)> {
    let (start, rest) = line.split_once("-->")?;
    let end = rest.split_whitespace().next()?;
    Some((
        timestamp_to_seconds(start.trim()),
        timestamp_to_seconds(end.trim()),
    ))
}

fn normalize_subtitle_text(text: &str) -> String {
    normalize_space(&text.replace("<u>", "").replace("</u>", ""))
}

fn looks_like_whisperx_transcript_json(value: &serde_json::Value) -> bool {
    value.as_object().is_some_and(|object| {
        object.contains_key("segments")
            || object.contains_key("word_segments")
            || (object.contains_key("language") && object.contains_key("text"))
    })
}

fn compare_whisperx_transcript_json(
    expected: &serde_json::Value,
    actual: &serde_json::Value,
    tolerance: ParityTolerance,
) -> Option<String> {
    let expected_object = match expected.as_object() {
        Some(object) => object,
        None => return Some("JSON transcript malformed: expected top-level object".to_string()),
    };
    let actual_object = match actual.as_object() {
        Some(object) => object,
        None => return Some("JSON transcript malformed: actual top-level object".to_string()),
    };

    if let Some(difference) = compare_json_language(expected_object, actual_object) {
        return Some(difference);
    }
    if let Some(difference) = compare_json_segments(expected_object, actual_object, tolerance) {
        return Some(difference);
    }
    if let Some(difference) = compare_json_words(expected_object, actual_object, tolerance) {
        return Some(difference);
    }
    if json_contains_chars(expected_object) || json_contains_chars(actual_object) {
        if let Some(difference) = compare_json_chars(expected_object, actual_object, tolerance) {
            return Some(difference);
        }
    }
    None
}

fn compare_json_language(
    expected: &serde_json::Map<String, serde_json::Value>,
    actual: &serde_json::Map<String, serde_json::Value>,
) -> Option<String> {
    let expected_language = match optional_json_string(expected, "language", "expected language") {
        Ok(language) => language,
        Err(error) => return Some(error),
    };
    let actual_language = match optional_json_string(actual, "language", "actual language") {
        Ok(language) => language,
        Err(error) => return Some(error),
    };
    if expected_language != actual_language {
        return Some(format!(
            "JSON transcript language differs: expected={expected_language:?} actual={actual_language:?}"
        ));
    }
    None
}

fn compare_json_segments(
    expected: &serde_json::Map<String, serde_json::Value>,
    actual: &serde_json::Map<String, serde_json::Value>,
    tolerance: ParityTolerance,
) -> Option<String> {
    let expected_segments = match json_array_field(expected, "segments", "expected segments") {
        Ok(segments) => segments,
        Err(error) => return Some(error),
    };
    let actual_segments = match json_array_field(actual, "segments", "actual segments") {
        Ok(segments) => segments,
        Err(error) => return Some(error),
    };
    if expected_segments.len() != actual_segments.len() {
        return Some(format!(
            "JSON transcript segment count differs: expected={} actual={}",
            expected_segments.len(),
            actual_segments.len()
        ));
    }

    for (index, (expected_segment, actual_segment)) in expected_segments
        .iter()
        .zip(actual_segments.iter())
        .enumerate()
    {
        let expected_segment = match expected_segment.as_object() {
            Some(segment) => segment,
            None => {
                return Some(format!(
                    "JSON transcript segment {index} malformed: expected object"
                ));
            }
        };
        let actual_segment = match actual_segment.as_object() {
            Some(segment) => segment,
            None => {
                return Some(format!(
                    "JSON transcript segment {index} malformed: actual object"
                ));
            }
        };

        if let Some(difference) = compare_required_json_seconds(
            expected_segment,
            actual_segment,
            "start",
            &format!("segment {index} start"),
            tolerance.segment_seconds,
        ) {
            return Some(difference);
        }
        if let Some(difference) = compare_required_json_seconds(
            expected_segment,
            actual_segment,
            "end",
            &format!("segment {index} end"),
            tolerance.segment_seconds,
        ) {
            return Some(difference);
        }

        let expected_text = match required_json_string(
            expected_segment,
            "text",
            &format!("segment {index} expected text"),
        ) {
            Ok(text) => text,
            Err(error) => return Some(error),
        };
        let actual_text = match required_json_string(
            actual_segment,
            "text",
            &format!("segment {index} actual text"),
        ) {
            Ok(text) => text,
            Err(error) => return Some(error),
        };
        if normalize_space(expected_text) != normalize_space(actual_text) {
            return Some(format!(
                "JSON transcript segment {index} text differs: expected={expected_text:?} actual={actual_text:?}"
            ));
        }

        if expected_segment.contains_key("speaker") || actual_segment.contains_key("speaker") {
            let expected_speaker = match optional_json_string(
                expected_segment,
                "speaker",
                &format!("segment {index} expected speaker"),
            ) {
                Ok(speaker) => speaker,
                Err(error) => return Some(error),
            };
            let actual_speaker = match optional_json_string(
                actual_segment,
                "speaker",
                &format!("segment {index} actual speaker"),
            ) {
                Ok(speaker) => speaker,
                Err(error) => return Some(error),
            };
            if expected_speaker != actual_speaker {
                return Some(format!(
                    "JSON transcript segment {index} speaker differs: expected={expected_speaker:?} actual={actual_speaker:?}"
                ));
            }
        }
    }

    None
}

fn compare_json_words(
    expected: &serde_json::Map<String, serde_json::Value>,
    actual: &serde_json::Map<String, serde_json::Value>,
    tolerance: ParityTolerance,
) -> Option<String> {
    let expected_words = match flattened_json_words(expected, "expected") {
        Ok(words) => words,
        Err(error) => return Some(error),
    };
    let actual_words = match flattened_json_words(actual, "actual") {
        Ok(words) => words,
        Err(error) => return Some(error),
    };
    if expected_words.len() != actual_words.len() {
        return Some(format!(
            "JSON transcript word count differs: expected={} actual={}",
            expected_words.len(),
            actual_words.len()
        ));
    }

    for (index, (expected_word, actual_word)) in
        expected_words.iter().zip(actual_words.iter()).enumerate()
    {
        if let Some(difference) = compare_json_word(index, expected_word, actual_word, tolerance) {
            return Some(difference);
        }
    }

    None
}

fn compare_json_word(
    index: usize,
    expected: &serde_json::Map<String, serde_json::Value>,
    actual: &serde_json::Map<String, serde_json::Value>,
    tolerance: ParityTolerance,
) -> Option<String> {
    let expected_text =
        match required_json_string(expected, "word", &format!("word {index} expected word")) {
            Ok(text) => text,
            Err(error) => return Some(error),
        };
    let actual_text =
        match required_json_string(actual, "word", &format!("word {index} actual word")) {
            Ok(text) => text,
            Err(error) => return Some(error),
        };
    if normalize_space(expected_text) != normalize_space(actual_text) {
        return Some(format!(
            "JSON transcript word {index} text differs: expected={expected_text:?} actual={actual_text:?}"
        ));
    }
    if let Some(difference) = compare_required_json_seconds(
        expected,
        actual,
        "start",
        &format!("word {index} start"),
        tolerance.word_seconds,
    ) {
        return Some(difference);
    }
    if let Some(difference) = compare_required_json_seconds(
        expected,
        actual,
        "end",
        &format!("word {index} end"),
        tolerance.word_seconds,
    ) {
        return Some(difference);
    }

    if expected.contains_key("score") && actual.contains_key("score") {
        let expected_score = match optional_json_number(
            expected,
            "score",
            &format!("word {index} expected score"),
        ) {
            Ok(Some(score)) => score,
            Ok(None) => return None,
            Err(error) => return Some(error),
        };
        let actual_score =
            match optional_json_number(actual, "score", &format!("word {index} actual score")) {
                Ok(Some(score)) => score,
                Ok(None) => return None,
                Err(error) => return Some(error),
            };
        if (expected_score - actual_score).abs() > 0.001 {
            return Some(format!(
                "JSON transcript word {index} score differs: expected={expected_score:.3} actual={actual_score:.3} tolerance=0.001"
            ));
        }
    }

    None
}

fn compare_json_chars(
    expected: &serde_json::Map<String, serde_json::Value>,
    actual: &serde_json::Map<String, serde_json::Value>,
    tolerance: ParityTolerance,
) -> Option<String> {
    let expected_chars = match flattened_json_chars(expected, "expected") {
        Ok(chars) => chars,
        Err(error) => return Some(error),
    };
    let actual_chars = match flattened_json_chars(actual, "actual") {
        Ok(chars) => chars,
        Err(error) => return Some(error),
    };
    if expected_chars.len() != actual_chars.len() {
        return Some(format!(
            "JSON transcript char count differs: expected={} actual={}",
            expected_chars.len(),
            actual_chars.len()
        ));
    }

    for (index, (expected_char, actual_char)) in
        expected_chars.iter().zip(actual_chars.iter()).enumerate()
    {
        let expected_text = match required_json_string(
            expected_char,
            "char",
            &format!("char {index} expected char"),
        ) {
            Ok(text) => text,
            Err(error) => return Some(error),
        };
        let actual_text =
            match required_json_string(actual_char, "char", &format!("char {index} actual char")) {
                Ok(text) => text,
                Err(error) => return Some(error),
            };
        if expected_text != actual_text {
            return Some(format!(
                "JSON transcript char {index} text differs: expected={expected_text:?} actual={actual_text:?}"
            ));
        }
        if let Some(difference) = compare_optional_json_seconds(
            expected_char,
            actual_char,
            "start",
            &format!("char {index} start"),
            tolerance.word_seconds,
        ) {
            return Some(difference);
        }
        if let Some(difference) = compare_optional_json_seconds(
            expected_char,
            actual_char,
            "end",
            &format!("char {index} end"),
            tolerance.word_seconds,
        ) {
            return Some(difference);
        }
    }

    None
}

fn json_contains_chars(object: &serde_json::Map<String, serde_json::Value>) -> bool {
    object
        .get("segments")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|segments| {
            segments.iter().any(|segment| {
                segment
                    .as_object()
                    .is_some_and(|segment| segment.contains_key("chars"))
            })
        })
}

fn flattened_json_words<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    side: &str,
) -> Result<Vec<&'a serde_json::Map<String, serde_json::Value>>, String> {
    if let Some(words) = object.get("word_segments") {
        return json_value_array(words, &format!("{side} word_segments"))?
            .iter()
            .enumerate()
            .map(|(index, word)| {
                word.as_object().ok_or_else(|| {
                    format!(
                        "JSON transcript {side} word_segments[{index}] malformed: object expected"
                    )
                })
            })
            .collect();
    }

    let segments = json_array_field(object, "segments", &format!("{side} segments"))?;
    let mut words = Vec::new();
    for (segment_index, segment) in segments.iter().enumerate() {
        let Some(segment) = segment.as_object() else {
            return Err(format!(
                "JSON transcript {side} segment {segment_index} malformed: object expected"
            ));
        };
        if let Some(segment_words) = segment.get("words") {
            for (word_index, word) in json_value_array(
                segment_words,
                &format!("{side} segment {segment_index} words"),
            )?
            .iter()
            .enumerate()
            {
                words.push(word.as_object().ok_or_else(|| {
                    format!("JSON transcript {side} segment {segment_index} words[{word_index}] malformed: object expected")
                })?);
            }
        }
    }
    Ok(words)
}

fn flattened_json_chars<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    side: &str,
) -> Result<Vec<&'a serde_json::Map<String, serde_json::Value>>, String> {
    let segments = json_array_field(object, "segments", &format!("{side} segments"))?;
    let mut chars = Vec::new();
    for (segment_index, segment) in segments.iter().enumerate() {
        let Some(segment) = segment.as_object() else {
            return Err(format!(
                "JSON transcript {side} segment {segment_index} malformed: object expected"
            ));
        };
        if let Some(segment_chars) = segment.get("chars") {
            for (char_index, character) in json_value_array(
                segment_chars,
                &format!("{side} segment {segment_index} chars"),
            )?
            .iter()
            .enumerate()
            {
                chars.push(character.as_object().ok_or_else(|| {
                    format!("JSON transcript {side} segment {segment_index} chars[{char_index}] malformed: object expected")
                })?);
            }
        }
    }
    Ok(chars)
}

fn json_array_field<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
    label: &str,
) -> Result<&'a Vec<serde_json::Value>, String> {
    let value = object
        .get(key)
        .ok_or_else(|| format!("JSON transcript missing array: {label}"))?;
    json_value_array(value, label)
}

fn json_value_array<'a>(
    value: &'a serde_json::Value,
    label: &str,
) -> Result<&'a Vec<serde_json::Value>, String> {
    value
        .as_array()
        .ok_or_else(|| format!("JSON transcript malformed field: {label} must be an array"))
}

fn required_json_string<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
    label: &str,
) -> Result<&'a str, String> {
    let value = object
        .get(key)
        .ok_or_else(|| format!("JSON transcript malformed field: {label} missing"))?;
    value
        .as_str()
        .ok_or_else(|| format!("JSON transcript malformed field: {label} must be a string"))
}

fn optional_json_string<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
    label: &str,
) -> Result<Option<&'a str>, String> {
    match object.get(key) {
        Some(serde_json::Value::Null) | None => Ok(None),
        Some(value) => value
            .as_str()
            .map(Some)
            .ok_or_else(|| format!("JSON transcript malformed field: {label} must be a string")),
    }
}

fn optional_json_number(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    label: &str,
) -> Result<Option<f64>, String> {
    match object.get(key) {
        Some(serde_json::Value::Null) | None => Ok(None),
        Some(value) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("JSON transcript malformed field: {label} must be a number")),
    }
}

fn compare_required_json_seconds(
    expected: &serde_json::Map<String, serde_json::Value>,
    actual: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    label: &str,
    tolerance: f64,
) -> Option<String> {
    let expected_seconds = match optional_json_number(expected, key, &format!("{label} expected")) {
        Ok(Some(seconds)) => seconds,
        Ok(None) => {
            return Some(format!(
                "JSON transcript malformed field: {label} expected missing"
            ));
        }
        Err(error) => return Some(error),
    };
    let actual_seconds = match optional_json_number(actual, key, &format!("{label} actual")) {
        Ok(Some(seconds)) => seconds,
        Ok(None) => {
            return Some(format!(
                "JSON transcript malformed field: {label} actual missing"
            ));
        }
        Err(error) => return Some(error),
    };
    if (expected_seconds - actual_seconds).abs() > tolerance {
        return Some(format!(
            "JSON transcript {label} timing differs: expected={expected_seconds:.3}s actual={actual_seconds:.3}s delta={:.3}s tolerance={tolerance:.3}s",
            (expected_seconds - actual_seconds).abs()
        ));
    }
    None
}

fn compare_optional_json_seconds(
    expected: &serde_json::Map<String, serde_json::Value>,
    actual: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    label: &str,
    tolerance: f64,
) -> Option<String> {
    let expected_seconds = match optional_json_number(expected, key, &format!("{label} expected")) {
        Ok(seconds) => seconds,
        Err(error) => return Some(error),
    };
    let actual_seconds = match optional_json_number(actual, key, &format!("{label} actual")) {
        Ok(seconds) => seconds,
        Err(error) => return Some(error),
    };
    match (expected_seconds, actual_seconds) {
        (Some(expected_seconds), Some(actual_seconds)) => {
            if (expected_seconds - actual_seconds).abs() > tolerance {
                Some(format!(
                    "JSON transcript {label} timing differs: expected={expected_seconds:.3}s actual={actual_seconds:.3}s delta={:.3}s tolerance={tolerance:.3}s",
                    (expected_seconds - actual_seconds).abs()
                ))
            } else {
                None
            }
        }
        (None, None) => None,
        (Some(_), None) | (None, Some(_)) => Some(format!(
            "JSON transcript {label} timing shape differs: expected={} actual={}",
            timing_shape(expected_seconds),
            timing_shape(actual_seconds)
        )),
    }
}

fn timing_shape(value: Option<f64>) -> &'static str {
    if value.is_some() {
        "present"
    } else {
        "null"
    }
}

fn first_output_difference(
    expected_path: &Path,
    actual_path: &Path,
    expected: &[u8],
    actual: &[u8],
) -> String {
    let expected_text = std::str::from_utf8(expected);
    let actual_text = std::str::from_utf8(actual);
    if let (Ok(expected_text), Ok(actual_text)) = (expected_text, actual_text) {
        for (index, (expected_line, actual_line)) in
            expected_text.lines().zip(actual_text.lines()).enumerate()
        {
            if expected_line != actual_line {
                return format!(
                    "line {} differs: expected {:?}, actual {:?}",
                    index + 1,
                    expected_line,
                    actual_line
                );
            }
        }
    }
    format!(
        "output bytes differ: expected={} ({} bytes) actual={} ({} bytes)",
        expected_path.display(),
        expected.len(),
        actual_path.display(),
        actual.len()
    )
}

fn timestamp_to_seconds(timestamp: &str) -> f64 {
    let normalized = timestamp.replace(',', ".");
    let parts = normalized.split(':').collect::<Vec<_>>();
    match parts.as_slice() {
        [hours, minutes, seconds] => {
            hours.parse::<f64>().unwrap_or(0.0) * 3600.0
                + minutes.parse::<f64>().unwrap_or(0.0) * 60.0
                + seconds.parse::<f64>().unwrap_or(0.0)
        }
        [minutes, seconds] => {
            minutes.parse::<f64>().unwrap_or(0.0) * 60.0 + seconds.parse::<f64>().unwrap_or(0.0)
        }
        _ => 0.0,
    }
}

pub(crate) fn normalize_space(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::OutputFormat;

    #[test]
    fn output_comparison_reports_exact_json_and_missing_outputs() {
        let temp = tempfile::tempdir().expect("tempdir");
        let expected_txt = temp.path().join("expected.txt");
        let actual_txt = temp.path().join("actual.txt");
        let expected_json = temp.path().join("expected.json");
        let actual_json = temp.path().join("actual.json");
        let missing_expected = temp.path().join("missing.srt");
        let actual_srt = temp.path().join("actual.srt");
        fs::write(&expected_txt, "hello\n").expect("expected txt");
        fs::write(&actual_txt, "hello changed\n").expect("actual txt");
        fs::write(&expected_json, "{\n  \"a\": 1\n}\n").expect("expected json");
        fs::write(&actual_json, "{\"a\":1}").expect("actual json");
        fs::write(&actual_srt, "1\n").expect("actual srt");

        let actual_outputs = vec![
            OutputFile {
                format: OutputFormat::Txt,
                path: actual_txt,
            },
            OutputFile {
                format: OutputFormat::Json,
                path: actual_json,
            },
            OutputFile {
                format: OutputFormat::Srt,
                path: actual_srt,
            },
        ];
        let comparisons = compare_expected_outputs(
            &actual_outputs,
            &[
                ExpectedOutputFile {
                    format: OutputFormat::Txt,
                    path: expected_txt,
                    comparison: OutputComparisonMode::Exact,
                    gating: true,
                },
                ExpectedOutputFile {
                    format: OutputFormat::Json,
                    path: expected_json,
                    comparison: OutputComparisonMode::JsonSemantic,
                    gating: true,
                },
                ExpectedOutputFile {
                    format: OutputFormat::Vtt,
                    path: temp.path().join("expected.vtt"),
                    comparison: OutputComparisonMode::Exact,
                    gating: true,
                },
                ExpectedOutputFile {
                    format: OutputFormat::Srt,
                    path: missing_expected,
                    comparison: OutputComparisonMode::Exact,
                    gating: true,
                },
            ],
        )
        .expect("comparison should run");

        assert!(!comparisons[0].passed);
        assert!(comparisons[0]
            .difference
            .as_deref()
            .is_some_and(|difference| difference.contains("line 1 differs")));
        assert!(comparisons[1].passed);
        assert!(!comparisons[2].passed);
        assert!(comparisons[2]
            .difference
            .as_deref()
            .is_some_and(|difference| difference.contains("missing actual")));
        assert!(!comparisons[3].passed);
        assert!(comparisons[3]
            .difference
            .as_deref()
            .is_some_and(|difference| difference.contains("missing expected")));
    }

    #[test]
    fn output_json_semantic_compares_whisperx_transcript_contract() {
        let difference =
            compare_json_output_values(semantic_expected_whisperx_json(), semantic_actual_json());

        assert_eq!(difference, None);
    }

    #[test]
    fn output_json_semantic_fails_changed_word_text() {
        let expected = semantic_expected_whisperx_json();
        let mut actual = semantic_actual_json();
        actual["word_segments"][1]["word"] = serde_json::json!("planet");

        let difference = compare_json_output_values(expected, actual).expect("should differ");

        assert!(difference.contains("JSON transcript word 1 text differs"));
    }

    #[test]
    fn output_json_semantic_fails_word_timing_beyond_tolerance() {
        let expected = semantic_expected_whisperx_json();
        let mut actual = semantic_actual_json();
        actual["word_segments"][0]["start"] = serde_json::json!(0.200);

        let difference = compare_json_output_values(expected, actual).expect("should differ");

        assert!(difference.contains("JSON transcript word 0 start timing differs"));
        assert!(difference.contains("tolerance=0.050s"));
    }

    #[test]
    fn output_json_semantic_fails_segment_timing_beyond_tolerance() {
        let expected = semantic_expected_whisperx_json();
        let mut actual = semantic_actual_json();
        actual["segments"][0]["end"] = serde_json::json!(1.500);

        let difference = compare_json_output_values(expected, actual).expect("should differ");

        assert!(difference.contains("JSON transcript segment 0 end timing differs"));
        assert!(difference.contains("tolerance=0.100s"));
    }

    #[test]
    fn output_json_semantic_fails_char_count_mismatch_when_chars_present() {
        let expected = semantic_expected_whisperx_json();
        let mut actual = semantic_actual_json();
        actual["segments"][0]["chars"] = serde_json::json!([
            {
                "char": "h",
                "start": 0.002,
                "end": 0.098
            }
        ]);

        let difference = compare_json_output_values(expected, actual).expect("should differ");

        assert!(difference.contains("JSON transcript char count differs"));
    }

    fn compare_json_output_values(
        expected: serde_json::Value,
        actual: serde_json::Value,
    ) -> Option<String> {
        let temp = tempfile::tempdir().expect("tempdir");
        let expected_path = temp.path().join("expected.json");
        let actual_path = temp.path().join("actual.json");
        fs::write(
            &expected_path,
            serde_json::to_string(&expected).expect("expected json"),
        )
        .expect("write expected json");
        fs::write(
            &actual_path,
            serde_json::to_string_pretty(&actual).expect("actual json"),
        )
        .expect("write actual json");
        compare_output_json(&expected_path, &actual_path).expect("json comparison")
    }

    fn semantic_expected_whisperx_json() -> serde_json::Value {
        serde_json::json!({
            "language": "en",
            "segments": [
                {
                    "start": 0.0,
                    "end": 1.2,
                    "text": " hello world",
                    "avg_logprob": -0.1,
                    "no_speech_prob": 0.01,
                    "words": [
                        {
                            "word": " hello",
                            "start": 0.0,
                            "end": 0.5,
                            "score": 0.9876
                        },
                        {
                            "word": "world",
                            "start": 0.55,
                            "end": 1.2,
                            "score": 0.902
                        }
                    ],
                    "chars": [
                        {
                            "char": "h",
                            "start": 0.0,
                            "end": 0.1
                        },
                        {
                            "char": "i",
                            "start": null,
                            "end": null
                        }
                    ]
                }
            ],
            "word_segments": [
                {
                    "word": " hello",
                    "start": 0.0,
                    "end": 0.5,
                    "score": 0.9876
                },
                {
                    "word": "world",
                    "start": 0.55,
                    "end": 1.2,
                    "score": 0.902
                }
            ]
        })
    }

    fn semantic_actual_json() -> serde_json::Value {
        serde_json::json!({
            "text": "hello world",
            "source": "sample.wav",
            "language": "en",
            "segments": [
                {
                    "id": 0,
                    "start": 0.004,
                    "end": 1.196,
                    "text": "hello world",
                    "score": 0.95,
                    "words": [
                        {
                            "word": "hello",
                            "start": 0.002,
                            "end": 0.501,
                            "score": 0.987
                        },
                        {
                            "word": " world",
                            "start": 0.552,
                            "end": 1.198,
                            "score": 0.9025
                        }
                    ],
                    "chars": [
                        {
                            "char": "h",
                            "start": 0.002,
                            "end": 0.098
                        },
                        {
                            "char": "i"
                        }
                    ]
                }
            ],
            "word_segments": [
                {
                    "word": "hello",
                    "start": 0.002,
                    "end": 0.501,
                    "score": 0.987
                },
                {
                    "word": " world",
                    "start": 0.552,
                    "end": 1.198,
                    "score": 0.9025
                }
            ]
        })
    }
}
