//! Fixture preparation for CLI runs.

use native_whisperx::AlignmentConfig;

use super::*;

pub(super) fn prepare_fixture_for_cli_run(
    fixture: &mut ParityFixtureCase,
    root: &Path,
    whisperx_command: Option<&PathBuf>,
    model_dir: &Path,
    model_cache_only: bool,
) {
    fixture.input = root.join(&fixture.input);
    if let Some(command) = whisperx_command {
        fixture.whisperx.command = command.clone();
    }
    for path in [
        &mut fixture.whisperx.command_wrapper,
        &mut fixture.native_asr.whisper_bundle,
        &mut fixture.alignment.model_bundle,
        &mut fixture.translation.model_bundle,
        &mut fixture.vad.model_bundle,
        &mut fixture.diarization.model_bundle,
        &mut fixture.diarization.speaker_embedding_model_bundle,
    ] {
        resolve_under_root(path, root);
    }
    apply_model_options(
        &mut fixture.native_asr,
        &mut fixture.alignment,
        &mut fixture.translation,
        Some(model_dir),
        model_cache_only,
    );
    default_bench_output_dir(&mut fixture.output, root, &fixture.name);
}

pub(super) fn prepare_multi_input_fixture_for_cli_run(
    fixture: &mut ParityMultiInputFixtureCase,
    root: &Path,
    whisperx_command: Option<&PathBuf>,
    model_dir: &Path,
    model_cache_only: bool,
) -> anyhow::Result<()> {
    if fixture.inputs.is_empty() {
        anyhow::bail!(
            "parity benchmark multi-input case `{}` must contain at least one input",
            fixture.name
        );
    }
    if fixture.output.basename.is_some() {
        anyhow::bail!(
            "parity benchmark multi-input case `{}` cannot set output.basename",
            fixture.name
        );
    }
    for input in &mut fixture.inputs {
        *input = root.join(&input);
    }
    if let Some(command) = whisperx_command {
        fixture.whisperx.command = command.clone();
    }
    for path in [
        &mut fixture.whisperx.command_wrapper,
        &mut fixture.native_asr.whisper_bundle,
        &mut fixture.alignment.model_bundle,
        &mut fixture.translation.model_bundle,
        &mut fixture.vad.model_bundle,
        &mut fixture.diarization.model_bundle,
        &mut fixture.diarization.speaker_embedding_model_bundle,
    ] {
        resolve_under_root(path, root);
    }
    apply_model_options(
        &mut fixture.native_asr,
        &mut fixture.alignment,
        &mut fixture.translation,
        Some(model_dir),
        model_cache_only,
    );
    default_bench_output_dir(&mut fixture.output, root, &fixture.name);
    Ok(())
}

fn resolve_under_root(path: &mut Option<PathBuf>, root: &Path) {
    if let Some(path) = path {
        *path = root.join(&path);
    }
}

fn default_bench_output_dir(output: &mut OutputConfig, root: &Path, case_name: &str) {
    output
        .output_dir
        .get_or_insert_with(|| root.join("out").join("parity-bench").join(case_name));
}

pub(super) fn apply_model_options(
    asr: &mut AsrConfig,
    alignment: &mut AlignmentConfig,
    translation: &mut TranslationConfig,
    model_dir: Option<&Path>,
    model_cache_only: bool,
) {
    if let Some(model_dir) = model_dir {
        asr.model_dir = Some(model_dir.to_path_buf());
        alignment.model_dir = Some(model_dir.to_path_buf());
        translation.model_dir = Some(model_dir.to_path_buf());
    }
    if model_cache_only {
        asr.model_cache_only = true;
        alignment.model_cache_only = true;
        translation.model_cache_only = true;
    }
}
