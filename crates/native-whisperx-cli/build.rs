//! Embeds the Speaker Directory React UI.
//!
//! The UI bundle is build output and is not committed. With the default-on
//! `speaker-directory-ui` feature this script provides it in one of two ways:
//!
//! - In a source checkout (`speaker-directory-ui/src` exists) it builds the UI
//!   with Bun into `OUT_DIR`: it prepares the pinned browser resources and
//!   installs UI dependencies when they are missing, then runs `vite build`.
//! - In a packaged crate (crates.io), which ships no UI sources, it embeds the
//!   prebuilt `speaker-directory-ui/dist` that the release job built before
//!   `cargo package`, so `cargo install` works without Bun.
//!
//! A missing Bun fails the build with instructions. Without the feature the
//! binary serves a page explaining that the UI was not built in.
//!
//! Either way the script writes `speaker_directory_assets.rs` to `OUT_DIR`,
//! defining the HTML shell and the asset table, so Vite's hashed file names
//! never appear in source.

use std::{
    env,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    if let Err(error) = run() {
        panic!("{error}");
    }
}

fn run() -> Result<(), String> {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);
    let out_dir = PathBuf::from(env::var("OUT_DIR").map_err(|e| e.to_string())?);
    let ui_dir = manifest_dir.join("speaker-directory-ui");
    let generated = out_dir.join("speaker_directory_assets.rs");

    if env::var_os("CARGO_FEATURE_SPEAKER_DIRECTORY_UI").is_none() {
        return write(&generated, &disabled_module());
    }

    let dist = if ui_dir.join("src").is_dir() {
        build_from_source(&manifest_dir, &ui_dir, &out_dir)?
    } else {
        let dist = ui_dir.join("dist");
        println!("cargo:rerun-if-changed={}", dist.display());
        if !dist.join("index.html").is_file() {
            return Err(format!(
                "The speaker-directory-ui feature is enabled, but this package has neither the UI sources nor a prebuilt {}. Rebuild the package with the UI built first, or disable the feature (--no-default-features).",
                dist.display()
            ));
        }
        dist
    };

    write(&generated, &assets_module(&dist)?)
}

fn build_from_source(
    manifest_dir: &Path,
    ui_dir: &Path,
    out_dir: &Path,
) -> Result<PathBuf, String> {
    let repo_root = manifest_dir.join("../..");
    let mut inputs = vec![
        ui_dir.join("package.json"),
        ui_dir.join("bun.lock"),
        ui_dir.join("index.html"),
        ui_dir.join("vite.config.ts"),
        ui_dir.join("tsconfig.json"),
        repo_root.join("scripts/browser-source-revisions.sh"),
        repo_root.join("scripts/prepare-ui-resources.sh"),
    ];
    collect_files(&ui_dir.join("src"), &mut inputs)
        .map_err(|e| format!("Failed to inspect UI sources: {e}"))?;
    for path in &inputs {
        println!("cargo:rerun-if-changed={}", path.display());
    }

    // Pinned audio-analysis browser resources (ignored vendor/ directory).
    if !ui_dir.join("vendor/pyannote-resources.js").is_file() {
        run_tool(
            Command::new("bash").arg(repo_root.join("scripts/prepare-ui-resources.sh")),
            ui_dir,
            "bash scripts/prepare-ui-resources.sh",
        )?;
    }
    if !ui_dir.join("node_modules").is_dir() {
        run_tool(
            Command::new("bun").args(["install", "--frozen-lockfile"]),
            ui_dir,
            "bun install --frozen-lockfile",
        )?;
    }

    let dist = out_dir.join("speaker-directory-ui");
    run_tool(
        Command::new("bun")
            .args(["x", "vite", "build", "--emptyOutDir", "--outDir"])
            .arg(&dist),
        ui_dir,
        "bun x vite build",
    )?;
    Ok(dist)
}

fn run_tool(command: &mut Command, dir: &Path, label: &str) -> Result<(), String> {
    let output = command.current_dir(dir).output().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => format!(
            "`{label}` could not start: Bun (and bash) are required to build the Speaker Directory UI that the default `speaker-directory-ui` feature embeds.\nInstall Bun (https://bun.sh) and rerun, or build without the UI using --no-default-features."
        ),
        _ => format!("Failed to start `{label}`: {error}"),
    })?;
    if output.status.success() {
        return Ok(());
    }
    let mut message = format!("`{label}` failed in {}.", dir.display());
    for (name, stream) in [("stdout", &output.stdout), ("stderr", &output.stderr)] {
        let text = String::from_utf8_lossy(stream);
        if !text.trim().is_empty() {
            let _ = write!(message, "\n{name}:\n{}", text.trim());
        }
    }
    Err(message)
}

fn assets_module(dist: &Path) -> Result<String, String> {
    let index = dist.join("index.html");
    let mut module = format!(
        "const SPEAKER_DIRECTORY_REACT_HTML: &str = include_str!({:?});\nconst SPEAKER_DIRECTORY_REACT_ASSETS: &[SpeakerDirectoryAsset] = &[\n",
        path_string(&index)?
    );
    let mut assets = Vec::new();
    collect_files(&dist.join("assets"), &mut assets)
        .map_err(|e| format!("Failed to list UI assets: {e}"))?;
    assets.sort();
    for asset in assets {
        let relative = asset
            .strip_prefix(dist)
            .map_err(|e| e.to_string())?
            .to_str()
            .ok_or("non-UTF-8 asset path")?
            .replace('\\', "/");
        let _ = writeln!(
            module,
            "    SpeakerDirectoryAsset {{ path: {:?}, content_type: {:?}, body: include_bytes!({:?}) }},",
            format!("/{relative}"),
            content_type(&asset),
            path_string(&asset)?
        );
    }
    module.push_str("];\n");
    Ok(module)
}

fn disabled_module() -> String {
    let html = "<!doctype html>\n<html lang=\"en\">\n  <head>\n    <meta charset=\"UTF-8\" />\n    <title>Speaker Directory</title>\n  </head>\n  <body>\n    <p>This native-whisperx binary was built without the <code>speaker-directory-ui</code> feature, so the Speaker Directory UI is not available.</p>\n  </body>\n</html>\n";
    format!("const SPEAKER_DIRECTORY_REACT_HTML: &str = {html:?};\nconst SPEAKER_DIRECTORY_REACT_ASSETS: &[SpeakerDirectoryAsset] = &[];\n")
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        Some("wasm") => "application/wasm",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

fn path_string(path: &Path) -> Result<String, String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("non-UTF-8 path: {}", path.display()))
}

fn write(path: &Path, contents: &str) -> Result<(), String> {
    fs::write(path, contents).map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

fn collect_files(dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_files(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}
