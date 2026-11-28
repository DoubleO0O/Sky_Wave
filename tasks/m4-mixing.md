# M4 task — mixer graph and automation core

Work only in the assigned Maustudio worktree. Read all existing crate APIs before editing.

Implement a pure, deterministic mixer graph core:
- typed tracks, buses, sends, returns, master, and explicit route edges;
- gain/pan/mute/solo state and automation lanes with sample-accurate or documented frame interpolation;
- sidechain input separated from audible input;
- cycle detection, channel-map validation, and clear errors;
- deterministic graph render tests proving a sidechain detector can affect compression without leaking detector audio to the target output;
- latency metadata and a documented placeholder for compensation, but do not claim compensation unless tested.

No GUI, VST3, hardware, or unbounded realtime allocation. Use TDD; full format/tests/build; inspect diff; commit `feat: add deterministic mixer graph and automation core`. Do not spawn agents.
