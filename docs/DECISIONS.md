# Decisions

## New project origin

Maustudio is a new Rust project created from an empty repository baseline. The implementation does not reuse old DAW95 source code, assets, or proprietary implementation details.

The initial workspace stays dependency-light so each later capability can be introduced and verified as an isolated vertical slice.

## M1 Windows audio boundary

The M1 slice defines the portable `AudioDevice` and `AudioStream` boundary and a deterministic dummy backend. The Windows-only WASAPI module exposes the intended enumeration and open boundary but returns `AudioError::WasapiUnavailable` until a sanctioned Windows bindings crate is available in the local dependency cache and the adapter can be compiled and exercised on Windows. No WASAPI hardware success is claimed by this slice.
