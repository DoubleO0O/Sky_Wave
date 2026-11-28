# M5 task — VST3 boundary

Work only in the assigned Maustudio worktree. This task must respect VST3 licensing and Windows ABI boundaries.

Implement the smallest honest plugin abstraction:
- `PluginInstance`, `PluginBus`, `PluginState`, `PluginView`, and `PluginHostMode` interfaces;
- scan-only process boundary protocol with explicit plugin identity, architecture, buses, parameters, latency, and failure states;
- preserve opaque state blobs and parameter snapshots in project-core without dropping them when a plugin is unavailable;
- if a legally available and locally buildable VST3 SDK is already present, add a minimal scan/instantiate proof behind a feature flag; otherwise do not download, install, or invent a mock that claims compatibility;
- tests for state preservation, unsupported architecture, scan failure, and unavailable plugin reopen behavior.

No commercial plugins, no VST2, no fake successful processing, no GUI editor yet. Use TDD, format/tests/build, inspect diff, commit `feat: add honest plugin host boundary and state preservation`, and document licensing/runtime blockers. Do not spawn agents.
