# Decisions

## New project origin

Maustudio is a new Rust project created from an empty repository baseline. The implementation does not reuse old DAW95 source code, assets, or proprietary implementation details.

The plugin boundary is intentionally scan/state-only for M5. The workspace has no reviewed local VST3 SDK build dependency, so Maustudio does not load, instantiate, process, or edit installed `.vst3` binaries. Plugin identity, architecture, bus/parameter descriptors, availability, opaque state, and parameter snapshots are preserved in project files; unavailable plugins reopen as explicit unavailable snapshots rather than being treated as compatible.

## M1 Windows audio boundary

The M1 slice defines the portable `AudioDevice` and `AudioStream` boundary and a deterministic dummy backend. The Windows-only WASAPI module exposes the intended enumeration and open boundary but returns `AudioError::WasapiUnavailable` until a sanctioned Windows bindings crate is available in the local dependency cache and the adapter can be compiled and exercised on Windows. No WASAPI hardware success is claimed by this slice.
