# Architecture

## Workspace shape

- `audio-core` owns audio-domain types and algorithms. It is a library crate with no platform, GUI, or plugin dependency.
- `project-core` owns the project model and persistence-facing domain concepts. It remains independent from the host process and audio device APIs.
- `host-app` is the current executable boundary. It wires the project domain into a small CLI smoke entry point and will later own process lifecycle and platform integration.

Dependencies point toward domain crates. The host may depend on project and audio crates as features arrive, while the core crates must remain usable without Windows UI or plugin SDKs.

## Real-time safety direction

Future audio processing code will use preallocated data, bounded work, and explicit ownership across the audio callback boundary. The real-time path must avoid blocking locks, filesystem and network I/O, heap allocation during processing, and unbounded logging. Project editing, persistence, device management, and other control-plane work belong outside the callback and communicate through bounded, lock-free or message-based interfaces where appropriate.

This bootstrap intentionally contains no real-time engine yet. The boundaries document the direction without claiming audio-host behavior that has not been implemented.
