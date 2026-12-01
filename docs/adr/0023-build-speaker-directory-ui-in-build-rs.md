# ADR 0023: Build the Speaker Directory UI in build.rs instead of committing it

## Status

Accepted (owner decision 2026-12-01). Supersedes ADR 0012.

## Context

ADR 0012 committed the Vite production build under
`crates/native-whisperx-cli/speaker-directory-ui/dist/`, and CI failed when it
went stale. Renovate cannot regenerate that bundle, so every frontend
dependency update failed until someone pushed a rebuilt bundle onto the
Renovate branch by hand, which in turn stopped Renovate from managing it.

## Decision

- The bundle is build output and is no longer committed (`dist/` is ignored).
- A default-on `speaker-directory-ui` cargo feature embeds the UI. With it,
  `crates/native-whisperx-cli/build.rs`:
  - in a source checkout, prepares the pinned browser resources
    (`scripts/prepare-ui-resources.sh`) and UI dependencies when missing, and
    builds the UI with Bun into `OUT_DIR`;
  - in the packaged crate, which ships no UI sources, embeds the prebuilt
    `dist/` that the release job built before `cargo package`.

  Either way it generates the HTML shell and the asset table, so Vite's hashed
  file names never appear in source. A missing Bun fails the build with
  instructions instead of producing a binary without the UI.
- The `standard` feature holds the default backends without the UI. CI and
  evidence jobs that do not exercise the UI build with
  `--no-default-features --features standard,...` and need no Bun.
- Without the feature, `speakers open` serves a placeholder page that says
  the UI was not built in. The API is unchanged.

## Consequences

Default source builds (`cargo build`, `cargo test`, `cargo install --git`) need
Bun, bash, git and network access for the first UI build. `cargo install
native-whisperx-cli` from crates.io does not, because the package ships the
prebuilt UI. Frontend dependency updates land without bundle refreshes.
