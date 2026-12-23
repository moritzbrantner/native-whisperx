//! Finds the model caches other tools share with this process.
//!
//! Nothing here downloads. Callers decide whether a `model_dir` replaces the
//! Hugging Face hub cache or is searched before it.

use std::env::var_os;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// `HF_HOME/hub`, else `$HOME/.cache/huggingface/hub`.
pub(crate) fn hugging_face_hub_cache() -> Option<PathBuf> {
    hub_cache_from(var_os("HF_HOME"), var_os("HOME"))
}

fn hub_cache_from(hf_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    hf_home
        .map(PathBuf::from)
        .or_else(|| home.map(|home| PathBuf::from(home).join(".cache/huggingface")))
        .map(|hf_home| hf_home.join("hub"))
}

/// `TORCH_HOME`, else `$XDG_CACHE_HOME/torch`, else `$HOME/.cache/torch`, as
/// PyTorch resolves its hub cache.
pub(crate) fn torch_home() -> Option<PathBuf> {
    torch_home_from(
        var_os("TORCH_HOME"),
        var_os("XDG_CACHE_HOME"),
        var_os("HOME"),
    )
}

fn torch_home_from(
    torch_home: Option<OsString>,
    xdg_cache_home: Option<OsString>,
    home: Option<OsString>,
) -> Option<PathBuf> {
    torch_home
        .map(PathBuf::from)
        .or_else(|| xdg_cache_home.map(|cache| PathBuf::from(cache).join("torch")))
        .or_else(|| home.map(|home| PathBuf::from(home).join(".cache/torch")))
}

/// Directories under `root` that may hold `model_id`, best match first.
///
/// The first entry is always `root` itself, for a directory that holds exactly
/// one model. Then come the `org--name` layout, the snapshot `refs/main` names,
/// and every other cached snapshot.
pub(crate) fn model_dir_candidates(root: &Path, model_id: &str) -> Vec<PathBuf> {
    let flat_id = model_id.replace('/', "--");
    let mut candidates = vec![root.to_path_buf(), root.join(&flat_id)];
    let snapshots = root.join(format!("models--{flat_id}")).join("snapshots");
    if let Ok(snapshot) = std::fs::read_to_string(snapshots.with_file_name("refs").join("main")) {
        candidates.push(snapshots.join(snapshot.trim()));
    }
    if let Ok(entries) = std::fs::read_dir(&snapshots) {
        candidates.extend(entries.flatten().map(|entry| entry.path()));
    }
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_cache_variables_win_over_home() {
        let var = |value: &str| Some(OsString::from(value));

        assert_eq!(
            hub_cache_from(var("/hf"), var("/home/me")),
            Some(PathBuf::from("/hf/hub"))
        );
        assert_eq!(
            hub_cache_from(None, var("/home/me")),
            Some(PathBuf::from("/home/me/.cache/huggingface/hub"))
        );
        assert_eq!(hub_cache_from(None, None), None);

        assert_eq!(
            torch_home_from(var("/torch"), var("/cache"), var("/home/me")),
            Some(PathBuf::from("/torch"))
        );
        assert_eq!(
            torch_home_from(None, var("/cache"), var("/home/me")),
            Some(PathBuf::from("/cache/torch"))
        );
        assert_eq!(
            torch_home_from(None, None, var("/home/me")),
            Some(PathBuf::from("/home/me/.cache/torch"))
        );
    }

    #[test]
    fn candidates_prefer_the_snapshot_named_by_refs_main() {
        let root = tempfile::tempdir().expect("tempdir");
        let repo = root.path().join("models--org--name");
        for snapshot in ["aaa", "bbb"] {
            std::fs::create_dir_all(repo.join("snapshots").join(snapshot)).expect("snapshot");
        }
        std::fs::create_dir_all(repo.join("refs")).expect("refs");
        std::fs::write(repo.join("refs/main"), "bbb\n").expect("ref");

        let candidates = model_dir_candidates(root.path(), "org/name");

        assert_eq!(
            candidates[..3],
            [
                root.path().to_path_buf(),
                root.path().join("org--name"),
                repo.join("snapshots/bbb"),
            ]
        );
        assert!(candidates[3..].contains(&repo.join("snapshots/aaa")));
    }
}
