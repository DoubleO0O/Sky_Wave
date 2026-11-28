# M2 Recovery Fix Design

## Intent
保留已经实现的 M2 非破坏编辑与恢复功能，只修复独立审查确认的四个阻塞点，使恢复写入在多进程、非法文档和清理失败时可预测、可验证。

## Goals
- generation 分配跨进程不冲突，并保持原子提交。
- `Project::save` 与 `RecoveryStore::write_generation` 在序列化前统一验证 Project invariant。
- generation 清理失败不再静默成功。
- 恢复任务分支不携带无关的 `tools/overnight.ps1` 改动。
- 为每个行为增加回归测试，且保持现有 M2 API 语义。

## Non-goals
- 不实现 MIDI、GUI、VST3、真实音频设备或新的恢复格式。
- 不重写已有编辑命令、undo/redo 或 JSON 格式。
- 不修改控制器逻辑；控制器变更另行处理。

## Approaches
1. 只增加进程内锁：不能解决独立进程竞争，拒绝。
2. 仅改 generation 名称为时间戳/随机数：降低碰撞但没有可验证的顺序和冲突处理，拒绝。
3. 在恢复目录使用 OS 级锁保护“读取最新 generation → 分配下一代 → 写入并清理”整个临界区，同时在两个持久化入口调用同一个验证函数；选择此方案，因为它直接覆盖审查指出的根因，改动最小且能用跨进程测试验证。

## Decisions
- Unix 使用持久 `.recovery.lock` 普通文件并通过 RAII `flock(LOCK_EX)` 互斥；Windows 使用由规范化恢复目录派生的命名 Mutex。两者都覆盖“读取最新 generation → 分配下一代 → 原子写入 → 清理”的完整临界区。
- Unix 不再兼容旧版 `.recovery.lock` 目录锁：若发现该路径为目录则直接返回 I/O 错误，避免与旧协议形成两套并行锁。
- `Project::validate` 作为统一持久化前检查；非法公开字段返回 `ProjectError::InvalidDocument`。
- `prune_generations` 的 I/O 错误直接传播。
- 恢复 `tools/overnight.ps1` 到 M2 基线，避免无关控制器行为进入功能提交。

## Acceptance
先由 Codex CLI 实现并提交；随后独立只读审查必须给出 `VERDICT: PASS`。控制器之外重新运行：`cargo fmt --all -- --check`、`cargo test --workspace --offline`、`cargo build --workspace --offline`、`git diff --check`。