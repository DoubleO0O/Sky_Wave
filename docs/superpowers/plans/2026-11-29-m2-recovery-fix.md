# M2 Recovery Fix Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** 修复 M2 恢复持久化的跨进程竞争、入口校验、清理错误和无关控制器改动。

**Architecture:** 在 `crates/project-core/src/lib.rs` 保持现有模型与 JSON 形状，加入恢复目录范围的 OS 锁，并让两个持久化入口共享 `Project::validate`。测试放在现有 `crates/project-core/tests/project.rs`，控制器脚本恢复到 M2 基线。

**Tech Stack:** Rust stable、现有 workspace、离线 Cargo 测试与构建。

**Spec:** `docs/superpowers/specs/2026-11-29-m2-recovery-fix-design.md`

## Global Constraints

- 只处理 M2 审查指出的四个问题。
- 不新增 GUI、MIDI、VST3、真实设备或新依赖。
- 不删除现有测试。
- 不能依赖代理报告；必须有独立审查和新鲜命令证据。
- Windows x64 为目标；非 Windows 测试路径必须保持可编译。

## Review Focus

- 两个独立进程同时写同一恢复目录时 generation 不得重复或丢失：增加真实跨进程回归测试。
- 公开字段被直接改成非法值时，`save` 与 `write_generation` 都必须拒绝且不写坏文件：增加入口测试。
- generation 清理失败必须返回错误：增加可控失败测试或保留并调整现有测试。
- 功能提交不得包含 `tools/overnight.ps1` 的无关控制器改动：检查 diff 文件清单。

---

### Task 1: Harden recovery persistence

**Files:**
- Modify: `crates/project-core/src/lib.rs`
- Test: `crates/project-core/tests/project.rs`
- Restore: `tools/overnight.ps1` to the M2 base version at commit `9520340`

**Interfaces:**
- Preserve `Project::save`, `Project::load`, `RecoveryStore::write_generation`, `RecoveryStore::generation_path`, and existing public model types.
- Add or use a single validation method returning `Result<(), ProjectError>` before serializing.
- Keep `ProjectError::InvalidDocument` for invariant failures.

- [ ] **Step 1: Write regression tests**
  - Add a test that mutates a public clip to `frame_length == 0`, non-finite gain, or an oversized crossfade and asserts both persistence entry points return `ProjectError::InvalidDocument` and do not create a generation file.
  - Add a test that starts two independent writer processes against one recovery directory and asserts successful generations are distinct and the resulting generation files are both present.
  - Add or retain a test that forces pruning I/O failure and asserts `write_generation` returns an error.

- [ ] **Step 2: Run focused tests to verify they fail**

Run: `cargo test -p project-core --test project --offline`
Expected: the new tests fail against the current implementation for the identified reasons.

- [ ] **Step 3: Implement the smallest fixes**
  - Implement an OS-level lock scoped to the recovery directory around latest-generation allocation, atomic write, and pruning. On Unix use a persistent `.recovery.lock` file with RAII `flock`; on Windows use a named Mutex. If Unix finds the legacy `.recovery.lock` directory, fail closed rather than switching to a second lock identity.
  - Call the shared project validation method from `Project::save` and `RecoveryStore::write_generation`.
  - Propagate pruning errors instead of discarding them.
  - Restore `tools/overnight.ps1` from the M2 base commit.

- [ ] **Step 4: Run focused and workspace verification**

Run: `cargo fmt --all -- --check`
Run: `cargo test --workspace --offline`
Run: `cargo build --workspace --offline`
Run: `git diff --check`
Expected: all commands exit 0; no unrelated controller file remains in the task diff.

- [ ] **Step 5: Commit**

```text
git add crates/project-core/src/lib.rs crates/project-core/tests/project.rs tools/overnight.ps1 docs/superpowers/specs/2026-11-29-m2-recovery-fix-design.md docs/superpowers/plans/2026-11-29-m2-recovery-fix.md
git commit -m "fix: harden m2 recovery persistence"
```
