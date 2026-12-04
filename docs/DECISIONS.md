# Decisions

## New project origin

Maustudio is a new Rust project created from an empty repository baseline. The implementation does not reuse old DAW95 source code, assets, or proprietary implementation details.

The plugin boundary is intentionally scan/state-only for M5. The workspace has no reviewed local VST3 SDK build dependency, so Maustudio does not load, instantiate, process, or edit installed `.vst3` binaries. Plugin identity, architecture, bus/parameter descriptors, availability, opaque state, and parameter snapshots are preserved in project files; unavailable plugins reopen as explicit unavailable snapshots rather than being treated as compatible.

## M1 Windows audio boundary

The M1 slice defines the portable `AudioDevice` and `AudioStream` boundary and a deterministic dummy backend. The Windows-only WASAPI module exposes the intended enumeration and open boundary but returns `AudioError::WasapiUnavailable` until a sanctioned Windows bindings crate is available in the local dependency cache and the adapter can be compiled and exercised on Windows. No WASAPI hardware success is claimed by this slice.

## M6 command-line fallback and Windows UI blocker

The first runnable host shell is a keyboard-driven CLI that supports creating/opening a project, inspecting tracks and clips, saving/reopening, and exporting the built-in deterministic example to WAV. Playback reports the unavailable WASAPI backend; the dummy backend is never presented as physical sound output. Export rejects source formats, plugins, and crossfades that it cannot render, and limits in-memory renders to ten minutes.

The current executor is Debian Linux. The `x86_64-pc-windows-msvc` target is installed and `cargo check --workspace --target x86_64-pc-windows-msvc --offline` passes, but the workspace has no GUI framework or Windows bindings in its dependency graph, and this environment has no MSVC linker, Windows SDK, or desktop session. A native Win32/Direct2D UI and hardware playback therefore cannot be built and exercised here. M6's native UI remains blocked; see `docs/M6-UI-BLOCKER.md` for the exact boundary and next prerequisite.
