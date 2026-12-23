//! Output writers for WhisperX JSON, Native JSON, text, SRT, TSV, and VTT files.

use std::fs;
use std::path::Path;

use audio_analysis_transcription::TranscriptionPipelineResponse;
use media_core::{
    format_audacity_labels, format_plain_text, format_srt, format_tsv, format_webvtt,
    TimedTextContract, TimedTextSegmentContract, TranscriptionContract,
};

use crate::config::{NativeWhisperxError, OutputConfig, OutputFile, OutputFormat, SubtitleConfig};
use crate::timed_text::timed_text_error;
use crate::transcript_contract::TranscriptionContractExt;
use crate::transcription_to_timed_text;

pub(crate) fn write_outputs(
    response: &TranscriptionPipelineResponse,
    output: &OutputConfig,
) -> Result<Vec<OutputFile>, NativeWhisperxError> {
    write_outputs_with_options(response, output, false)
}

pub(crate) fn write_outputs_with_options(
    response: &TranscriptionPipelineResponse,
    output: &OutputConfig,
    return_char_alignments: bool,
) -> Result<Vec<OutputFile>, NativeWhisperxError> {
    let Some(output_dir) = &output.output_dir else {
        return Ok(Vec::new());
    };
    fs::create_dir_all(output_dir)?;
    let basename = output
        .basename
        .clone()
        .or_else(|| {
            response
                .transcript
                .source
                .as_ref()
                .and_then(source_basename)
        })
        .unwrap_or_else(|| "transcript".to_string());

    output
        .formats
        .iter()
        .copied()
        .flat_map(expand_output_format)
        .map(|format| {
            let path = output_dir.join(format!("{basename}.{}", format.extension()));
            let contents = render_output(response, format, output, return_char_alignments)?;
            fs::write(&path, contents)?;
            Ok(OutputFile { format, path })
        })
        .collect()
}

fn render_output(
    response: &TranscriptionPipelineResponse,
    format: OutputFormat,
    output: &OutputConfig,
    return_char_alignments: bool,
) -> Result<String, NativeWhisperxError> {
    render_transcript_output(&response.transcript, format, output, return_char_alignments)
}

pub(crate) fn render_transcript_output(
    transcript: &TranscriptionContract,
    format: OutputFormat,
    output: &OutputConfig,
    return_char_alignments: bool,
) -> Result<String, NativeWhisperxError> {
    match format {
        OutputFormat::All => Err(NativeWhisperxError::InvalidConfig(
            "internal error: all output format must be expanded before rendering".to_string(),
        )),
        OutputFormat::Json if output.pretty_json => Ok(serde_json::to_string_pretty(
            &whisperx_json_value(transcript, return_char_alignments),
        )?),
        OutputFormat::Json => Ok(serde_json::to_string(&whisperx_json_value(
            transcript,
            return_char_alignments,
        ))?),
        OutputFormat::NativeJson if output.pretty_json => {
            Ok(serde_json::to_string_pretty(transcript)?)
        }
        OutputFormat::NativeJson => Ok(serde_json::to_string(transcript)?),
        OutputFormat::Srt => {
            let timed_text = whisperx_subtitle_timed_text(transcript, &output.subtitles)?;
            format_srt(&timed_text).map_err(timed_text_error)
        }
        OutputFormat::Vtt => {
            let timed_text = whisperx_subtitle_timed_text(transcript, &output.subtitles)?;
            format_webvtt(&timed_text).map_err(timed_text_error)
        }
        OutputFormat::Txt => {
            let timed_text = speaker_decorated_timed_text(transcript, "plain text")?;
            Ok(format_plain_text(&timed_text))
        }
        OutputFormat::Tsv => {
            let timed_text = transcription_to_timed_text(transcript)?;
            format_tsv(&timed_text).map_err(timed_text_error)
        }
        OutputFormat::Audacity => {
            let timed_text = speaker_decorated_timed_text(transcript, "Audacity")?;
            format_audacity_labels(&timed_text).map_err(timed_text_error)
        }
    }
}

/// The WhisperX JSON document (`--format json`) for a transcript.
pub fn whisperx_json_value(
    transcript: &TranscriptionContract,
    return_char_alignments: bool,
) -> serde_json::Value {
    let mut object = serde_json::Map::new();
    object.insert(
        "text".to_string(),
        serde_json::Value::String(transcript.text_or_joined()),
    );
    if let Some(language) = &transcript.language {
        object.insert(
            "language".to_string(),
            serde_json::Value::String(language.clone()),
        );
    }
    if let Some(source) = &transcript.source {
        object.insert(
            "source".to_string(),
            serde_json::Value::String(source.clone()),
        );
    }

    let segments = transcript
        .segments
        .iter()
        .map(|segment| whisperx_segment_value(segment, return_char_alignments))
        .collect::<Vec<_>>();
    let words = transcript
        .segments
        .iter()
        .flat_map(|segment| segment.words().iter())
        .map(whisperx_word_value)
        .collect::<Vec<_>>();

    object.insert("segments".to_string(), serde_json::Value::Array(segments));
    object.insert("word_segments".to_string(), serde_json::Value::Array(words));
    serde_json::Value::Object(object)
}

fn whisperx_segment_value(
    segment: &media_core::TranscriptSegmentContract,
    return_char_alignments: bool,
) -> serde_json::Value {
    let mut object = serde_json::Map::new();
    object.insert("id".to_string(), serde_json::Value::from(segment.index));
    insert_seconds(&mut object, "start", segment.start_seconds());
    insert_seconds(&mut object, "end", segment.end_seconds());
    object.insert(
        "text".to_string(),
        serde_json::Value::String(segment.text.clone()),
    );
    if let Some(speaker) = &segment.speaker {
        object.insert(
            "speaker".to_string(),
            serde_json::Value::String(speaker.clone()),
        );
    }
    if let Some(confidence) = segment.confidence() {
        object.insert("score".to_string(), serde_json::Value::from(confidence));
    }
    if !segment.words().is_empty() {
        object.insert(
            "words".to_string(),
            serde_json::Value::Array(segment.words().iter().map(whisperx_word_value).collect()),
        );
    }
    if return_char_alignments && !segment.chars().is_empty() {
        object.insert(
            "chars".to_string(),
            serde_json::Value::Array(segment.chars().iter().map(whisperx_char_value).collect()),
        );
    }
    serde_json::Value::Object(object)
}

fn whisperx_word_value(word: &media_core::TranscriptWordContract) -> serde_json::Value {
    let mut object = serde_json::Map::new();
    object.insert(
        "word".to_string(),
        serde_json::Value::String(word.text.clone()),
    );
    insert_seconds(&mut object, "start", word.start_seconds());
    insert_seconds(&mut object, "end", word.end_seconds());
    if let Some(confidence) = word.confidence() {
        object.insert("score".to_string(), serde_json::Value::from(confidence));
    }
    if let Some(speaker) = &word.speaker {
        object.insert(
            "speaker".to_string(),
            serde_json::Value::String(speaker.clone()),
        );
    }
    serde_json::Value::Object(object)
}

fn whisperx_char_value(character: &media_core::TranscriptCharContract) -> serde_json::Value {
    let mut object = serde_json::Map::new();
    object.insert(
        "char".to_string(),
        serde_json::Value::String(character.character.clone()),
    );
    insert_seconds(&mut object, "start", character.start_seconds());
    insert_seconds(&mut object, "end", character.end_seconds());
    if let Some(confidence) = character.confidence() {
        object.insert("score".to_string(), serde_json::Value::from(confidence));
    }
    serde_json::Value::Object(object)
}

fn insert_seconds(
    object: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    value: Option<f64>,
) {
    if let Some(value) = value {
        object.insert(key.to_string(), serde_json::Value::from(value));
    }
}

pub(crate) fn expand_output_format(format: OutputFormat) -> Vec<OutputFormat> {
    match format {
        OutputFormat::All => vec![
            OutputFormat::Txt,
            OutputFormat::Vtt,
            OutputFormat::Srt,
            OutputFormat::Tsv,
            OutputFormat::Audacity,
            OutputFormat::Json,
        ],
        other => vec![other],
    }
}

fn whisperx_subtitle_timed_text(
    transcript: &TranscriptionContract,
    subtitles: &SubtitleConfig,
) -> Result<TimedTextContract, NativeWhisperxError> {
    let segments = subtitle_cues(transcript, subtitles)
        .into_iter()
        .enumerate()
        .map(|(index, cue)| {
            TimedTextSegmentContract::new(index as u64, cue.text)
                .with_time_range(Some(cue.start), Some(cue.end))
                .map_err(timed_text_error)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut timed_text = TimedTextContract::new(segments);
    timed_text.language = transcript.language.clone();
    timed_text.source = transcript.source.clone();
    Ok(timed_text)
}

fn speaker_decorated_timed_text(
    transcript: &TranscriptionContract,
    format: &str,
) -> Result<TimedTextContract, NativeWhisperxError> {
    let mut timed_text = transcription_to_timed_text(transcript)?;
    for segment in &mut timed_text.segments {
        let text = segment.text.trim();
        segment.text = match (&segment.speaker, format) {
            (Some(speaker), "plain text") => format!("[{speaker}]: {text}"),
            (Some(speaker), "Audacity") => format!("[[{speaker}]]{text}"),
            _ => text.to_string(),
        };
    }
    Ok(timed_text)
}

#[derive(Debug, Clone)]
struct SubtitleCue {
    start: f64,
    end: f64,
    text: String,
}

#[derive(Debug, Clone)]
struct SubtitleTiming {
    word: String,
    start: Option<f64>,
    end: Option<f64>,
}

fn subtitle_cues(
    transcript: &TranscriptionContract,
    subtitles: &SubtitleConfig,
) -> Vec<SubtitleCue> {
    let mut cues = Vec::new();
    let mut cursor = 0;
    while cursor < transcript.segments.len() {
        let segment = &transcript.segments[cursor];
        if segment.words().is_empty() {
            let start = segment.start_seconds().unwrap_or(0.0);
            let end = segment.end_seconds().unwrap_or(start).max(start);
            let mut text = segment.text.trim().replace("-->", "->");
            if let Some(speaker) = &segment.speaker {
                text = format!("[{speaker}]: {text}");
            }
            cues.push(SubtitleCue { start, end, text });
            cursor += 1;
        } else {
            // Keep existing word-level grouping within contiguous aligned runs.
            // A manually corrected unaligned segment is an explicit boundary.
            let first = cursor;
            while cursor < transcript.segments.len()
                && !transcript.segments[cursor].words().is_empty()
            {
                cursor += 1;
            }
            cues.extend(subtitle_word_cues(
                transcript,
                &transcript.segments[first..cursor],
                subtitles,
            ));
        }
    }
    cues
}

fn subtitle_word_cues(
    transcript: &TranscriptionContract,
    segments: &[media_core::TranscriptSegmentContract],
    subtitles: &SubtitleConfig,
) -> Vec<SubtitleCue> {
    let mut cues = Vec::new();
    let raw_max_line_width = subtitles.max_line_width;
    let max_line_count = subtitles.max_line_count;
    let max_line_width = raw_max_line_width.unwrap_or(1000);
    let preserve_segments = max_line_count.is_none() || raw_max_line_width.is_none();

    let mut line_len = 0usize;
    let mut line_count = 1usize;
    let mut subtitle = Vec::<SubtitleTiming>::new();
    let mut times = Vec::<(f64, f64, Option<String>)>::new();
    let mut last = segments
        .first()
        .and_then(|segment| segment.start_seconds())
        .unwrap_or(0.0);

    for segment in segments {
        for (word_index, original_timing) in segment.words().iter().enumerate() {
            let mut timing = SubtitleTiming {
                word: original_timing.text.clone(),
                start: original_timing.start_seconds(),
                end: original_timing.end_seconds(),
            };
            let long_pause = if preserve_segments {
                false
            } else {
                timing.start.is_some_and(|start| start - last > 3.0)
            };
            let has_room = line_len + timing.word.chars().count() <= max_line_width;
            let seg_break = word_index == 0 && !subtitle.is_empty() && preserve_segments;
            if line_len > 0 && has_room && !long_pause && !seg_break {
                line_len += timing.word.chars().count();
            } else {
                timing.word = timing.word.trim().to_string();
                if (!subtitle.is_empty()
                    && max_line_count.is_some()
                    && (long_pause || line_count >= max_line_count.unwrap_or(0)))
                    || seg_break
                {
                    push_subtitle_cues(transcript, subtitles, &subtitle, &times, &mut cues);
                    subtitle.clear();
                    times.clear();
                    line_count = 1;
                } else if line_len > 0 {
                    line_count += 1;
                    timing.word = format!("\n{}", timing.word);
                }
                line_len = timing.word.trim().chars().count();
            }
            subtitle.push(timing);
            times.push((
                segment.start_seconds().unwrap_or(0.0),
                segment
                    .end_seconds()
                    .unwrap_or_else(|| segment.start_seconds().unwrap_or(0.0)),
                segment.speaker.clone(),
            ));
            if let Some(start) = original_timing.start_seconds() {
                last = start;
            }
        }
    }
    if !subtitle.is_empty() {
        push_subtitle_cues(transcript, subtitles, &subtitle, &times, &mut cues);
    }
    cues
}

fn push_subtitle_cues(
    transcript: &TranscriptionContract,
    subtitles: &SubtitleConfig,
    subtitle: &[SubtitleTiming],
    times: &[(f64, f64, Option<String>)],
    cues: &mut Vec<SubtitleCue>,
) {
    let Some((fallback_start, fallback_end, speaker)) = times.first() else {
        return;
    };
    let word_starts = subtitle.iter().filter_map(|word| word.start);
    let word_ends = subtitle.iter().filter_map(|word| word.end);
    let start = word_starts.reduce(f64::min).unwrap_or(*fallback_start);
    let end = word_ends.reduce(f64::max).unwrap_or(*fallback_end);
    let prefix = speaker
        .as_ref()
        .map(|speaker| format!("[{speaker}]: "))
        .unwrap_or_default();
    let subtitle_text = subtitle_text_for_language(transcript, subtitle);
    let has_timing = subtitle.iter().any(|word| word.start.is_some());

    if subtitles.highlight_words && has_timing {
        let mut last = rounded_subtitle_seconds(start);
        let all_words = subtitle
            .iter()
            .map(|timing| timing.word.clone())
            .collect::<Vec<_>>();
        for (index, timing) in subtitle.iter().enumerate() {
            let (Some(word_start), Some(word_end)) = (timing.start, timing.end) else {
                continue;
            };
            let rounded_start = rounded_subtitle_seconds(word_start);
            let rounded_end = rounded_subtitle_seconds(word_end);
            if last != rounded_start {
                cues.push(SubtitleCue {
                    start: last,
                    end: word_start,
                    text: format!("{prefix}{subtitle_text}"),
                });
            }
            cues.push(SubtitleCue {
                start: word_start,
                end: word_end,
                text: format!(
                    "{prefix}{}",
                    all_words
                        .iter()
                        .enumerate()
                        .map(|(word_index, word)| {
                            if word_index == index {
                                underline_word_preserving_leading_space(word)
                            } else {
                                word.clone()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
            });
            last = rounded_end;
        }
    } else {
        cues.push(SubtitleCue {
            start,
            end,
            text: format!("{prefix}{subtitle_text}"),
        });
    }
}

fn subtitle_text_for_language(
    transcript: &TranscriptionContract,
    subtitle: &[SubtitleTiming],
) -> String {
    let words = subtitle
        .iter()
        .map(|timing| timing.word.clone())
        .collect::<Vec<_>>();
    if transcript
        .language
        .as_deref()
        .is_some_and(|language| matches!(language, "ja" | "zh"))
    {
        words.join("")
    } else {
        words.join(" ")
    }
}

fn underline_word_preserving_leading_space(word: &str) -> String {
    let leading_bytes = word
        .char_indices()
        .find(|(_, character)| !character.is_whitespace())
        .map(|(index, _)| index)
        .unwrap_or(word.len());
    let (leading, rest) = word.split_at(leading_bytes);
    format!("{leading}<u>{rest}</u>")
}

fn rounded_subtitle_seconds(seconds: f64) -> f64 {
    (seconds.max(0.0) * 1_000.0).round() / 1_000.0
}

fn source_basename(source: &String) -> Option<String> {
    Path::new(source)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(|stem| stem.to_string())
        .filter(|stem| !stem.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SegmentResolution;
    use crate::translation::import_whisperx_json;

    const WHISPERX_SAMPLE: &[u8] =
        include_bytes!("../../../tests/fixtures/whisperx-parity-sample.json");

    #[test]
    fn writes_requested_outputs() {
        let response = fixture_response_with_chars();
        let temp = tempfile::tempdir().expect("tempdir");
        let files = write_outputs_with_options(
            &response,
            &OutputConfig {
                output_dir: Some(temp.path().to_path_buf()),
                formats: vec![
                    OutputFormat::Json,
                    OutputFormat::NativeJson,
                    OutputFormat::Srt,
                    OutputFormat::Vtt,
                    OutputFormat::Txt,
                    OutputFormat::Tsv,
                    OutputFormat::Audacity,
                ],
                basename: Some("sample".to_string()),
                pretty_json: true,
                subtitles: SubtitleConfig::default(),
            },
            true,
        )
        .expect("outputs should write");

        assert_eq!(files.len(), 7);
        let json_path = temp.path().join("sample.json");
        let native_json_path = temp.path().join("sample.native.json");
        let srt_path = temp.path().join("sample.srt");
        let vtt_path = temp.path().join("sample.vtt");
        let txt_path = temp.path().join("sample.txt");
        let tsv_path = temp.path().join("sample.tsv");
        let aud_path = temp.path().join("sample.aud");
        assert!(json_path.is_file());
        assert!(native_json_path.is_file());
        assert!(srt_path.is_file());
        assert!(vtt_path.is_file());
        assert!(txt_path.is_file());
        assert!(tsv_path.is_file());
        assert!(aud_path.is_file());

        let whisperx_json: serde_json::Value =
            serde_json::from_slice(&fs::read(json_path).expect("json"))
                .expect("valid whisperx json");
        assert!(whisperx_json.get("segments").is_some());
        assert!(whisperx_json.get("word_segments").is_some());
        assert!(whisperx_json["segments"][0].get("start").is_some());
        assert!(whisperx_json["segments"][0].get("end").is_some());
        assert!(whisperx_json["segments"][0].get("startSeconds").is_none());
        assert_eq!(whisperx_json["segments"][0]["chars"][0]["char"], "h");

        let native_json: serde_json::Value =
            serde_json::from_slice(&fs::read(native_json_path).expect("native json"))
                .expect("valid native json");
        assert!(native_json["segments"][0].get("startSeconds").is_some());
        assert!(native_json["segments"][0].get("chars").is_some());

        let txt = fs::read_to_string(txt_path).expect("txt");
        assert_eq!(
            txt,
            "[SPEAKER_00]: hello world\n[SPEAKER_01]: second speaker\n"
        );
        let srt = fs::read_to_string(srt_path).expect("srt");
        assert_eq!(
            srt,
            "1\n00:00:00,000 --> 00:00:01,100\n[SPEAKER_00]: hello world\n\n2\n00:00:01,350 --> 00:00:02,350\n[SPEAKER_01]: second speaker\n\n"
        );
        let vtt = fs::read_to_string(vtt_path).expect("vtt");
        assert_eq!(
            vtt,
            "WEBVTT\n\n00:00.000 --> 00:01.100\n[SPEAKER_00]: hello world\n\n00:01.350 --> 00:02.350\n[SPEAKER_01]: second speaker\n\n"
        );
        let tsv = fs::read_to_string(tsv_path).expect("tsv");
        assert_eq!(
            tsv,
            "start\tend\ttext\n0\t1200\thello world\n1350\t2400\tsecond speaker\n"
        );
        let aud = fs::read_to_string(aud_path).expect("aud");
        assert_eq!(
            aud,
            "0\t1.2\t[[SPEAKER_00]]hello world\n1.35\t2.4\t[[SPEAKER_01]]second speaker\n"
        );
    }

    #[test]
    fn automatic_selection_report_metadata_does_not_change_transcript_outputs() {
        let base = fixture_response_with_chars();
        let mut with_selection_metadata = base.clone();
        with_selection_metadata.diagnostics.extend([
            "automaticWorkflowSelectionVadMode=automatic".to_string(),
            "automaticWorkflowSelectionVadModelId=pyannote/segmentation-3.0".to_string(),
            "automaticWorkflowSelectionVadResourceSource=model-dir".to_string(),
            "automaticWorkflowSelectionDiarizationMode=automatic".to_string(),
            "automaticWorkflowSelectionDiarizationModelId=pyannote/speaker-diarization-community-1"
                .to_string(),
            "automaticWorkflowSelectionDiarizationResourceSource=model-dir".to_string(),
        ]);
        let output = OutputConfig {
            pretty_json: true,
            ..OutputConfig::default()
        };

        for format in [
            OutputFormat::Json,
            OutputFormat::NativeJson,
            OutputFormat::Srt,
            OutputFormat::Vtt,
            OutputFormat::Txt,
            OutputFormat::Tsv,
            OutputFormat::Audacity,
        ] {
            let expected = render_output(&base, format, &output, true)
                .expect("base transcript output should render");
            let actual = render_output(&with_selection_metadata, format, &output, true)
                .expect("metadata transcript output should render");
            assert_eq!(
                actual, expected,
                "{format:?} transcript output should not include selection report metadata"
            );
        }
    }

    #[test]
    fn all_format_writes_whisperx_compatible_set_without_native_json() {
        let response = fixture_response_with_chars();
        let temp = tempfile::tempdir().expect("tempdir");
        write_outputs_with_options(
            &response,
            &OutputConfig {
                output_dir: Some(temp.path().to_path_buf()),
                formats: vec![OutputFormat::All],
                basename: Some("sample".to_string()),
                pretty_json: true,
                subtitles: SubtitleConfig::default(),
            },
            true,
        )
        .expect("outputs should write");

        let mut names = fs::read_dir(temp.path())
            .expect("read output dir")
            .map(|entry| {
                entry
                    .expect("dir entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect::<Vec<_>>();
        names.sort();
        assert_eq!(
            names,
            vec![
                "sample.aud",
                "sample.json",
                "sample.srt",
                "sample.tsv",
                "sample.txt",
                "sample.vtt",
            ]
        );
    }

    #[test]
    fn output_stems_keep_multi_input_writes_collision_safe() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut first = fixture_response_with_chars();
        first.transcript.source = Some("audio/first-input.wav".to_string());
        let mut second = fixture_response_with_chars();
        second.transcript.source = Some("audio/second-input.wav".to_string());
        let output = OutputConfig {
            output_dir: Some(temp.path().to_path_buf()),
            formats: vec![OutputFormat::All],
            basename: None,
            pretty_json: true,
            subtitles: SubtitleConfig::default(),
        };

        write_outputs_with_options(&first, &output, true).expect("first outputs should write");
        write_outputs_with_options(&second, &output, true).expect("second outputs should write");

        let mut names = fs::read_dir(temp.path())
            .expect("read output dir")
            .map(|entry| {
                entry
                    .expect("dir entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect::<Vec<_>>();
        names.sort();

        assert_eq!(
            names,
            vec![
                "first-input.aud",
                "first-input.json",
                "first-input.srt",
                "first-input.tsv",
                "first-input.txt",
                "first-input.vtt",
                "second-input.aud",
                "second-input.json",
                "second-input.srt",
                "second-input.tsv",
                "second-input.txt",
                "second-input.vtt",
            ]
        );
    }

    #[test]
    fn txt_writes_each_segment_without_speakers() {
        let mut response = fixture_response_with_chars();
        for segment in &mut response.transcript.segments {
            segment.speaker = None;
        }
        let temp = tempfile::tempdir().expect("tempdir");
        write_outputs(
            &response,
            &OutputConfig {
                output_dir: Some(temp.path().to_path_buf()),
                formats: vec![OutputFormat::Txt],
                basename: Some("sample".to_string()),
                ..OutputConfig::default()
            },
        )
        .expect("txt should write");

        let txt = fs::read_to_string(temp.path().join("sample.txt")).expect("txt");
        assert_eq!(txt, "hello world\nsecond speaker\n");
    }

    #[test]
    fn tsv_includes_header_and_replaces_tabs() {
        let mut response = fixture_response_with_chars();
        response.transcript.segments[0].text = " hello\tworld ".to_string();
        let temp = tempfile::tempdir().expect("tempdir");
        write_outputs(
            &response,
            &OutputConfig {
                output_dir: Some(temp.path().to_path_buf()),
                formats: vec![OutputFormat::Tsv],
                basename: Some("sample".to_string()),
                ..OutputConfig::default()
            },
        )
        .expect("tsv should write");

        let tsv = fs::read_to_string(temp.path().join("sample.tsv")).expect("tsv");
        assert!(tsv.starts_with("start\tend\ttext\n"));
        assert!(tsv.contains("0\t1200\thello world\n"));
    }

    #[test]
    fn subtitle_options_highlight_and_wrap_text() {
        let response = fixture_response_with_chars();
        let temp = tempfile::tempdir().expect("tempdir");
        write_outputs(
            &response,
            &OutputConfig {
                output_dir: Some(temp.path().to_path_buf()),
                formats: vec![OutputFormat::Srt, OutputFormat::Vtt],
                basename: Some("sample".to_string()),
                pretty_json: true,
                subtitles: SubtitleConfig {
                    max_line_width: Some(8),
                    max_line_count: None,
                    highlight_words: true,
                    segment_resolution: SegmentResolution::Sentence,
                },
            },
        )
        .expect("subtitles should write");

        let srt = fs::read_to_string(temp.path().join("sample.srt")).expect("srt");
        assert!(srt.contains("<u>hello</u>"));
        assert!(srt.contains("[SPEAKER_00]: <u>hello</u> \nworld"));
        assert!(srt.contains("[SPEAKER_00]: hello \n<u>world</u>"));
        let vtt = fs::read_to_string(temp.path().join("sample.vtt")).expect("vtt");
        assert!(vtt.contains("<u>hello</u>"));
    }

    #[test]
    fn subtitle_max_line_count_merges_overflow() {
        let response = fixture_response_with_chars();
        let temp = tempfile::tempdir().expect("tempdir");
        write_outputs(
            &response,
            &OutputConfig {
                output_dir: Some(temp.path().to_path_buf()),
                formats: vec![OutputFormat::Srt],
                basename: Some("sample".to_string()),
                pretty_json: true,
                subtitles: SubtitleConfig {
                    max_line_width: Some(8),
                    max_line_count: Some(1),
                    highlight_words: false,
                    segment_resolution: SegmentResolution::Sentence,
                },
            },
        )
        .expect("subtitles should write");

        let srt = fs::read_to_string(temp.path().join("sample.srt")).expect("srt");
        assert!(srt.contains("[SPEAKER_00]: hello\n\n2"));
        assert!(srt.contains("[SPEAKER_00]: world\n\n3"));
        assert!(srt.contains("[SPEAKER_01]: second\n\n4"));
        assert!(srt.contains("[SPEAKER_01]: speaker\n\n"));
    }

    #[test]
    fn subtitle_word_cues_join_languages_without_spaces() {
        let mut response = fixture_response_with_chars();
        response.transcript.language = Some("ja".to_string());
        response.transcript.segments[0].speaker = None;
        let temp = tempfile::tempdir().expect("tempdir");
        write_outputs(
            &response,
            &OutputConfig {
                output_dir: Some(temp.path().to_path_buf()),
                formats: vec![OutputFormat::Srt],
                basename: Some("sample".to_string()),
                pretty_json: true,
                subtitles: SubtitleConfig::default(),
            },
        )
        .expect("subtitles should write");

        let srt = fs::read_to_string(temp.path().join("sample.srt")).expect("srt");
        assert!(srt.contains("helloworld"));
    }

    #[test]
    fn whisperx_json_omits_chars_when_not_requested() {
        let mut transcript = import_whisperx_json(WHISPERX_SAMPLE).expect("fixture should import");
        transcript.segments[0]
            .push_char(
                media_core::TranscriptCharContract::new("h")
                    .with_time_range(Some(0.0), Some(0.1))
                    .expect("valid char timing")
                    .with_confidence(Some(0.9))
                    .expect("valid char confidence"),
            )
            .expect("char should fit segment");

        let without_chars = whisperx_json_value(&transcript, false);
        let with_chars = whisperx_json_value(&transcript, true);

        assert!(without_chars["segments"][0].get("chars").is_none());
        assert!(with_chars["segments"][0].get("chars").is_some());
    }

    fn fixture_response_with_chars() -> TranscriptionPipelineResponse {
        let mut transcript = import_whisperx_json(WHISPERX_SAMPLE).expect("fixture should import");
        transcript.segments[0]
            .push_char(
                media_core::TranscriptCharContract::new("h")
                    .with_time_range(Some(0.0), Some(0.1))
                    .expect("valid char timing")
                    .with_confidence(Some(0.9))
                    .expect("valid char confidence"),
            )
            .expect("char should fit segment");
        TranscriptionPipelineResponse {
            accepted: true,
            operation: "audio.transcription.transcribe".to_string(),
            provider: "fixture".to_string(),
            model_id: "fixture".to_string(),
            transcript,
            vad_segments: Vec::new(),
            alignment: None,
            diarization: None,
            artifacts: Vec::new(),
            diagnostics: Vec::new(),
        }
    }
}
