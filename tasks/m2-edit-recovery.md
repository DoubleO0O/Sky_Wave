# M2 task — non-destructive editing and recovery

Work only in the assigned Maustudio worktree. Extend the existing M0 project model without changing its meanings.

Implement:
- immutable clip edit commands for move, trim, gain, and crossfade metadata;
- command-based undo/redo with bounded history and coalescing for repeated fader changes;
- versioned autosave/recovery generation files with atomic replacement;
- malformed or truncated recovery files must leave the last known-good document untouched;
- tests for roundtrip, undo/redo, coalescing, bounded ranges, and recovery failure.

No GUI, MIDI, VST3, or real device code. Use TDD, run full workspace format/tests/build, inspect diff, commit `feat: add non-destructive edit and recovery core`, and report evidence. Do not spawn agents.
