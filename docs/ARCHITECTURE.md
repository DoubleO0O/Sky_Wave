# Architecture

## Workspace shape

- `audio-core` owns audio-domain types and algorithms. It is a library crate with no platform, GUI, or plugin dependency.
- `project-core` owns the project model and persistence-facing domain concepts. It remains independent from the host process and audio device APIs.
- `host-app` is the current executable boundary. It wires the project domain into a keyboard-driven CLI for project creation/open/save, timeline inspection, deterministic WAV export, and explicit device errors. The CLI fallback is not a Windows desktop UI; native UI and platform integration remain pending.

Dependencies point toward domain crates. The host may depend on project and audio crates as features arrive, while the core crates must remain usable without Windows UI or plugin SDKs.

## Real-time safety direction

Future audio processing code will use preallocated data, bounded work, and explicit ownership across the audio callback boundary. The real-time path must avoid blocking locks, filesystem and network I/O, heap allocation during processing, and unbounded logging. Project editing, persistence, device management, and other control-plane work belong outside the callback and communicate through bounded, lock-free or message-based interfaces where appropriate.

The mixer graph is currently a deterministic offline/control-plane renderer. Its render methods allocate per render and must not be called from a real-time audio callback. It reports latency metadata but does not implement latency compensation. This boundary does not claim real-time safety or hardware audio-host behavior until a separately tested preallocated callback engine exists.

The plugin boundary is currently scan/state-only. `plugin-core` defines plugin identity, architecture, buses, parameters, availability, and opaque state contracts without loading a VST3 binary. `project-core` persists plugin snapshots so an unavailable plugin can be reopened without losing state. No VST3 SDK, plugin processing, or native editor compatibility is claimed.
