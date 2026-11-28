# M0 task — deterministic audio project slice

You are the M0 implementer. Work only in the assigned Maustudio worktree. Read `README.md`, `docs/ROADMAP.md`, and the existing crate code.

Build the first real vertical slice without GUI or real-time device code:

1. In `audio-core`, define a small, explicit PCM model for interleaved f32 audio with sample rate, channel count, and frames. Reject mismatched lengths, zero channels, and invalid sample rates.
2. Add a deterministic sine test fixture helper only in tests or test support; do not ship commercial or external audio.
3. In `project-core`, define a timeline clip with stable ID, source start frame, timeline start frame, frame length, gain, and channel mapping. Implement non-destructive clip placement and bounded rendering into an output buffer.
4. Implement a minimal versioned JSON project document containing project sample rate, tracks, clips, and source references. Save atomically through a temporary file and load without replacing a caller's valid in-memory document on decode failure.
5. In `host-app`, add CLI commands or a deterministic example path that renders a generated test project to a PCM WAV file. WAV output must have correct RIFF/fmt/data fields, little-endian samples, and an explicit refusal for unsupported formats.
6. Add integration tests proving: clip render placement, gain, save/load roundtrip, malformed project rejection, and WAV header/data consistency.

Do not implement Windows audio, MIDI, VST3, GUI, automation, or undo yet. Use only dependencies already available offline or the Rust standard library if practical. Follow TDD: each behavior test must be observed failing before implementation. Format, run all workspace tests, build all workspace crates, inspect the diff, and commit `feat: implement m0 deterministic audio project slice`.

Report commit hash, exact commands/results, sample output path if generated, and concerns. Do not spawn agents.
