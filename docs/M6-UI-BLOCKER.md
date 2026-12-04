# M6 Windows desktop UI and audio status

## Current delivery

The Windows host now opens a minimal native Win32 window with a button that requests a one-second, 440 Hz tone through the default Windows output device. If no waveform output device is present, or Windows refuses playback, the window shows a specific Chinese error. The tone is prepared as mono 48 kHz PCM16 in memory and played on a worker thread so the window remains responsive. The non-Windows host remains a keyboard-driven CLI; it can create or open a project at a Unicode path containing spaces, list its tracks and timeline clips, save and reopen the project, and export the built-in deterministic example as WAV.

The short tone uses Windows' legacy `PlaySound` waveform API only as an initial audible smoke probe. It does not replace the real-time audio engine: WASAPI is still not implemented, and no physical playback has been verified on the GitHub-hosted Windows runner. The Windows CI build and the waveform-format test check compilation and sample data, not that speakers actually produced sound. The dummy backend is not treated as audible playback.

The CLI exports only the built-in example source. It rejects external sources, plugin processing, and crossfades rather than silently dropping them. Its in-memory export limit is ten minutes. The shell exposes only implemented commands; it does not present inactive desktop controls.

## Remaining verification and UI work

- The workspace uses direct Win32 FFI and adds no GUI dependency.
- The Windows hosted workflow has linked and tested the Windows x64 workspace.
- This Linux execution environment cannot launch the Windows window or produce sound through the user's output device.
- The project new/open/save/reopen flow, Chinese path handling, visible timeline, and WAV export are not yet connected to the native window.
- The existing WASAPI boundary still returns `AudioError::WasapiUnavailable`.

The Windows hosted build proves the native code links for Windows x64, but it does not verify the window interaction or audible playback on a physical device. The CLI remains available on non-Windows systems as a truthful fallback.

## Next steps

1. Connect project creation/opening, Chinese path save/reopen, timeline display, and WAV export to the native window.
2. Launch the Windows build on a Windows desktop and confirm the tone is audible; confirm the no-device error by running without an available output device.
3. Replace the temporary waveform smoke probe with a Windows-tested WASAPI real-time backend before treating playback as production audio.
