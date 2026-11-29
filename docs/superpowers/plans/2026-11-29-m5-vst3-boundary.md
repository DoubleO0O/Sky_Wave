# M5 VST3 Boundary Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add an honest, dependency-free plugin scan/state boundary without claiming VST3 processing or editor compatibility.

**Architecture:** `plugin-core` defines portable plugin identity, buses, parameters, scan results, opaque state, host mode, and interface traits. `project-core` owns persisted plugin snapshots inside `Project`, including unavailable plugins and opaque state. No SDK or commercial plugin is loaded; Windows/VST3 runtime integration remains explicitly unavailable.

**Tech Stack:** Rust 2021 workspace, no new external dependency, handcrafted existing project JSON format extended compatibly with an optional `plugins` array.

**Spec:** `tasks/m5-vst3.md`

## Global Constraints

- Do not download or install an SDK or plugin.
- Do not claim VST3 compatibility or fake processing.
- Preserve opaque state and parameter snapshots when a plugin is unavailable.
- Keep scan failures and unsupported architecture explicit.

## Review Focus

- Old project files without `plugins` must still load with an empty list.
- Unknown/unavailable plugin states must round-trip without losing bytes or parameters.
- Scan-only APIs must not instantiate or process binaries.
- Invalid parameter values and duplicate identifiers must fail clearly.
- JSON escaping and malformed plugin documents must fail closed.

---

### Task 1: Add portable plugin boundary

**Files:**
- Create: `crates/plugin-core/Cargo.toml`
- Create: `crates/plugin-core/src/lib.rs`
- Create: `crates/plugin-core/tests/boundary.rs`
- Modify: `Cargo.toml`

- [x] Define `PluginIdentity`, `PluginArchitecture`, `PluginBus`, `PluginParameter`, `PluginDescriptor`, `PluginState`, `ParameterSnapshot`, `PluginAvailability`, `PluginHostMode`, `PluginInstance`, `PluginView`, `PluginScanner`, and scan failure/result types.
- [x] Test scan failure, unsupported architecture, state preservation, and parameter validation.
- [x] Run focused tests, then workspace tests/build.

### Task 2: Persist plugin snapshots in projects

**Files:**
- Modify: `crates/project-core/Cargo.toml`
- Modify: `crates/project-core/src/lib.rs`
- Modify: `crates/project-core/tests/project.rs`

- [x] Add `Project.plugins` and compatible constructors/accessors.
- [x] Serialize and parse plugin identity, availability, parameters, and opaque bytes; missing `plugins` means empty.
- [x] Test unavailable-plugin reopen preservation and malformed plugin data rejection.
- [x] Run the full project-core suite.

### Task 3: Document honest runtime boundary

**Files:**
- Modify: `docs/ARCHITECTURE.md`
- Modify: `docs/DECISIONS.md`

- [x] State that the current boundary is scan/state-only and no SDK/runtime processing is implemented.
- [x] Record that local installed VST3 binaries were not loaded or modified.

### Task 4: Verify and commit

- [x] Run `cargo fmt --all -- --check`.
- [x] Run `cargo test --workspace --offline`.
- [x] Run `cargo build --workspace --offline`.
- [x] Run `git diff --check` and inspect scope.
- [x] Commit `feat: add honest plugin host boundary and state preservation`.
