import { alignTranscriptAudioSamples, browserAlignmentCapabilities, supportsBrowserAlignment } from "./vendor/audio-analysis-alignment.js";
import { languageOptions, languageLabel } from "./vendor/workbench-languages.js";
import {
  decodeBrowserAudioBlob,
  supportsBrowserAudioDecode,
} from "./vendor/audio-analysis-io.js";
import {
  browserTranscriptionCapabilities,
  browserTranscriptionModels,
  browserTranscriptionLanguages,
  supportsBrowserTranscription,
  transcribeAudioSamples,
} from "./vendor/audio-analysis-transcription.js";
import {
  assignBrowserSpeakersToSegments,
} from "./vendor/audio-analysis-speakers.js";
import { browserCommunityDiarizationCapabilities, supportsBrowserCommunityDiarization, diarizeCommunityAudioSamples } from "./vendor/audio-analysis-community.js";
import { loadCommunityDiarizationResources } from "./vendor/audio-analysis-resources.js";
import {
  browserTranslationCapabilities,
  supportsBrowserTranslation,
  translateBrowserSegments,
} from "./vendor/browser-translation.js";

const elements = {
  browserAlign: document.querySelector("#browser-align"),
  browserAlignmentStage: document.querySelector("#browser-alignment-stage"),
  browserLanguage: document.querySelector("#browser-language"),
  languageProblem: document.querySelector("#browser-language-problem"),
  webGpuDot: document.querySelector("#webgpu-dot"),
  webGpuCapability: document.querySelector("#webgpu-capability"),
  webGpuDetail: document.querySelector("#webgpu-detail"),
  webGpuNotice: document.querySelector("#webgpu-notice"),
  webGpuNoticeReason: document.querySelector("#webgpu-notice-reason"),
  useSample: document.querySelector("#use-sample"),
  progressDetail: document.querySelector("#progress-detail"),
  runNote: document.querySelector("#run-note"),
  segmentTable: document.querySelector("#segment-table"),
  copyTranscript: document.querySelector("#copy-transcript"),
  resultStatus: document.querySelector("#result-status"),
  translationDot: document.querySelector("#translation-dot"),
  translationCapability: document.querySelector("#translation-capability"),
  translationDetail: document.querySelector("#translation-detail"),
  dropZone: document.querySelector("#drop-zone"),
  fileInput: document.querySelector("#audio-file"),
  chooseFile: document.querySelector("#choose-file"),
  selectedFile: document.querySelector("#selected-file"),
  fileName: document.querySelector("#file-name"),
  fileSize: document.querySelector("#file-size"),
  audioPreview: document.querySelector("#audio-preview"),
  runBrowser: document.querySelector("#run-browser"),
  cancelBrowser: document.querySelector("#cancel-browser"),
  browserStatus: document.querySelector("#browser-status"),
  browserProgress: document.querySelector("#browser-progress"),
  browserModel: document.querySelector("#browser-model"),
  browserModelDescription: document.querySelector("#browser-model-description"),
  browserTranscriptionStage: document.querySelector("#browser-transcription-stage"),
  browserDiarize: document.querySelector("#browser-diarize"),
  browserDiarizationStage: document.querySelector("#browser-diarization-stage"),
  transcript: document.querySelector("#transcript"),
  segmentTableWrap: document.querySelector("#segment-table-wrap"),
  segmentRows: document.querySelector("#segment-rows"),
  downloads: document.querySelector("#download-actions"),
  browserTranslate: document.querySelector("#browser-translate"),
  browserTranslationOptions: document.querySelector("#browser-translation-options"),
  browserTranslationPair: document.querySelector("#browser-translation-pair"),
  browserTranslationStage: document.querySelector("#browser-translation-stage"),
  sourceTranscript: document.querySelector("#source-transcript"),
  sourceTranscriptText: document.querySelector("#source-transcript-text"),
  nativeInput: document.querySelector("#native-input"),
  nativeModel: document.querySelector("#native-model"),
  nativeLanguage: document.querySelector("#native-language"),
  nativeDevice: document.querySelector("#native-device"),
  nativeAlign: document.querySelector("#native-align"),
  nativeCharAlign: document.querySelector("#native-char-align"),
  alignmentOptions: document.querySelector("#alignment-options"),
  alignmentModel: document.querySelector("#alignment-model"),
  nativeDeviceHint: document.querySelector("#native-device-hint"),
  nativeWorkflow: document.querySelector("#native-workflow"),
  installCommand: document.querySelector("#install-command"),
  installExtra: document.querySelector("#install-extra"),
  copyInstall: document.querySelector("#copy-install"),
  commandProblems: document.querySelector("#command-problems"),
  commandHint: document.querySelector("#command-hint"),
  nativeDiarize: document.querySelector("#native-diarize"),
  diarizationOptions: document.querySelector("#diarization-options"),
  minSpeakers: document.querySelector("#min-speakers"),
  maxSpeakers: document.querySelector("#max-speakers"),
  hfToken: document.querySelector("#hf-token"),
  clearHfToken: document.querySelector("#clear-hf-token"),
  hfTokenStatus: document.querySelector("#hf-token-status"),
  nativeTranslate: document.querySelector("#native-translate"),
  translationOptions: document.querySelector("#translation-options"),
  translationModel: document.querySelector("#translation-model"),
  translationSource: document.querySelector("#translation-source"),
  translationTarget: document.querySelector("#translation-target"),
  nativeCommand: document.querySelector("#native-command"),
  copyCommand: document.querySelector("#copy-command"),
  copyStatus: document.querySelector("#copy-status"),
  summaryAlign: document.querySelector("#summary-align"),
  summaryDiarize: document.querySelector("#summary-diarize"),
  summaryTranslate: document.querySelector("#summary-translate"),
};

const HF_TOKEN_STORAGE_KEY = "native-whisperx:hf-token";
const SAMPLE_CLIP = "sample-jfk-1961.mp3";
// First-run download sizes in MB, read from the model repositories on 2026-12-25.
// Display hints only: the providers choose the models and do not report sizes yet.
// They are keyed by provider label, and a label missing here only loses its hint.
const WHISPER_DOWNLOAD_MB = { "Whisper Tiny": 155, "Whisper Base": 295, "Whisper Small": 970 };
const ALIGNMENT_DOWNLOAD_MB = { en: 361, de: 117 };
const DIARIZATION_DOWNLOAD_MB = 33;
const TRANSLATION_DOWNLOAD_MB = 300;
const browserCapabilities = browserTranscriptionCapabilities();
const browserModels = browserTranscriptionModels();
const alignmentCapabilities = browserAlignmentCapabilities();
let alignmentReady = false;
const diarizationCapabilities = browserCommunityDiarizationCapabilities();
const translationCapabilities = browserTranslationCapabilities();
let webGpuReady = false;
let audioDecodeReady = false;
let diarizationReady = false;
let communityBundle = null;
let translationReady = false;
let selectedFile = null;
let previewUrl = null;
let latestContract = null;
let activeBrowserRun = null;
let browserRunSequence = 0;
let supportChecked = false;

document.documentElement.dataset.audioDecodeCount = "0";
document.documentElement.dataset.diarizationRequested = "false";
document.documentElement.dataset.diarizationCompleted = "false";
document.documentElement.dataset.translationRequested = "false";
document.documentElement.dataset.translationCompleted = "false";
document.documentElement.dataset.translationTimingPreserved = "false";
document.documentElement.dataset.sourceTranscriptRetainedInSession = "false";

populateBrowserModelOptions();
populateLanguageOptions();
void initialize();
wireEvents();
restoreHfToken();
updateNativeCommand();
openLinkedComposer();

async function initialize() {
  alignmentReady = await supportsBrowserAlignment();
  updateBrowserAlignmentControls();
  audioDecodeReady = supportsBrowserAudioDecode();
  const [transcriptionSupport, diarizationSupport, translationSupport] = await Promise.allSettled([
    supportsWithRetry(supportsBrowserTranscription),
    supportsBrowserCommunityDiarization(),
    supportsWithRetry(supportsBrowserTranslation),
  ]);
  webGpuReady = settledSupport(transcriptionSupport, "browser transcription");
  diarizationReady =
    audioDecodeReady && settledSupport(diarizationSupport, "browser diarization");
  translationReady = settledSupport(translationSupport, "browser translation");

  if (webGpuReady) {
    elements.webGpuDot.classList.add("ready");
    elements.webGpuCapability.textContent = "WebGPU ready";
    elements.webGpuDetail.textContent = `Transcription runtime: ${browserCapabilities.runtime}.`;
    setBrowserStatus(selectedFile ? "Ready to run the selected tasks." : "Choose an audio file or use the sample clip.");
  } else {
    elements.webGpuDot.classList.add("unavailable");
    elements.webGpuCapability.textContent = "WebGPU unavailable";
    elements.webGpuDetail.textContent = "";
    elements.webGpuNotice.hidden = false;
    elements.webGpuNoticeReason.textContent = "gpu" in navigator
      ? "Transcription runs on your graphics card through WebGPU. This browser has WebGPU but found no graphics card it can use. Hardware acceleration may be switched off in the browser settings."
      : "Transcription runs on your graphics card through WebGPU, and this browser does not offer it. Try a recent Chrome or Edge on a computer.";
    setBrowserStatus("Transcription is off because WebGPU is unavailable.");
  }
  supportChecked = true;

  if (translationReady) {
    elements.translationDot.classList.add("ready");
    elements.translationCapability.textContent = `${translationCapabilities.pairs.length} language pairs, all with English`;
    elements.translationDetail.textContent = `Translation runtime: ${translationCapabilities.runtime}.`;
  } else {
    elements.translationDot.classList.add("unavailable");
    elements.translationCapability.textContent = "Unavailable · needs WebGPU";
    elements.translationDetail.textContent = "Translation is off because it needs WebGPU.";
  }
  updateBrowserDiarizationControls();
  updateBrowserTranslationControls();
  updateBrowserButton();
}

function wireEvents() {
  elements.chooseFile.addEventListener("click", () => elements.fileInput.click());
  elements.fileInput.addEventListener("change", () => {
    const file = elements.fileInput.files?.[0];
    if (file) selectFile(file);
  });
  elements.useSample.addEventListener("click", () => void selectSampleClip());

  for (const eventName of ["dragenter", "dragover"]) {
    elements.dropZone.addEventListener(eventName, (event) => {
      event.preventDefault();
      elements.dropZone.classList.add("is-dragging");
    });
  }
  for (const eventName of ["dragleave", "drop"]) {
    elements.dropZone.addEventListener(eventName, (event) => {
      event.preventDefault();
      elements.dropZone.classList.remove("is-dragging");
    });
  }
  elements.dropZone.addEventListener("drop", (event) => {
    const file = event.dataTransfer?.files?.[0] ?? null;
    if (file) {
      selectFile(file);
    }
  });

  elements.runBrowser.addEventListener("click", () => void runBrowserPreview());
  elements.browserModel.addEventListener("change", updateBrowserModelControls);
  elements.browserAlign.addEventListener("change", updateBrowserAlignmentControls);
  elements.browserDiarize.addEventListener("change", updateBrowserDiarizationControls);
  elements.browserTranslate.addEventListener("change", updateBrowserTranslationControls);
  elements.browserLanguage.addEventListener("change", () => {
    const matching = translationCapabilities.pairs.find(pair => pair.sourceLanguage === elements.browserLanguage.value);
    if (matching) elements.browserTranslationPair.value = `${matching.sourceLanguage}-${matching.targetLanguage}`;
    updateBrowserTranslationControls();
    updateBrowserAlignmentControls();
  });
  elements.browserTranslationPair.addEventListener("change", () => {
    elements.browserLanguage.value = selectedBrowserTranslationPair().sourceLanguage;
    updateBrowserTranslationControls();
    updateBrowserAlignmentControls();
  });
  elements.cancelBrowser.addEventListener("click", () => {
    if (!activeBrowserRun || activeBrowserRun.cancelRequested) {
      return;
    }
    activeBrowserRun.cancelRequested = true;
    activeBrowserRun.controller.abort();
    elements.cancelBrowser.disabled = true;
    setBrowserStatus("Stopping. The current step has to finish first.", "busy");
  });
  elements.copyTranscript.addEventListener("click", () => {
    if (latestContract) {
      void copyText(renderPlainText(latestContract).trim(), elements.copyTranscript, elements.resultStatus, "Transcript copied.");
    }
  });
  elements.downloads.addEventListener("click", (event) => {
    const button = event.target.closest("button[data-format]");
    if (!button || !latestContract?.source) {
      return;
    }
    downloadProjection(button.dataset.format, latestContract, latestContract.source);
  });

  // Runs before updateNativeCommand below, so the command already has the new languages.
  elements.translationModel.addEventListener("input", () => {
    const pair = opusLanguagePair(elements.translationModel.value);
    if (!pair) return;
    elements.translationSource.value = pair.source;
    elements.translationTarget.value = pair.target;
  });
  for (const control of document.querySelectorAll("#native-workflow input, #native-workflow select")) {
    control.addEventListener("input", updateNativeCommand);
    control.addEventListener("change", updateNativeCommand);
  }
  elements.hfToken.addEventListener("input", updateBrowserButton);
  elements.clearHfToken.addEventListener("click", clearSavedHfToken);
  elements.copyCommand.addEventListener("click", () =>
    void copyText(elements.nativeCommand.textContent.replace(/ \\\n  /g, " "), elements.copyCommand, elements.copyStatus, "Command copied."));
  elements.copyInstall.addEventListener("click", () =>
    void copyText(elements.installCommand.textContent, elements.copyInstall, elements.copyStatus, "Install command copied."));
  window.addEventListener("hashchange", openLinkedComposer);
  // The hash may already be set, in which case clicking the link again fires no hashchange.
  for (const link of document.querySelectorAll('a[href="#native-workflow"]')) {
    link.addEventListener("click", () => { elements.nativeWorkflow.open = true; });
  }
}

function openLinkedComposer() {
  if (location.hash !== "#native-workflow") return;
  elements.nativeWorkflow.open = true;
  elements.nativeWorkflow.scrollIntoView();
}

async function selectSampleClip() {
  elements.useSample.disabled = true;
  try {
    const response = await fetch(`assets/${SAMPLE_CLIP}`);
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    selectFile(new File([await response.blob()], SAMPLE_CLIP, { type: "audio/mpeg" }));
    elements.chooseFile.focus();
  } catch (error) {
    console.error(error);
    setBrowserStatus("The sample clip could not be loaded. Check your connection or choose a file of your own.");
  } finally {
    elements.useSample.disabled = false;
  }
}

function selectFile(file) {
  if (activeBrowserRun !== null) return;
  selectedFile = file;
  elements.dropZone.classList.add("has-file");
  elements.chooseFile.textContent = "Choose another file";
  clearBrowserResult();
  document.documentElement.dataset.alignmentRequested = "false";
  document.documentElement.dataset.alignmentCompleted = "false";
  resetBrowserDecodeEvidence();
  resetBrowserDiarizationEvidence();
  resetBrowserTranslationEvidence();

  if (previewUrl) {
    URL.revokeObjectURL(previewUrl);
    previewUrl = null;
  }

  previewUrl = URL.createObjectURL(file);
  elements.selectedFile.hidden = false;
  elements.fileName.textContent = file.name;
  elements.fileSize.textContent = formatBytes(file.size);
  elements.audioPreview.src = previewUrl;
  elements.nativeInput.value = file.name;
  elements.transcript.textContent = webGpuReady || !supportChecked
    ? "Press Run to make the transcript."
    : "This browser cannot make a transcript. See the note at the top of the page.";
  if (webGpuReady) setBrowserStatus("Ready to run the selected tasks.");
  updateBrowserButton();
  updateNativeCommand();
}

function clearBrowserResult() {
  latestContract = null;
  document.documentElement.dataset.transcriptProduced = "false";
  elements.transcript.hidden = false;
  elements.downloads.hidden = true;
  elements.resultStatus.hidden = true;
  elements.segmentTableWrap.hidden = true;
  elements.segmentRows.replaceChildren();
}

function populateLanguageOptions() {
  elements.nativeLanguage.replaceChildren(new Option("Auto-detect", ""));
  for (const {code,label} of languageOptions(browserTranscriptionLanguages())) {
    elements.browserLanguage.add(new Option(label, code));
    elements.nativeLanguage.add(new Option(label, code));
  }
  elements.browserTranslationPair.replaceChildren(...translationCapabilities.pairs.map(pair =>
    new Option(`${languageLabel(pair.sourceLanguage)} → ${languageLabel(pair.targetLanguage)}`, `${pair.sourceLanguage}-${pair.targetLanguage}`)));
}

function translationLanguageMatches() {
  return !elements.browserTranslate.checked || elements.browserLanguage.value === selectedBrowserTranslationPair().sourceLanguage;
}

function alignmentLanguageMatches() {
  return !elements.browserAlign.checked || alignmentCapabilities.languages.includes(elements.browserLanguage.value);
}

function updateBrowserAlignmentControls() {
  elements.browserAlign.disabled = !alignmentReady || activeBrowserRun !== null;
  elements.browserAlignmentStage.textContent = !alignmentReady
    ? "Unavailable · needs WebAssembly"
    : "Time every word · English or German";
  updateBrowserRunLabel();
  updateBrowserButton();
}

/** Why Run is disabled, or null when it can run. An empty string needs no extra explanation. */
function browserRunBlocker() {
  if (!supportChecked || activeBrowserRun !== null) return "";
  if (!webGpuReady) return "";
  if (!audioDecodeReady) return "This browser cannot read audio files.";
  if (!alignmentLanguageMatches()) return "Word alignment needs to know the language: choose English or German as the transcription language, or turn Align timestamps off.";
  if (elements.browserAlign.checked && !alignmentReady) return "Turn Align timestamps off to run in this browser.";
  if (elements.browserDiarize.checked && !diarizationReady) return "Turn Diarize speakers off to run in this browser.";
  if (elements.browserDiarize.checked && !communityBundle && !elements.hfToken.value.trim()) {
    return "Enter your Hugging Face token below to label speakers, or turn Diarize speakers off.";
  }
  if (elements.browserTranslate.checked && !translationReady) return "Turn Translate off to run in this browser.";
  // The language problem has its own message next to the translation pair.
  if (!translationLanguageMatches()) return "";
  return selectedFile ? null : downloadNote();
}

function updateBrowserButton() {
  const blocker = browserRunBlocker();
  elements.runBrowser.disabled = blocker !== null;
  elements.runNote.textContent = blocker ?? downloadNote();
}

function downloadNote() {
  let megabytes = WHISPER_DOWNLOAD_MB[selectedBrowserModel().label];
  if (!megabytes) return "";
  if (elements.browserAlign.checked) megabytes += ALIGNMENT_DOWNLOAD_MB[elements.browserLanguage.value] ?? 0;
  if (elements.browserDiarize.checked) megabytes += DIARIZATION_DOWNLOAD_MB;
  if (elements.browserTranslate.checked) megabytes += TRANSLATION_DOWNLOAD_MB;
  return `The first run downloads about ${formatMegabytes(megabytes)} of models. The browser caches them for later runs.`;
}

function formatMegabytes(megabytes) {
  return megabytes >= 1000 ? `${(megabytes / 1000).toFixed(1)} GB` : `${Math.round(megabytes)} MB`;
}

function populateBrowserModelOptions() {
  elements.browserModel.replaceChildren();
  for (const model of browserModels) {
    const option = document.createElement("option");
    option.value = model.id;
    option.textContent = model.label;
    option.selected = model.id === browserCapabilities.modelId;
    elements.browserModel.append(option);
  }
  updateBrowserModelControls();
}

function selectedBrowserModel() {
  const model = browserModels.find((candidate) => candidate.id === elements.browserModel.value);
  if (!model) {
    throw new Error("The selected browser transcription model is not supported by the pinned adapter.");
  }
  return model;
}

function updateBrowserModelControls() {
  const model = selectedBrowserModel();
  const megabytes = WHISPER_DOWNLOAD_MB[model.label];
  elements.browserModelDescription.textContent = megabytes
    ? `${model.description} About ${formatMegabytes(megabytes)}.`
    : model.description;
  elements.browserTranscriptionStage.textContent = `Model: ${model.id}`;
  updateBrowserButton();
}

function updateBrowserDiarizationControls() {
  document.querySelector("#browser-pyannote-options").hidden = !elements.browserDiarize.checked;
  elements.browserDiarize.disabled = !diarizationReady || activeBrowserRun !== null;
  const requested = elements.browserDiarize.checked;
  elements.browserDiarizationStage.hidden = !requested && diarizationReady;
  elements.browserDiarizationStage.textContent = requested
    ? diarizationReady
      ? `Speaker model: ${diarizationCapabilities.modelId}.`
      : "Speaker labels are unavailable in this browser."
    : "Speaker labels are off.";
  updateBrowserRunLabel();
  updateBrowserButton();
}

function updateBrowserTranslationControls() {
  if (elements.browserTranslate.checked && !elements.browserLanguage.value) {
    elements.browserLanguage.value = selectedBrowserTranslationPair().sourceLanguage;
  }
  const matching = translationLanguageMatches();
  elements.languageProblem.hidden = matching;
  elements.languageProblem.textContent = matching ? "" : "The translation pair starts from a different language than the transcription. Choose a matching pair or turn Translate off.";

  elements.browserTranslate.disabled = !translationReady || activeBrowserRun !== null;
  const requested = elements.browserTranslate.checked;
  elements.browserTranslationStage.hidden = !requested;
  elements.browserTranslationOptions.hidden = !requested;
  if (requested) {
    const pair = selectedBrowserTranslationPair();
    elements.browserTranslationStage.textContent = `Translation model: ${pair.modelId}.`;
  }
  updateBrowserRunLabel();
  updateBrowserButton();
}

function updateBrowserRunLabel() {
  const stages = ["Transcribe"];
  if (elements.browserAlign.checked) stages.push("align");
  if (elements.browserDiarize.checked) {
    stages.push("diarize");
  }
  if (elements.browserTranslate.checked) {
    stages.push("translate");
  }
  elements.runBrowser.textContent =
    stages.length === 1 ? "Run browser transcription" : `Run: ${stages.join(", ").toLowerCase()}`;
}

async function runBrowserPreview() {
  if (!webGpuReady || !selectedFile || activeBrowserRun !== null || !translationLanguageMatches() || !alignmentLanguageMatches()) {
    return;
  }

  const diarizationRequested = elements.browserDiarize.checked;
  const translationRequested = elements.browserTranslate.checked;
  const model = selectedBrowserModel();
  const run = {
    id: ++browserRunSequence,
    controller: new AbortController(),
    alignmentRequested: elements.browserAlign.checked,
    cancelRequested: false,
    inputFile: selectedFile,
    model,
    language: elements.browserLanguage.value || null,
    diarizationRequested,
    translationRequested,
    translationPair: translationRequested ? selectedBrowserTranslationPair() : null,
    downloads: { transcription: new Map(), translation: new Map() },
  };
  activeBrowserRun = run;
  clearBrowserResult();
  elements.transcript.textContent = "Working on it. The transcript appears here when every selected task is done.";
  elements.runBrowser.disabled = true;
  elements.runNote.textContent = "";
  elements.browserModel.disabled = true;
  elements.browserLanguage.disabled = true;
  elements.browserAlign.disabled = true;
  elements.browserDiarize.disabled = true;
  elements.browserTranslate.disabled = true;
  elements.browserTranslationPair.disabled = true;
  elements.cancelBrowser.disabled = false;
  elements.cancelBrowser.hidden = false;
  elements.chooseFile.disabled = true;
  elements.fileInput.disabled = true;
  resetBrowserDecodeEvidence();
  resetBrowserDiarizationEvidence();
  resetBrowserTranslationEvidence();
  document.documentElement.dataset.alignmentRequested = String(run.alignmentRequested);
  document.documentElement.dataset.alignmentCompleted = "false";
  document.documentElement.dataset.diarizationRequested = String(run.diarizationRequested);
  document.documentElement.dataset.translationRequested = String(run.translationRequested);

  try {
    if (run.diarizationRequested && !communityBundle) {
      setBrowserStatus("Downloading the speaker models…", "busy");
      try {
        const bundle = await loadCommunityDiarizationResources({
          token: elements.hfToken.value.trim(),
          signal: run.controller.signal,
          onProgress: ({ message }) => { if (run === activeBrowserRun && !run.cancelRequested) setBrowserStatus(message, "busy"); },
        });
        throwIfCancelled(run);
        communityBundle = bundle;
        setHfTokenStatus("Speaker models are ready until you close this page. The token was cleared.");
      } finally { elements.hfToken.value = ""; }
    }
    throwIfCancelled(run);
    setBrowserStatus("Reading the audio…", "busy");
    let decodedAudio;
    try {
      decodedAudio = await decodeBrowserAudioBlob(run.inputFile, { sampleRateHz: 16_000 });
    } catch (error) {
      console.error(error);
      throw new Error("This browser cannot read that file as audio. Try a WAV or MP3 file.");
    }
    document.documentElement.dataset.audioDecodeCount = "1";
    throwIfCancelled(run);

    setBrowserStatus(`Loading ${run.model.label}…`, "busy");
    let result = await transcribeAudioSamples(decodedAudio.samples, {
      source: run.inputFile.name,
      durationSeconds: decodedAudio.durationSeconds,
      modelId: run.model.id,
      ...(run.language ? { language: run.language } : {}),
      onProgress: (update) => handleBrowserProgress(run, update),
    });
    throwIfCancelled(run);

    if (run.alignmentRequested) {
      setBrowserStatus("Transcription finished. Timing every word…", "busy");
      result = await alignTranscriptAudioSamples(decodedAudio.samples, result, {
        language: run.language,
        signal: run.controller.signal,
        onProgress: (update) => {
          if (run === activeBrowserRun && !run.cancelRequested) setBrowserStatus(update.message, "busy");
        },
      });
      throwIfCancelled(run);
      document.documentElement.dataset.alignmentCompleted = "true";
    }

    let sourceContract = toNativeContract(result, run.inputFile);
    let observedSpeakerCount = null;
    throwIfCancelled(run);

    if (run.diarizationRequested) {
      setBrowserStatus("Transcription finished. Working out who spoke when…", "busy");
      const diarization = await diarizeCommunityAudioSamples(decodedAudio.samples, communityBundle, {
        signal: run.controller.signal,
        onProgress: (update) => handleBrowserDiarizationProgress(run, update),
      });
      throwIfCancelled(run);
      sourceContract = applyBrowserDiarization(sourceContract, diarization);
      observedSpeakerCount = diarization.speakerCount;
      document.documentElement.dataset.diarizationCompleted = "true";
    }

    let publishedContract = sourceContract;
    if (run.translationRequested) {
      retainSourceTranscriptInSession(sourceContract);
      const pair = run.translationPair;
      setBrowserStatus(`Translating from ${languageName(pair.sourceLanguage)} to ${languageName(pair.targetLanguage)}…`, "busy");
      publishedContract = await translateNativeContract(sourceContract, pair, run);
      throwIfCancelled(run);
      if (!hasMatchingSegmentIdentityAndTiming(sourceContract, publishedContract)) {
        throw new Error("Browser translation did not preserve source segment identity and timing.");
      }
      document.documentElement.dataset.translationCompleted = "true";
      document.documentElement.dataset.translationTimingPreserved = "true";
    }

    latestContract = publishedContract;
    renderBrowserResult(publishedContract);
    document.documentElement.dataset.transcriptProduced = "true";
    elements.downloads.hidden = false;
    setBrowserStatus(
      `Finished locally · ${publishedContract.segments.length} timed passage${publishedContract.segments.length === 1 ? "" : "s"}${run.alignmentRequested ? ` · ${run.translationRequested ? "word times are not kept after translation" : "word times are in the Native JSON file"}` : ""}${run.diarizationRequested ? ` · about ${observedSpeakerCount} speaker${observedSpeakerCount === 1 ? "" : "s"}` : ""}${run.translationRequested ? " · translated" : ""}.`,
    );
  } catch (error) {
    if (run.cancelRequested || error instanceof BrowserCancellationError) {
      elements.transcript.textContent = "Cancelled. Press Run to start again.";
      setBrowserStatus("Browser workflow cancelled. Your file is still selected.");
    } else {
      console.error(error);
      elements.transcript.textContent = "No transcript was made. The message under the Run button says why.";
      setBrowserStatus(`Stopped: ${explainError(error)}`);
    }
  } finally {
    if (activeBrowserRun === run) {
      activeBrowserRun = null;
    }
    elements.cancelBrowser.disabled = true;
    elements.cancelBrowser.hidden = true;
    elements.chooseFile.disabled = false;
    elements.fileInput.disabled = false;
    elements.browserModel.disabled = false;
    elements.browserLanguage.disabled = false;
    elements.browserTranslationPair.disabled = false;
    updateBrowserAlignmentControls();
    updateBrowserDiarizationControls();
    updateBrowserTranslationControls();
    updateBrowserButton();
  }
}

function handleBrowserProgress(run, update) {
  if (run !== activeBrowserRun || run.cancelRequested) {
    return;
  }
  if (!update || typeof update !== "object") {
    return;
  }
  if (update.stage === "model") {
    showModelLoad(run.downloads.transcription, update.detail, run.model.label, WHISPER_DOWNLOAD_MB[run.model.label]);
  } else {
    setBrowserStatus("Transcribing on your graphics card…", "busy");
  }
}

/**
 * A model arrives as several files at once, each reporting its own progress. Sum them
 * against the expected size so the bar moves once from start to end.
 */
function showModelLoad(files, detail, label, expectedMegabytes = 0) {
  if (detail?.status === "progress" && Number.isFinite(detail.loaded) && Number.isFinite(detail.total)) {
    files.set(detail.file, { loaded: detail.loaded, total: detail.total });
  }
  let loaded = 0;
  let total = 0;
  for (const file of files.values()) {
    loaded += file.loaded;
    total += file.total;
  }
  total = Math.max(total, expectedMegabytes * 1e6);
  const complete = total > 0 && loaded >= total * 0.98;
  if (loaded === 0 || complete) {
    setBrowserStatus(complete ? `Preparing ${label}…` : `Loading ${label}…`, "busy");
    return;
  }
  setBrowserStatus(`Loading ${label}…`, (loaded / total) * 100, `${Math.round(loaded / 1e6)} of about ${Math.round(total / 1e6)} MB`);
}

function toNativeContract(result, file) {
  const segments = Array.isArray(result?.segments)
    ? result.segments.map((segment, index) => ({
        ...segment,
        index: Number.isInteger(segment?.index) ? segment.index : index,
        text: String(segment?.text ?? "").trim(),
        words: Array.isArray(segment?.words) ? segment.words : [],
        chars: Array.isArray(segment?.chars) ? segment.chars : [],
        attributes: { ...(segment?.attributes ?? {}) },
      })).filter((segment) => segment.text.length > 0)
    : [];

  return {
    text: String(result?.text ?? segments.map((segment) => segment.text).join(" ")).trim(),
    language: result?.language ?? null,
    segments,
    source: file.name,
    attributes: {
      ...(result?.attributes ?? {}),
      alignment: result?.attributes?.alignment ?? "not-requested",
      diarization: "not-requested",
      translation: "not-requested",
    },
  };
}

function applyBrowserDiarization(sourceContract, diarization) {
  const segments = assignBrowserSpeakersToSegments(sourceContract.segments, diarization);
  return {
    ...sourceContract,
    segments,
    attributes: {
      ...sourceContract.attributes,
      diarization: "completed",
      diarizationDetails: {
        modelId: diarization.modelId,
        runtime: diarization.runtime,
        speakerCount: diarization.speakerCount,
        quality: diarization.attributes?.quality ?? diarizationCapabilities.quality,
        sourceRevision: diarization.attributes.sourceRevision,
        artifactSetSha256: diarization.attributes.artifactSetSha256,
        countStatus: "tentativeAutomatic",
        countUncertainty: "notReported",
      },
    },
  };
}

async function translateNativeContract(sourceContract, pair, run) {
  const translated = await translateBrowserSegments(
    sourceContract.segments.map((segment) => ({ id: segment.index, text: segment.text })),
    {
      sourceLanguage: pair.sourceLanguage,
      targetLanguage: pair.targetLanguage,
      modelId: pair.modelId,
      onProgress: (update) => handleBrowserTranslationProgress(run, update),
    },
  );
  throwIfCancelled(run);

  const translatedById = new Map(translated.segments.map((segment) => [segment.id, segment.text]));
  if (translatedById.size !== sourceContract.segments.length) {
    throw new Error("Browser translation returned duplicate or unexpected segment identities.");
  }
  const segments = sourceContract.segments.map((segment) => {
    const translatedText = translatedById.get(segment.index);
    if (typeof translatedText !== "string" || translatedText.length === 0) {
      throw new Error(`Browser translation did not return segment ${segment.index}.`);
    }
    const { words: _words, chars: _chars, characters: _characters, ...preserved } = segment;
    return { ...preserved, text: translatedText, words: [], chars: [] };
  });

  return {
    ...sourceContract,
    text: segments.map((segment) => segment.text).join(" "),
    language: translated.targetLanguage,
    segments,
    attributes: {
      ...sourceContract.attributes,
      translation: "completed",
      translationDetails: { ...translated.attributes },
      translationSourceLanguage: translated.sourceLanguage,
      translationTargetLanguage: translated.targetLanguage,
      sourceTranscriptRetainedInSession: true,
      sourceTranscriptProvenance: {
        source: sourceContract.source,
        language: sourceContract.language,
        segmentCount: sourceContract.segments.length,
        textLength: sourceContract.text.length,
      },
    },
  };
}

function hasMatchingSegmentIdentityAndTiming(sourceContract, translatedContract) {
  return (
    sourceContract.segments.length === translatedContract.segments.length &&
    sourceContract.segments.every((sourceSegment, index) => {
      const translatedSegment = translatedContract.segments[index];
      return (
        sourceSegment.index === translatedSegment.index &&
        sourceSegment.startSeconds === translatedSegment.startSeconds &&
        sourceSegment.endSeconds === translatedSegment.endSeconds
      );
    })
  );
}

/**
 * Chrome can restart its GPU process while it starts up. The first adapter request then
 * returns nothing, although WebGPU works a moment later, so ask a second time.
 */
async function supportsWithRetry(check) {
  if (await check()) return true;
  if (!("gpu" in navigator)) return false;
  await new Promise((resolve) => setTimeout(resolve, 500));
  return check();
}

function settledSupport(result, capability) {
  if (result.status === "fulfilled") {
    return result.value;
  }
  console.error(`Unable to inspect ${capability} support.`, result.reason);
  return false;
}

function handleBrowserDiarizationProgress(run, update) {
  if (run !== activeBrowserRun || run.cancelRequested) {
    return;
  }
  const message = typeof update?.message === "string" ? update.message : "Working out who spoke when…";
  setBrowserStatus(message, "busy");
}

function handleBrowserTranslationProgress(run, update) {
  if (run !== activeBrowserRun || run.cancelRequested) {
    return;
  }
  if (update?.stage === "model") {
    showModelLoad(run.downloads.translation, update.detail, "the translation model", TRANSLATION_DOWNLOAD_MB);
  } else {
    setBrowserStatus("Translating on your graphics card…", "busy");
  }
}

function selectedBrowserTranslationPair() {
  const [sourceLanguage, targetLanguage] = elements.browserTranslationPair.value.split("-");
  const pair = translationCapabilities.pairs.find(
    (candidate) => candidate.sourceLanguage === sourceLanguage && candidate.targetLanguage === targetLanguage,
  );
  if (!pair) {
    throw new Error("The selected browser translation pair is not supported by the pinned adapter.");
  }
  return pair;
}

function retainSourceTranscriptInSession(contract) {
  elements.sourceTranscript.hidden = false;
  elements.sourceTranscriptText.textContent = contract.text || "No speech detected.";
  document.documentElement.dataset.sourceTranscriptRetainedInSession = "true";
}

function resetBrowserDecodeEvidence() {
  document.documentElement.dataset.audioDecodeCount = "0";
}

function resetBrowserDiarizationEvidence() {
  document.documentElement.dataset.diarizationRequested = "false";
  document.documentElement.dataset.diarizationCompleted = "false";
}

function resetBrowserTranslationEvidence() {
  elements.sourceTranscript.hidden = true;
  elements.sourceTranscriptText.textContent = "";
  document.documentElement.dataset.translationRequested = "false";
  document.documentElement.dataset.translationCompleted = "false";
  document.documentElement.dataset.translationTimingPreserved = "false";
  document.documentElement.dataset.sourceTranscriptRetainedInSession = "false";
}

function renderBrowserResult(contract) {
  elements.transcript.textContent = contract.text || "No speech detected.";
  elements.transcript.hidden = contract.segments.length > 0;
  elements.segmentRows.replaceChildren();
  for (const segment of contract.segments) {
    const row = document.createElement("tr");
    const time = document.createElement("td");
    time.textContent = segmentTime(segment);
    const speaker = document.createElement("td");
    speaker.textContent = segment.speaker ?? "—";
    const text = document.createElement("td");
    text.textContent = segment.text;
    row.append(time, speaker, text);
    elements.segmentRows.append(row);
  }
  elements.segmentTableWrap.hidden = contract.segments.length === 0;
  elements.segmentTable.classList.toggle("no-speakers", !contract.segments.some((segment) => segment.speaker));
}

function updateNativeCommand() {
  updateNativeVisibility();
  // Each entry is one line of the shown command, so a flag stays next to its value.
  const lines = [["native-whisperx", "transcribe", shellQuote(inputPath())]];
  pushOption(lines, "--model", elements.nativeModel.value.trim() || "small");
  pushOption(lines, "--device", elements.nativeDevice.value);
  if (elements.nativeLanguage.value) {
    pushOption(lines, "--language", elements.nativeLanguage.value);
  }

  if (!elements.nativeAlign.checked) {
    lines.push(["--no-align"]);
  } else {
    if (elements.alignmentModel.value.trim()) {
      pushOption(lines, "--align-model", elements.alignmentModel.value.trim());
    }
    if (elements.nativeCharAlign.checked) {
      lines.push(["--return-char-alignments"]);
    }
  }

  if (elements.nativeDiarize.checked) {
    lines.push(["--diarize"]);
    pushNumberOption(lines, "--min-speakers", elements.minSpeakers.value);
    pushNumberOption(lines, "--max-speakers", elements.maxSpeakers.value);
  }

  if (elements.nativeTranslate.checked) {
    lines.push(["--task", "translate"]);
    pushOption(lines, "--translation-model", translationModelId());
    pushOption(lines, "--translation-source-language", translationSource());
    pushOption(lines, "--translation-target-language", translationTarget());
  }

  const formats = [...document.querySelectorAll('input[name="native-format"]:checked')].map((input) => input.value);
  for (const format of formats.length > 0 ? formats : ["json"]) {
    lines.push(["--format", format]);
  }

  elements.nativeCommand.textContent = lines.map((line) => line.join(" ")).join(" \\\n  ");
  elements.summaryAlign.textContent = elements.nativeAlign.checked ? "On" : "Off";
  elements.summaryDiarize.textContent = elements.nativeDiarize.checked ? "On" : "Off";
  elements.summaryTranslate.textContent = elements.nativeTranslate.checked
    ? `${translationSource()} → ${translationTarget()}`
    : "Off";
  elements.copyStatus.textContent = "";

  updateInstallCommand();
  const problems = nativeCommandProblems();
  elements.commandProblems.hidden = problems.length === 0;
  elements.commandProblems.textContent = problems.join(" ");
  elements.copyCommand.disabled = problems.length > 0;
  const hint = nativeCommandHint(formats);
  elements.commandHint.hidden = hint === "";
  elements.commandHint.textContent = hint;
}

/** Combinations that native-whisperx rejects, or that contradict each other. */
function nativeCommandProblems() {
  const problems = [];
  const minimum = positiveInteger(elements.minSpeakers.value);
  const maximum = positiveInteger(elements.maxSpeakers.value);
  if (elements.nativeDiarize.checked && minimum && maximum && minimum > maximum) {
    problems.push("The minimum number of speakers is higher than the maximum.");
  }
  if (elements.nativeTranslate.checked) {
    const pair = opusLanguagePair(translationModelId());
    if (pair && (pair.source !== translationSource() || pair.target !== translationTarget())) {
      problems.push(`This translation model goes from ${languageName(pair.source)} to ${languageName(pair.target)}. Set source and target to ${pair.source} and ${pair.target}, or name another model.`);
    }
    if (elements.nativeLanguage.value && elements.nativeLanguage.value !== translationSource()) {
      problems.push(`The recording is set to ${languageName(elements.nativeLanguage.value)}, but the translation starts from ${languageName(translationSource())}. Make them the same.`);
    }
  }
  return problems;
}

function languageName(code) {
  return languageLabel(code).split(" · ")[0];
}

function nativeCommandHint(formats) {
  const hints = [];
  const language = elements.nativeLanguage.value || (elements.nativeTranslate.checked ? translationSource() : "");
  if (elements.nativeAlign.checked && !elements.alignmentModel.value.trim() && language && language !== "en") {
    hints.push("Word times will be poor: the default alignment model only knows English. Name a model for your language or turn alignment off.");
  }
  if (formats.length === 0) {
    hints.push("No output file is selected, so the command writes JSON.");
  }
  return hints.join(" ");
}

function updateInstallCommand() {
  const device = elements.nativeDevice.value;
  elements.nativeDeviceHint.textContent = {
    auto: "Uses a GPU if the installed program supports it.",
    cpu: "Works everywhere, and is the slowest.",
    cuda: "Needs the CUDA build shown under Install.",
    metal: "Needs the Metal build shown under Install.",
  }[device];
  // The released crate has no Metal feature yet, so Metal installs from the repository.
  elements.installCommand.textContent = device === "metal"
    ? "cargo install --git https://github.com/moritzbrantner/native-whisperx native-whisperx-cli --features metal"
    : `cargo install native-whisperx-cli${device === "cuda" ? " --features cuda" : ""}`;
  elements.installExtra.textContent = { cuda: " and the NVIDIA CUDA toolkit", metal: ", Bun and macOS" }[device] ?? "";
}

function updateNativeVisibility() {
  elements.alignmentOptions.hidden = !elements.nativeAlign.checked;
  elements.diarizationOptions.hidden = !elements.nativeDiarize.checked;
  elements.translationOptions.hidden = !elements.nativeTranslate.checked;
}

function inputPath() {
  const path = elements.nativeInput.value.trim() || "input.wav";
  // A leading dash would be read as an option.
  return path.startsWith("-") ? `./${path}` : path;
}

function translationModelId() {
  return elements.translationModel.value.trim() || "Helsinki-NLP/opus-mt-de-en";
}

function translationSource() {
  return elements.translationSource.value.trim() || "de";
}

function translationTarget() {
  return elements.translationTarget.value.trim() || "en";
}

/** OPUS-MT model names end in their two languages, as in opus-mt-de-en. */
function opusLanguagePair(modelId) {
  const match = /opus-mt-([a-z]{2,3})-([a-z]{2,3})$/.exec(modelId.trim());
  return match ? { source: match[1], target: match[2] } : null;
}

function restoreHfToken() {
  // Remove credentials saved by older versions; tokens now live only in the input.
  try { window.localStorage.removeItem(HF_TOKEN_STORAGE_KEY); } catch { /* Storage may be disabled. */ }
  setHfTokenStatus("");
}
function clearSavedHfToken() {
  elements.hfToken.value = "";
  setHfTokenStatus("Token cleared.");
  updateBrowserButton();
  elements.hfToken.focus();
}

function setHfTokenStatus(message) {
  elements.hfTokenStatus.textContent = message;
}

async function copyText(text, button, status, confirmation) {
  status.hidden = false;
  try {
    await navigator.clipboard.writeText(text);
    status.textContent = confirmation;
  } catch (error) {
    console.error(error);
    status.textContent = "The browser blocked the clipboard. Select the text and copy it yourself.";
    return;
  }
  button.dataset.label ??= button.textContent;
  button.textContent = "Copied";
  setTimeout(() => { button.textContent = button.dataset.label; }, 2000);
}

function pushOption(lines, flag, value) {
  lines.push([flag, shellQuote(value)]);
}

function pushNumberOption(lines, flag, rawValue) {
  const value = positiveInteger(rawValue);
  if (value) {
    lines.push([flag, String(value)]);
  }
}

function positiveInteger(rawValue) {
  const value = Number.parseInt(rawValue, 10);
  return Number.isInteger(value) && value > 0 ? value : null;
}

function shellQuote(value) {
  const text = String(value);
  if (/^[A-Za-z0-9_./:@+-]+$/.test(text)) {
    return text;
  }
  return `'${text.replaceAll("'", `'"'"'`)}'`;
}

function downloadProjection(format, contract, inputName) {
  const baseName = stripExtension(inputName) || "transcript";
  if (format === "native-json") {
    downloadText(`${baseName}.native.json`, `${JSON.stringify(contract, null, 2)}\n`, "application/json;charset=utf-8");
  } else if (format === "txt") {
    downloadText(`${baseName}.txt`, renderPlainText(contract), "text/plain;charset=utf-8");
  } else if (format === "srt") {
    downloadText(`${baseName}.srt`, renderSrt(contract), "application/x-subrip;charset=utf-8");
  } else if (format === "vtt") {
    downloadText(`${baseName}.vtt`, renderVtt(contract), "text/vtt;charset=utf-8");
  }
}

function renderPlainText(contract) {
  const segments = Array.isArray(contract.segments) ? contract.segments : [];
  if (segments.some((segment) => segment.speaker)) {
    return `${segments.map(speakerDecoratedText).join("\n")}\n`;
  }
  return `${contract.text ?? ""}\n`;
}

function renderSrt(contract) {
  return timedSegments(contract)
    .map((segment, index) => `${index + 1}\n${formatTimestamp(segment.startSeconds, ",")} --> ${formatTimestamp(segment.endSeconds, ",")}\n${speakerDecoratedText(segment)}\n`)
    .join("\n");
}

function renderVtt(contract) {
  const cues = timedSegments(contract)
    .map((segment) => `${formatTimestamp(segment.startSeconds, ".")} --> ${formatTimestamp(segment.endSeconds, ".")}\n${speakerDecoratedText(segment)}`)
    .join("\n\n");
  return `WEBVTT\n\n${cues}${cues ? "\n" : ""}`;
}

function speakerDecoratedText(segment) {
  return segment.speaker ? `[${segment.speaker}]: ${segment.text}` : segment.text;
}

function timedSegments(contract) {
  return contract.segments.filter((segment) => Number.isFinite(segment.startSeconds) && Number.isFinite(segment.endSeconds) && segment.endSeconds >= segment.startSeconds);
}

function segmentTime(segment) {
  if (!Number.isFinite(segment.startSeconds) || !Number.isFinite(segment.endSeconds)) {
    return "untimed";
  }
  return `${formatTimestamp(segment.startSeconds, ".")} – ${formatTimestamp(segment.endSeconds, ".")}`;
}

function formatTimestamp(seconds, decimalSeparator) {
  const millis = Math.max(0, Math.round(seconds * 1000));
  const hours = Math.floor(millis / 3_600_000);
  const minutes = Math.floor((millis % 3_600_000) / 60_000);
  const secs = Math.floor((millis % 60_000) / 1000);
  const ms = millis % 1000;
  return `${pad2(hours)}:${pad2(minutes)}:${pad2(secs)}${decimalSeparator}${String(ms).padStart(3, "0")}`;
}

function downloadText(fileName, content, type) {
  const blob = new Blob([content], { type });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = fileName;
  document.body.append(link);
  link.click();
  link.remove();
  URL.revokeObjectURL(url);
}

/** `progress` is a percentage, "busy" for a step of unknown length, or null when idle. */
function setBrowserStatus(message, progress = null, detail = "") {
  // Unchanged text would make screen readers repeat it for every progress event.
  if (elements.browserStatus.textContent !== message) elements.browserStatus.textContent = message;
  elements.browserProgress.hidden = progress === null;
  if (Number.isFinite(progress)) {
    elements.browserProgress.value = clamp(progress, 0, 100);
  } else {
    elements.browserProgress.removeAttribute("value");
  }
  elements.progressDetail.hidden = detail === "";
  elements.progressDetail.textContent = detail;
}

function throwIfCancelled(run) {
  if (run.cancelRequested) {
    throw new BrowserCancellationError();
  }
}

class BrowserCancellationError extends Error {}

function formatBytes(bytes) {
  if (!Number.isFinite(bytes) || bytes < 1024) {
    return `${bytes ?? 0} B`;
  }
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unit = units[0];
  for (let index = 1; index < units.length && value >= 1024; index += 1) {
    value /= 1024;
    unit = units[index];
  }
  return `${value.toFixed(value >= 10 ? 1 : 2)} ${unit}`;
}

function explainError(error) {
  const message = error instanceof Error && error.message ? error.message : String(error);
  if (/failed to fetch|networkerror|load failed|dynamically imported module/i.test(message)) {
    return "a model could not be downloaded. Check your connection, then press Run again.";
  }
  if (/out of memory|allocation failed|device (was |is )?lost/i.test(message)) {
    return "the graphics card ran out of memory. Close other tabs or choose a smaller Whisper model under Model settings.";
  }
  return message;
}

function stripExtension(value) {
  return value.replace(/\.[^.]+$/, "");
}

function pad2(value) {
  return String(value).padStart(2, "0");
}

function clamp(value, min, max) {
  return Math.min(max, Math.max(min, value));
}
