# M6 Windows desktop UI blocker

## Current delivery

The host launches into a keyboard-driven CLI. It can create or open a project at a Unicode path containing spaces, list its tracks and timeline clips, save and reopen the project, and export the built-in deterministic 440 Hz mono example as WAV. `play` returns a visible device-unavailable error because the WASAPI adapter is still an explicit stub. The dummy backend is not treated as audible playback.

The CLI exports only the built-in example source. It rejects external sources, plugin processing, and crossfades rather than silently dropping them. Its in-memory export limit is ten minutes. The shell exposes only implemented commands; it does not present inactive desktop controls.

## Why the native UI is blocked

- The selected execution environment is Debian 13 Linux.
- The host target is `x86_64-unknown-linux-gnu`; `x86_64-pc-windows-msvc` is installed for compile-only checks.
- `Cargo.toml` and `Cargo.lock` contain no GUI framework or Windows API binding.
- This environment has no MSVC linker, Windows SDK, Windows desktop session, or real Windows audio device for link and runtime checks.
- The existing Windows-only WASAPI boundary returns `AudioError::WasapiUnavailable`.

`cargo check --workspace --target x86_64-pc-windows-msvc --offline` passes, which checks Rust code for the Windows target but does not produce a runnable Windows executable or verify the UI/audio path. The other conditions prevent an honest offline build and runtime verification of the requested Win32/Direct2D desktop shell and physical audio playback. The CLI fallback is the verified boundary for this M6 slice; it is not described as a desktop application.

## Next prerequisite

Choose an approved Windows GUI binding that can be built from the available offline dependency cache, or provide a Windows x64 development environment with the required SDK and a testable UI session. Then implement and verify the native window, keyboard focus, timeline rendering, project path, export, and visible device error there before marking the Windows UI complete.
