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

Windows 上启动最小 Win32 原生窗口；Linux 上启动键盘驱动的 CLI。运行：

```sh
cargo run -p host-app --offline
```

Windows 窗口可新建或打开工程、保存并重开、查看轨道与片段时间线、导出内置的确定性 440 Hz 单声道 WAV，并播放 1 秒示例音。窗口还提供钢琴卷帘、调音台和插件状态页的第一版界面：MIDI 音符仅是内存预览，调音台控件只改临时混音图，插件页只读工程快照；这三部分尚未写入工程或接入播放与 WAV 渲染。中文路径由系统文件选择窗口处理。Linux CLI 保留相同的工程管理和 WAV 导出能力；路径含空格时请加双引号。

窗口中的短音使用 Windows 旧式 Waveform API 做启动验证，不代表正式实时音频引擎；WASAPI、外部音频导入、插件音频处理和交叉淡化尚未实现。当前内存渲染导出上限为 10 分钟。详细状态见 `docs/M6-UI-BLOCKER.md`。

## Windows 构建检查

`.github/workflows/windows.yml` 在 Windows x64 runner 上运行格式检查、工作区测试和构建。Rust 版本固定在 `rust-toolchain.toml`，Cargo 步骤使用锁文件和离线模式。该检查可以验证 Windows 编译与自动化测试，但不能代替真实音频设备和交互界面的人工验收。

Windows 工作流还会附加一个 7 天后过期的 `host-app.exe` 构建产物，供本机检查窗口和音频设备行为。
