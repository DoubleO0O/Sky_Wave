# M1 task — Windows real-time audio spike

Work only in the assigned Maustudio worktree. Read roadmap and existing crates. This is a real implementation slice, not a mock.

Add a Windows-only audio backend boundary with a portable dummy backend for tests:
- Define an `AudioDevice`/`AudioStream` trait or equivalent in `audio-core` with explicit sample rate, channel layout, buffer period, start/stop, and error states.
- Implement a deterministic dummy backend that exercises callback ownership and stop cleanup without allocating or locking inside the callback.
- On Windows, add the smallest documented WASAPI device enumeration/playback boundary using the existing Rust toolchain and sanctioned Windows APIs. If the local SDK/dependency cache cannot support a safe implementation, implement the interface and dummy backend, record the exact blocker, and do not fake WASAPI success.
- Add tests for start, stop, duplicate stop, device unavailable, buffer-size negotiation, and callback completion.
- Keep UI, MIDI, VST3, and recording-to-disk out of this task.

Use TDD. Run formatter, workspace tests, workspace build, inspect diff, and commit `feat: add audio backend boundary and windows playback slice` only if the agreed capability is actually verified. Report any unverified hardware boundary clearly. Do not spawn agents.
