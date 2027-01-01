# native-whisperx

Reusable workflow library for composing `moritzbrantner-*` transcription,
alignment, diarization, and transcript crates into a WhisperX-style pipeline.

This crate owns workflow configuration, output placement, and WhisperX output
policy. Reusable audio, timed-text rendering, model-runtime, and speaker
primitives remain in their canonical lower-level crates.

## Release Role

`native-whisperx` is the library crate for Workflow Composition APIs. It is
published before `native-whisperx-cli`. After that manual release order, Cargo
users install the CLI package with:

```bash
cargo install native-whisperx-cli
```

The installed terminal command is `native-whisperx`.

## Workflow Surface

The crate composes native transcription, default wav2vec2 alignment, optional
speaker diarization, optional segment-level post-ASR translation, and output
writing. The user-facing parity target is the Python WhisperX CLI. Delegated
features remain delegated where the repository has not yet replaced them with a
Rust-Native Parity path.

Embedding applications should start with `NativeWhisperxConfig` and the
`run*` entrypoints. They return `NativeWhisperxReport`, whose stable product
surface contains the canonical `TranscriptionContract`, product provenance and
performance facts, diagnostics, selected-workflow facts, VAD spans, and output
files. Pipeline requests, pipeline responses, Candle runtime options, and media
probe inventories are deliberately implementation details.

Pre-1.0 migration: replace `report.response.transcript` with
`report.transcript`, `report.response.diagnostics` with `report.diagnostics`,
and read provider/model identity from `report.provenance`. Callers that
intentionally build `audio-analysis-transcription` pipelines must depend on
that crate directly instead of importing its DTOs through `native-whisperx`.

The old convenience imports are intentionally unavailable:

```compile_fail
use native_whisperx::TranscriptionPipelineRequest;
```

```compile_fail
use native_whisperx::TranscriptionPipelineResponse;
```

```compile_fail
use native_whisperx::CandleWhisperComputeType;
```

Direct building-block use remains available from its owning crate:

```ignore
use audio_analysis_transcription::TranscriptionPipelineResponse;
```

## Timed-Text Output

`transcription_to_timed_text` converts the current canonical
`TranscriptionContract` into foundation-owned `media_core::TimedTextContract`
without making foundation depend on Native WhisperX or NLP. Native WhisperX
maps its speaker decoration, line wrapping, word highlighting, language joining,
and subtitle defaults into neutral timed-text cues. `media-core` then performs
the generic SRT, WebVTT, plain-text, TSV, and Audacity rendering.

Format selection, basenames, collision handling, Input-Local Output, actual file
placement, WhisperX JSON serialization, and parity fixtures remain product
policy in this crate.

Default `json` output is WhisperX JSON. Use `native-json` through the CLI when
you need the Rust transcript contract shape.

Installing the CLI package does not make transcription resources available.
Model bundles, cache entries, CUDA, Python WhisperX compatibility resources,
and gated Hugging Face assets are resolved by the invoked workflow. Python
WhisperX resources are used only by explicit Parity Harness workflows.

## Feature Flags

| Feature | Purpose |
| --- | --- |
| `native` | Native Candle Whisper and wav2vec2 alignment composition. Enabled by default. |
| `translation` | Helsinki-NLP OPUS-MT/Marian post-ASR segment translation and the curated planning/runtime surface. Enabled by default. |
| `cuda` | CUDA-backed Candle execution for hosts with a local CUDA toolchain. |
| `metal` | Apple Metal-backed Candle execution on macOS (ASR, alignment and translation). Compile-checked in CI; no recorded inference evidence yet. |
| `media-decode` | FFmpeg-backed finite non-WAV media/container decode through the audio I/O crate. Enabled by default. |
| `diarization` | Heuristic speaker diarization composition. |
| `onnx-diarization` | Explicit ONNX speaker embedding diarization path. |
| `pyannote-diarization` | Native pyannote community diarization bundle path. Enabled by default for Automatic Workflow Selection, with runtime resources resolved lazily. |
| `silero-vad` | Explicit Silero ONNX VAD path. |
| `pyannote-vad` | Native pyannote ONNX VAD path. Enabled by default for Automatic Workflow Selection, with runtime resources resolved lazily. |
| `whisperx-compat` | Explicit Python WhisperX oracle and parity checks only. |

Normal `run`, selected-media, controlled, and batch workflows reject
`AsrProvider::ExternalWhisperX` regardless of the feature set. Native workflows
never spawn Python WhisperX and unsupported native combinations name the actual
limitation rather than recommending Python fallback.

The non-default `whisperx-compat` feature gates `run_whisperx_oracle`, comparison,
preflight, golden generation, and parity benchmarks. Disabled oracle entrypoints
return a feature-disabled error before spawning a process. Oracle settings use
`WhisperxOracleConfig`; `ExternalWhisperxConfig` remains a deprecated alias.
Legacy provider values and serialized settings remain readable for migration,
without enabling product execution. See
[`docs/python-oracle-migration.md`](../../docs/python-oracle-migration.md).

Default library and CLI packaging includes translation plus the pyannote VAD
and pyannote diarization code paths required by automatic native `--diarize`.
Enabling the translation code does not start translation or resolve a model:
`TranslationConfig::default()` remains disabled, and resources are accessed
only when a configured workflow uses them. Default builds do not bundle models
or eagerly access Hugging Face credentials, ONNX Runtime dynamic-library
configuration, CUDA, Python WhisperX, or parity resources.

Builds using `--no-default-features` remain supported and translation-free.
Minimal embedding applications can explicitly enable only `translation` or the
other feature rows they need.

## Translation Planning and Immutable Results

`CuratedLanguage` contains English (`en`), German (`de`), French (`fr`),
Spanish (`es`), Italian (`it`), Portuguese (`pt`), Dutch (`nl`), and Polish
(`pl`). `TranslationPlan::new` and `TranslationPlan::from_language_codes`
choose a deterministic plan for every distinct ordered pair. A validated model
pair produces `TranslationPlanProvenance::Direct`; otherwise the plan records
two ordered legs through English as
`TranslationPlanProvenance::PivotTranslation`.

The advanced `translate_transcription` adapter borrows an existing
`audio_analysis_transcription::TranscriptionPipelineResponse` and returns a separate
`TranslatedTranscriptionResult`. The source response is never mutated, so its
text, detected language, segment boundaries, word and character timings,
diagnostics, and metadata remain available even when translation fails. The
translated result keeps segment timing and ordered model provenance separately;
source-language word and character alignments are not copied onto target text.
The same path handles plain OCR through `translate_timed_text`. Direct and pivot
plans borrow the source text until a provider replaces it and build the result
once, after the last leg. Adding source word or character alignments does not
increase the executor's allocation volume. The `translation_allocations` test
compares identical input text with and without alignments using a local echo
provider, excluding model loading and inference.

Use `translate_transcription_with_control` for progress and cooperative
cancellation at translation-leg and segment boundaries.

`TranslationConfig` is a library-owned type, independent from CLI argument
types. `model_bundle` selects an explicit local bundle. `model_dir` selects an
application-owned model/cache root, and `model_cache_only` is a hard
no-download control: missing assets fail model resolution. CLI flags map into
this type, but embedding applications configure it directly.

Embedding applications can execute those plans natively by constructing
`NativeOpusMtTranslationProvider` from
`NativeOpusMtTranslationProviderConfig`. The provider resolves every direct or
Pivot Translation leg by its canonical plan model ID, uses the configured
application model/cache directory and Candle device preference, downloads
missing Hugging Face assets unless `model_cache_only` is set, and reuses loaded
models. With `translate_transcription_with_control`, resolution, download,
load, reuse, and ordered-leg facts use the public Transcription Progress Stream.
`TaskProgress` events give the finished share of transcription, alignment,
built-in speaker detection and translation. Consumers must not assume that every
task reports it: decoding, VAD, downloads and pyannote diarization do not.

Native plan execution never mutates the borrowed source pipeline response,
including when resolution, loading, or inference fails. Cancellation is
cooperative: it is observed before and after each model preparation and at
every leg and segment boundary. An in-progress model download, model load, or
segment inference completes before the next safe cancellation boundary.

## Finite Media Inputs

Default builds include finite media decode support. WAV files continue to use
the native WAV reader path. Non-WAV finite media files route through the
FFmpeg-backed media decode path when the required runtime tools are installed.

The guaranteed finite input set is `wav`, `mp3`, `m4a`, `aac`, `flac`, `ogg`,
`opus`, `mp4`, `mov`, `mkv`, and `webm`. Other FFmpeg-decodable files may work
on a best-effort basis, but they are not part of the guaranteed support set.
Video files are transcribed from the selected/default audio track only; video
frames are not analyzed.

Embedding callers select a specific container audio stream with the additive
`SelectedMediaInput` type and the `run_selected_media*` or
`run_many_selected_media*` entrypoints. Its `audio_track` is a zero-based
ordinal among audio streams, equivalent to FFmpeg `0:a:N`; it is deliberately
not a global container stream index. A video-only container therefore returns
the product-owned `SelectedMediaErrorReason::NoAudioStreams` selection failure
with a `SelectedMediaStreamInventory`, rather than treating global video stream
zero as audio track zero.

`InputSource` remains exactly `Path | Samples`. Adding a selected-media variant
would break downstream exhaustive matches and change the legacy config schema,
so stream selection is represented separately. Existing `NativeWhisperxConfig`
serialization remains unchanged, while selected-media entrypoints layer the
separate ordinal onto a config whose input is `InputSource::Path`.

All selected-media entrypoints return the additive, non-exhaustive
`SelectedMediaError`. Its typed `StreamSelection` variant retains the requested
ordinal, failure reason, and full probed inventory; its `Workflow` variant wraps
the unchanged `NativeWhisperxError`. Legacy entrypoints continue to return
`NativeWhisperxError`, whose exhaustive variant set is not expanded by selected
media support.

Builds using `--no-default-features` do not implicitly include finite non-WAV
media decode. Enable `media-decode` explicitly for minimal builds that still
need FFmpeg-backed media/container input support.

## Finite Progress and Cancellation

`run_with_observer` and `run_many_with_observer` emit the ordered
Transcription Progress Stream while preserving their existing non-cancellable
return types. Embedding applications that need cooperative cancellation use
`run_with_control` or `run_many_with_control` with a cloneable
`CancellationHandle`; another thread may call `cancel()`, and Workflow
Composition stops at the next safe phase boundary. Cancellation is a typed
outcome and does not emit a generic failure. A cancelled Multi-Input
Transcription Run retains completed reports and identifies inputs that were not
finished.

Selected-media callers use `run_selected_media_with_control` or
`run_many_selected_media_with_control` for the same cooperative cancellation
contract. Cancellation is checked before explicit stream decode and continues
at the standard safe Workflow Composition boundaries.

`TranscriptionProgressEvent` is now `#[non_exhaustive]` because model
resolution/download and direct or Pivot Translation leg facts extend the
stream. Existing consumers that exhaustively matched the enum must add a
wildcard arm. Existing `run`, `run_with_observer`, `run_many`, and
`run_many_with_observer` calls remain available and use an uncancelled control
internally.

## Live Progress and Cancellation

`LiveTranscriptionProgressObserver` receives operational session, Near-Live
Window, model resolution/download/load/reuse, completion, failure, and
cancellation facts. It is intentionally separate from `LiveTranscriptEvent`:
progress is telemetry, while Live Transcript Events remain the JSONL transcript
output contract.

Pass the same cloneable `CancellationHandle` to
`LivePcmIngestionSession::ingest_reader_with_control` to cancel before the next
Near-Live Window. Cancellation retains already stable final events, discards
unstable partial text, emits `LiveTranscriptionProgressEvent::Cancelled`, and
ends the transcript stream with `LiveSessionEndReason::Cancelled`. Existing
`ingest_reader`, `ingest_reader_with_event_sink`, and
`ingest_reader_with_observer` entry points remain available and use an
uncancelled handle internally.

## Live Partial and Final Text

Near-Live Windows overlap, and each one cuts the speech at different points.
`LiveWindowState` lines the words of every new window up with the words it
already holds, on the longest run of words both have. For each window it
returns the segments that became final, followed by one partial transcript.

- A `final` event is never revised or repeated, and finals come in feed order.
- A `partial` event holds only the words after the last final one. All finals
  followed by the newest partial are the transcript so far.
- A word becomes final once it is older than `finalize_lag_seconds` and either
  two consecutive windows agreed on it or the windows have moved past it.
- When the feed ends, `LivePcmWindowProcessor::finish_feed` makes the rest
  final. A cancelled or failed session ends without those words.
- Word times are estimates. A window is decoded once, as plain text without
  Whisper timestamp tokens, so its segments span the speech the VAD found in
  it, and each word gets a share of its segment in proportion to its length.

`bash scripts/measure-live-speed.sh` shows where the time of each window goes,
beside the finite workflow on the same clip.

## Exhaustive Enum Migration

Version 0.1.14 adds `LiveSessionEndReason::Cancelled`; existing exhaustive
matches over `LiveSessionEndReason` must add that arm. The new
`TranscriptionProgressEvent` and `LiveTranscriptionProgressEvent` contracts are
`#[non_exhaustive]`; downstream matches must include a wildcard arm so future
progress facts remain source compatible. Prefer an explicit `Cancelled` arm
before the wildcard when cancellation changes application state.

## Documentation

The canonical public API documentation target is
<https://docs.rs/native-whisperx>. Repository release and model-resource setup
details are in <https://github.com/moritzbrantner/native-whisperx>.
