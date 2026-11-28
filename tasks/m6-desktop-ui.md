# M6 task — first usable Chinese desktop shell

Work only in the assigned Maustudio worktree. Read roadmap and all current public APIs.

Build an actual minimal Windows desktop shell around the tested core, choosing the smallest stable approach already supported by the local Rust toolchain. It must not be a static mock.

Required user path:
- launch the app;
- create/open a project in a Chinese path containing spaces;
- see tracks and timeline clips;
- play the deterministic example through the available backend or clearly show a device error;
- save and reopen without losing state;
- export WAV through the tested core.

Provide keyboard focus, visible status/error text, and no fake buttons. Keep rendering and UI calls off the real-time callback. If a native Windows GUI dependency cannot be built offline, implement a truthful CLI plus a documented UI blocker rather than claiming a desktop app. Add smoke tests for project open/save/export and failure messaging. Format/tests/build and commit `feat: add first usable chinese desktop shell` only for verified behavior. Do not spawn agents.
