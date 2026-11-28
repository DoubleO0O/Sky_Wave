# M3 task — MIDI core

Work only in the assigned Maustudio worktree. Keep audio-core/project-core boundaries stable.

Implement a dependency-light MIDI core:
- MIDI 1.0 event model with sample, tick, and musical position domains;
- strict Standard MIDI File type 0/1 parser and deterministic writer for note-on/off, CC, program change, tempo, time signature, and SysEx;
- stable note IDs and non-destructive note edits (move, resize, velocity, transpose);
- shared phrase references with explicit make-independent operation;
- tests for malformed bytes, running status, tempo mapping, roundtrip bytes where supported, and shared-vs-independent edits.

No piano-roll UI, external plugin, MIDI device, or audio instrument yet. Use TDD. Run format/tests/build, inspect diff, and commit `feat: add midi core and phrase editing`. Do not spawn agents.
