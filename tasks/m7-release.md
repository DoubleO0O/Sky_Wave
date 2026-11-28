# M7 task — release candidate packaging and acceptance evidence

Work only in the assigned Maustudio worktree. Do not weaken or delete tests to make a release green.

Prepare a truthful Windows x64 release candidate:
- reproducible build metadata and version identity;
- portable package containing the executable, required runtime files, Chinese quick start, example project/media, licenses, and known limitations;
- cold-start smoke script and clean-output directory;
- verify Chinese path, save/close/reopen/export, malformed project protection, and example startup;
- record exact OS/toolchain/build commands, hashes, test counts, and any unverified real-device/UI/plugin gates in `docs/RELEASE-CANDIDATE.md`.

If a formal user-ready build is not possible because a required boundary is unavailable, stop at the last honest candidate and mark `formal_candidate=false`; never rename a partial prototype as a full release. Format/tests/build, inspect diff, and commit `chore: package maustudio release candidate` only after evidence is recorded. Do not spawn agents.
