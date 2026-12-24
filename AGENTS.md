# Agent Instructions

## Read first

- `CONTEXT.md`: use its terms, including the parity terms ([how](docs/agents/domain.md)).
- `docs/architecture.md` with its [module map](docs/architecture.md#module-map), and the ADRs in `docs/adr/` for the area you change.
- The assigned GitHub issue or PRD and the tests next to the behavior you change.
- `docs/agents/tdd-workflow.md` for substantial or TDD-oriented work.

## Boundaries

The linked document owns each rule.

- **Composition only.** A capability that makes sense without Native WhisperX semantics goes to its upstream owner, not here, not even as a first draft ([ADR 0015](docs/adr/0015-composition-only-product-boundary.md)).
- **Product-owned API.** Do not newly expose upstream execution, media, or provider types in config, reports, progress, outcomes, or errors. Canonical cross-project contracts such as `TranscriptionContract` are the exception ([API boundary](docs/architecture.md#public-api-boundary)).
- **Providers and Cargo features** stand for user-visible capabilities or meaningful tradeoffs, not backend technology ([features](docs/architecture.md#feature-flags-and-defaults)).
- **Automatic Workflow Selection** stays narrow and capability-specific. A generic planner, scoring engine, capability graph, or provider negotiation needs an explicit architecture decision ([ownership](docs/architecture.md#native-whisperx-ownership)).
- **Python WhisperX** is only a parity oracle behind the non-default `whisperx-compat` feature, never a silent, automatic, or manual product fallback ([ADR 0016](docs/adr/0016-python-whisperx-is-an-explicit-oracle-only.md)).
- **WhisperX versions.** Track the latest release; gate on the Verified Compatibility Baseline until reconciliation passes ([moving target](docs/architecture.md#moving-whisperx-target)).
- **No new crate** without an independent-versioning reason ([extraction rule](docs/architecture.md#extraction-rule)).

## Working rules

- Keep changes small and behavior-focused. Do not revert unrelated dirty files.
- For bugs, reproduce the failing behavior before fixing where practical.
- Run the narrowest meaningful check first, then the broader ones before handoff when feasible:

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --workspace --no-default-features
python3 scripts/check-product-boundary.py
```

## Unreleased upstream changes

Use source mode ([`docs/source-development.md`](docs/source-development.md)) with sibling checkouts at the exact pinned revisions.

- Do not publish crates to unblock feature work; registry-only verification is a release gate. Older tickets that say otherwise are superseded: reconcile them ([rule](docs/agents/source-first-ticket-rule.md)).
- Do not add private-repository tokens or authenticated Git fallback for hosted CI.
- Touch at most two upstream repositories unless broader migration scope was assigned.
