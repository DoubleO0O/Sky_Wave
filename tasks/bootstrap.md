# Bootstrap task — new Maustudio repository

You are the bootstrap implementer. Work only in the assigned Maustudio worktree.

Read first:
- `D:\Studio\Maustudio\README.md`
- `D:\Studio\Maustudio\docs\ROADMAP.md`

Create a clean Rust Cargo workspace suitable for a Windows x64 professional audio host. Use small crates and no GUI or plugin dependency yet:

- `crates/audio-core`
- `crates/project-core`
- `crates/host-app`

Requirements:
- Rust stable, edition 2021 or newer supported by installed toolchain.
- `cargo test --workspace` and `cargo build --workspace` must work offline with the existing cache.
- Add a minimal deterministic smoke test in each core crate.
- `host-app` may be a small CLI that reports the project name and exits successfully; do not pretend this is a user-facing DAW.
- Add `docs/ARCHITECTURE.md` explaining crate boundaries and real-time safety direction.
- Add `docs/DECISIONS.md` recording that this is a new project and does not reuse old DAW95 source.
- Do not add GUI, ASIO, VST3, external network dependencies, or placeholder buttons.

Use TDD for any production behavior: write a failing test, run it, then implement the minimum code. Keep the diff inside this task. Format, test, build, inspect the diff, and commit with message `chore: bootstrap maustudio workspace`.

Report in your final response: commit hash, files changed, exact commands and results, and any concern. Do not spawn other agents.
