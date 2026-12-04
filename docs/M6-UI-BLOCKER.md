# M6 Windows desktop UI and audio status

## Current delivery

The Windows host opens a native Win32 window with controls to create a project, open an existing project, save, export WAV, and play the one-second example tone. The file dialogs preserve Unicode paths; the timeline draws track lanes, clip positions, and a seconds ruler. The non-Windows host remains a keyboard-driven CLI with the same project and WAV operations.

The shell also has first-pass Piano Roll, Mixer, and Plugin pages. Piano Roll can add a small set of in-memory MIDI preview notes, but the current project format does not persist them. Mixer controls adjust a temporary `audio-core` graph, but that graph is not yet used by playback or WAV rendering. The Plugin page displays stored plugin snapshots; it does not scan, instantiate, process, or open VST3 editor windows. These pages establish native UI surfaces and explicitly label those limits.

The tone is a one-second, 440 Hz mono 48 kHz PCM16 signal, built in memory and played on a worker thread so the window remains responsive. If Windows reports no waveform output device, or refuses playback, the window shows a specific Chinese error. Saving a new project writes it immediately; opening a project reloads it from the chosen path, and the saved path remains visible in the window.

The short tone uses Windows' legacy `PlaySound` waveform API only as an initial audible smoke probe. It does not replace the real-time audio engine: WASAPI is still not implemented, and no physical playback has been verified on the GitHub-hosted Windows runner. The Windows CI build and the waveform-format test check compilation and sample data, not that speakers actually produced sound. The dummy backend is not treated as audible playback.

The CLI exports only the built-in example source. It rejects external sources, plugin processing, and crossfades rather than silently dropping them. Its in-memory export limit is ten minutes. The shell exposes only implemented commands; it does not present inactive desktop controls.

## Remaining verification and UI work

- The workspace uses direct Win32 FFI and adds no GUI dependency.
- The Windows hosted workflow has linked and tested the Windows x64 workspace.
- This Linux execution environment cannot launch the Windows window or produce sound through the user's output device.
- The Windows window and file dialogs have not yet been launched interactively in a desktop session.
- The tone has not yet been confirmed through a physical speaker or headset.
- The existing WASAPI boundary still returns `AudioError::WasapiUnavailable`.

The Windows hosted build proves the native code links for Windows x64, but it does not verify the window interaction or audible playback on a physical device. The CLI remains available on non-Windows systems as a truthful fallback.

## Next steps

1. Launch the Windows build on a Windows desktop and exercise create/open/save/reopen, Chinese paths, timeline rendering, and WAV export.
2. Confirm the tone is audible; confirm the no-device error on a system without an available output device.
3. Replace the temporary waveform smoke probe with a Windows-tested WASAPI real-time backend before treating playback as production audio.
