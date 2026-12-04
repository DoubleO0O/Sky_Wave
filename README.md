# Maustudio

Windows x64 中文专业音频/MIDI 宿主（Rust）。

本仓库是从零建立的新项目，不复用旧 DAW95 源码。开发由总控调度 Codex CLI，按垂直切片逐阶段实现，并以可运行、可保存、可重开、可验证为门槛。

## 开发原则

- 先做可验证的垂直切片，再扩展到完整 DAW。
- 音频实时线程与文件 I/O、UI、工程数据库严格分离。
- 每项能力必须有自动化测试和真实构建证据。
- Codex 任务在独立 Git worktree 中执行；通过审查后才合并。
- 不复制竞品代码、界面资产、商业音色或专有实现。

## 当前状态

查看 `ops/RUN-STATE.json` 与 `docs/ROADMAP.md`。

## 当前可运行版本

当前交付的是键盘驱动的命令行壳，不是 Windows 桌面界面。运行：

```sh
cargo run -p host-app --offline
```

启动后输入 `help` 查看命令。可以新建或打开工程、查看轨道与时间线片段、保存并重新打开工程，以及导出内置的确定性 440 Hz 单声道 WAV。路径含空格时请加双引号。

真实设备播放、外部音频导入、插件音频处理和交叉淡化尚未实现；`play` 会显示明确的设备不可用错误。当前内存渲染导出上限为 10 分钟。Windows 原生界面的阻塞说明见 `docs/M6-UI-BLOCKER.md`。

## Windows 构建检查

`.github/workflows/windows.yml` 在 Windows x64 runner 上运行格式检查、工作区测试和构建。Rust 版本固定在 `rust-toolchain.toml`，Cargo 步骤使用锁文件和离线模式。该检查可以验证 Windows 编译与自动化测试，但不能代替真实音频设备和交互界面的人工验收。
