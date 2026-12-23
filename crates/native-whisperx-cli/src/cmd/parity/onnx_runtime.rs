//! Finds the ONNX Runtime library of the WhisperX environment for parity workers.

use super::*;

/// Read by ONNX Runtime itself. A value set by the caller always wins.
pub(super) const ORT_DYLIB_PATH: &str = "ORT_DYLIB_PATH";

/// The library to hand to a worker, or `None` when the caller already set one
/// or the case needs none.
pub(super) fn inferred_ort_dylib_path(
    vad: &VadConfig,
    diarization: &DiarizationConfig,
    whisperx: &WhisperxOracleConfig,
) -> Option<PathBuf> {
    inferred_ort_dylib_path_with_env(vad, diarization, whisperx, std::env::var_os(ORT_DYLIB_PATH))
}

pub(super) fn inferred_ort_dylib_path_with_env(
    vad: &VadConfig,
    diarization: &DiarizationConfig,
    whisperx: &WhisperxOracleConfig,
    ort_dylib_path: Option<OsString>,
) -> Option<PathBuf> {
    if ort_dylib_path.is_some() {
        return None;
    }
    let uses_native_onnx_vad = matches!(vad.method, VadMethod::Silero | VadMethod::Pyannote)
        || (vad.selection.is_automatic() && diarization.enabled);
    if !uses_native_onnx_vad {
        return None;
    }
    let env_root = whisperx.command.parent()?.parent()?;
    find_onnxruntime_dylib(env_root)
}

fn find_onnxruntime_dylib(env_root: &Path) -> Option<PathBuf> {
    let lib_dir = env_root.join("lib");
    let mut candidates = Vec::new();
    for python_dir in fs::read_dir(&lib_dir).ok()?.filter_map(Result::ok) {
        let file_name = python_dir.file_name();
        if !file_name.to_string_lossy().starts_with("python") {
            continue;
        }
        let capi_dir = python_dir
            .path()
            .join("site-packages")
            .join("onnxruntime")
            .join("capi");
        let Ok(entries) = fs::read_dir(capi_dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name.starts_with("libonnxruntime.so") || name.starts_with("libonnxruntime.dylib") {
                candidates.push(path);
            }
        }
    }
    candidates.sort();
    candidates.into_iter().next()
}
