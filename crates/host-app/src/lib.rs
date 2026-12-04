use audio_core::PcmBuffer;
use project_core::{ChannelMapping, Clip, Project, ProjectError, Track};
use std::{
    fs,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
};

#[cfg(windows)]
mod windows_ui;

#[cfg(windows)]
pub use windows_ui::run as run_windows_ui;

const EXAMPLE_SAMPLE_RATE: u32 = 48_000;
const EXAMPLE_SOURCE: &str = "builtin:example-440hz";
const EXAMPLE_CLIP_FRAMES: usize = EXAMPLE_SAMPLE_RATE as usize;
const MAX_EXPORT_SECONDS: usize = 10 * 60;

pub fn write_wav_f32(sample_rate: u32, channels: u16, samples: &[f32]) -> Result<Vec<u8>, String> {
    let channels_usize = channels as usize;
    let data_len = samples
        .len()
        .checked_mul(4)
        .filter(|_| sample_rate != 0 && channels != 0 && samples.len() % channels_usize == 0)
        .ok_or_else(|| "unsupported format".to_string())?;
    let data_len_u32 = u32::try_from(data_len).map_err(|_| "unsupported format".to_string())?;
    let riff_len = 36u32
        .checked_add(data_len_u32)
        .ok_or_else(|| "unsupported format".to_string())?;
    let byte_rate = sample_rate
        .checked_mul(u32::from(channels))
        .and_then(|v| v.checked_mul(4))
        .ok_or_else(|| "unsupported format".to_string())?;
    let block_align = channels
        .checked_mul(4)
        .ok_or_else(|| "unsupported format".to_string())?;
    let capacity = 44usize
        .checked_add(data_len)
        .ok_or_else(|| "WAV 文件过大".to_string())?;
    let mut b = Vec::new();
    b.try_reserve_exact(capacity)
        .map_err(|_| "无法为 WAV 文件分配内存".to_string())?;
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&riff_len.to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&sample_rate.to_le_bytes());
    b.extend_from_slice(&byte_rate.to_le_bytes());
    b.extend_from_slice(&block_align.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len_u32.to_le_bytes());
    for sample in samples {
        b.extend_from_slice(&sample.to_le_bytes());
    }
    Ok(b)
}

/// State for the first usable, keyboard-driven host shell.
///
/// The session deliberately uses only project sources that it can render
/// truthfully. It does not pretend that the deterministic dummy audio backend
/// sends sound to a physical device.
#[derive(Default)]
pub struct HostSession {
    project: Option<Project>,
    project_path: Option<PathBuf>,
}

impl HostSession {
    pub fn project(&self) -> Option<&Project> {
        self.project.as_ref()
    }

    pub fn project_path(&self) -> Option<&Path> {
        self.project_path.as_deref()
    }

    pub fn new_project(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        if path.exists() {
            return Err(format!(
                "工程文件已存在：{}；请使用 open 打开它，或另选路径",
                path.display()
            ));
        }
        let project = example_project()?;
        save_project_at(&project, path)?;
        self.project = Some(project);
        self.project_path = Some(path.to_path_buf());
        Ok(())
    }

    pub fn open_project(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        let project = Project::load(path).map_err(|error| project_error("无法打开工程", error))?;
        self.project = Some(project);
        self.project_path = Some(path.to_path_buf());
        Ok(())
    }

    pub fn save_project(&self) -> Result<(), String> {
        let project = self
            .project
            .as_ref()
            .ok_or_else(|| "请先新建或打开工程".to_string())?;
        let path = self
            .project_path
            .as_deref()
            .ok_or_else(|| "当前工程没有保存路径，请使用 save-as <工程路径>".to_string())?;
        project
            .save(path)
            .map_err(|error| project_error("无法保存工程", error))
    }

    pub fn save_project_as(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
        let project = self
            .project
            .as_ref()
            .ok_or_else(|| "请先新建或打开工程".to_string())?;
        let path = path.as_ref();
        if path.exists()
            && !self
                .project_path
                .as_deref()
                .is_some_and(|current| same_path(current, path))
        {
            return Err(format!(
                "目标工程文件已存在：{}；请使用其他路径",
                path.display()
            ));
        }
        save_project_at(project, path)?;
        self.project_path = Some(path.to_path_buf());
        Ok(())
    }

    pub fn timeline_summary(&self) -> Result<String, String> {
        let project = self
            .project
            .as_ref()
            .ok_or_else(|| "请先新建或打开工程".to_string())?;
        let path = self
            .project_path
            .as_deref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "未保存".to_string());
        let mut summary = format!("工程：{path}\n采样率：{} Hz", project.sample_rate);
        if project.tracks.is_empty() {
            summary.push_str("\n时间线：没有轨道");
            return Ok(summary);
        }
        for (track_index, track) in project.tracks.iter().enumerate() {
            summary.push_str(&format!("\n\n轨道 {}：{}", track_index + 1, track.id));
            if track.clips.is_empty() {
                summary.push_str("\n  时间线：没有片段");
                continue;
            }
            for clip in &track.clips {
                let start = clip.timeline_start_frame as f64 / project.sample_rate as f64;
                let duration = clip.frame_length as f64 / project.sample_rate as f64;
                summary.push_str(&format!(
                    "\n  片段 {}：起点 {:.3} 秒，长度 {:.3} 秒，增益 {:.3}",
                    clip.id, start, duration, clip.gain
                ));
            }
        }
        Ok(summary)
    }

    pub fn play(&self) -> Result<String, String> {
        self.project
            .as_ref()
            .ok_or_else(|| "请先新建或打开工程".to_string())?;
        #[cfg(windows)]
        let device_status = match audio_core::wasapi::enumerate_devices() {
            Ok(devices) => format!("已发现 {} 个设备，但真实播放流尚未实现", devices.len()),
            Err(error) => format!("WASAPI 尚未实现（{error:?}）"),
        };
        #[cfg(not(windows))]
        let device_status = "当前不是 Windows 构建，且 WASAPI 尚未实现".to_string();
        Err(format!(
            "音频设备不可用：{device_status}。当前版本不会伪装成已播放；可以使用 export 导出 WAV。"
        ))
    }

    pub fn export_wav(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let project = self
            .project
            .as_ref()
            .ok_or_else(|| "请先新建或打开工程".to_string())?;
        let path = path.as_ref();
        if path.exists() {
            return Err(format!(
                "WAV 文件已存在：{}；请使用其他路径",
                path.display()
            ));
        }
        let samples = render_example_project(project)?;
        let bytes = write_wav_f32(project.sample_rate, 1, &samples)?;
        ensure_parent_directory(path)?;
        fs::write(path, bytes).map_err(|error| format!("无法写入 WAV {}：{error}", path.display()))
    }
}

fn project_error(action: &str, error: ProjectError) -> String {
    let detail = match error {
        ProjectError::InvalidDocument(message) => message,
        ProjectError::Io(error) => error.to_string(),
    };
    format!("{action}：{detail}")
}

fn ensure_parent_directory(path: &Path) -> Result<(), String> {
    if path.file_name().is_none() {
        return Err(format!("路径不是文件：{}", path.display()));
    }
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .map_err(|error| format!("无法创建目录 {}：{error}", parent.display()))?;
    }
    Ok(())
}

fn same_path(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    matches!((fs::canonicalize(left), fs::canonicalize(right)), (Ok(a), Ok(b)) if a == b)
}

fn save_project_at(project: &Project, path: &Path) -> Result<(), String> {
    ensure_parent_directory(path)?;
    project
        .save(path)
        .map_err(|error| project_error("无法保存工程", error))
}

fn example_project() -> Result<Project, String> {
    let clip = Clip::new(
        "示例片段",
        0,
        0,
        EXAMPLE_CLIP_FRAMES,
        1.0,
        ChannelMapping::MonoToMono,
    )
    .map_err(|error| project_error("无法创建示例工程", error))?;
    Project::new(
        EXAMPLE_SAMPLE_RATE,
        vec![Track::new("轨道 1", vec![clip], EXAMPLE_SOURCE)],
    )
    .map_err(|error| project_error("无法创建示例工程", error))
}

fn render_example_project(project: &Project) -> Result<Vec<f32>, String> {
    project
        .validate()
        .map_err(|error| project_error("无法渲染工程", error))?;
    if !project.plugins.is_empty() {
        return Err("此版本不会静默跳过插件；插件音频处理尚未实现".to_string());
    }
    let max_frames = project
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter())
        .try_fold(0usize, |end, clip| {
            clip.timeline_start_frame
                .checked_add(clip.frame_length)
                .map(|clip_end| end.max(clip_end))
                .ok_or_else(|| "时间线长度超出可导出范围".to_string())
        })?;
    let max_source_frames = project
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter())
        .try_fold(0usize, |end, clip| {
            clip.source_start_frame
                .checked_add(clip.frame_length)
                .map(|clip_end| end.max(clip_end))
                .ok_or_else(|| "音频源长度超出可导出范围".to_string())
        })?;
    let max_frames_per_export = (project.sample_rate as usize)
        .checked_mul(MAX_EXPORT_SECONDS)
        .ok_or_else(|| "采样率超出可导出范围".to_string())?;
    if max_frames > max_frames_per_export || max_source_frames > max_frames_per_export {
        return Err(format!("此版本的内存渲染上限为 {MAX_EXPORT_SECONDS} 秒"));
    }
    if max_frames
        .checked_mul(std::mem::size_of::<f32>())
        .is_none_or(|bytes| bytes > u32::MAX as usize - 36)
    {
        return Err("导出长度超出 WAV 文件格式支持范围".to_string());
    }
    for track in &project.tracks {
        if track.source_reference != EXAMPLE_SOURCE && !track.clips.is_empty() {
            return Err(format!(
                "不支持的音频源：{}；当前版本只渲染内置确定性示例",
                track.source_reference
            ));
        }
        if track.clips.iter().any(|clip| clip.crossfade.is_some()) {
            return Err("当前导出器尚未实现交叉淡化处理".to_string());
        }
    }

    let source = deterministic_example_source(project.sample_rate, max_source_frames)?;
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(max_frames)
        .map_err(|_| "无法为导出音频分配内存".to_string())?;
    samples.resize(max_frames, 0.0);
    for track in &project.tracks {
        for clip in &track.clips {
            clip.render_into(&source, &mut samples, 0)
                .map_err(|error| project_error("无法渲染片段", error))?;
        }
    }
    if samples_would_be_non_finite(&samples) {
        return Err("混音结果包含非有限数值，已取消导出".to_string());
    }
    Ok(samples)
}

fn samples_would_be_non_finite(samples: &[f32]) -> bool {
    samples.iter().any(|sample| !sample.is_finite())
}

fn deterministic_example_source(sample_rate: u32, frames: usize) -> Result<PcmBuffer, String> {
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(frames)
        .map_err(|_| "无法为示例音频分配内存".to_string())?;
    let sample_rate_float = sample_rate as f32;
    for frame in 0..frames {
        let phase = std::f32::consts::TAU * 440.0 * frame as f32 / sample_rate_float;
        samples.push(phase.sin() * 0.25);
    }
    PcmBuffer::new(sample_rate, 1, samples).map_err(|error| format!("无法创建示例音频：{error:?}"))
}

/// Runs the keyboard-driven console shell using injectable text streams.
///
/// The injectable streams make the actual user path smoke-testable without
/// presenting a fake desktop window or requiring a physical audio device.
pub fn run_console<R: BufRead, W: Write>(mut input: R, mut output: W) -> io::Result<()> {
    writeln!(
        output,
        "Maustudio 命令行版\nWindows 桌面界面和真实音频设备后端尚未实现；工程管理与 WAV 导出可用。\n输入 help 查看可用命令。"
    )?;
    let mut session = HostSession::default();
    loop {
        write!(output, "maustudio> ")?;
        output.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            writeln!(output)?;
            return Ok(());
        }
        if line.trim().is_empty() {
            continue;
        }
        match execute_command(&mut session, &line) {
            Ok(Some(message)) if !message.is_empty() => writeln!(output, "{message}")?,
            Ok(Some(_)) => {}
            Ok(None) => {
                writeln!(output, "已退出 Maustudio。")?;
                return Ok(());
            }
            Err(message) => writeln!(output, "错误：{message}")?,
        }
    }
}

fn execute_command(session: &mut HostSession, line: &str) -> Result<Option<String>, String> {
    let tokens = tokenize(line)?;
    let Some((command, args)) = tokens.split_first() else {
        return Ok(Some(String::new()));
    };
    match command.as_str() {
        "help" | "帮助" => {
            require_arity(command, args, 0)?;
            Ok(Some(
                "可用命令（路径含空格时请用双引号）：\n  new <工程路径>   创建并保存带确定性示例的工程\n  open <工程路径>  打开工程\n  show             查看轨道与时间线片段\n  save             保存当前工程\n  save-as <路径>   另存为并切换当前工程路径\n  play             检查播放状态（设备不可用时会明确报错）\n  export <WAV路径> 导出确定性示例 WAV\n  help             显示帮助\n  quit             退出"
                    .to_string(),
            ))
        }
        "new" => {
            let path = one_path_arg(command, args)?;
            session.new_project(path)?;
            Ok(Some(format!("工程已创建并保存：{}", path.display())))
        }
        "open" => {
            let path = one_path_arg(command, args)?;
            session.open_project(path).map_err(|message| {
                if message.starts_with("无法打开工程：") {
                    message
                } else {
                    format!("无法打开工程：{message}")
                }
            })?;
            Ok(Some(format!("工程已打开：{}", path.display())))
        }
        "show" | "查看" => {
            require_arity(command, args, 0)?;
            session.timeline_summary().map(Some)
        }
        "save" => {
            require_arity(command, args, 0)?;
            session.save_project()?;
            let path = session
                .project_path()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "".to_string());
            Ok(Some(format!("工程已保存：{path}")))
        }
        "save-as" => {
            let path = one_path_arg(command, args)?;
            session.save_project_as(path)?;
            Ok(Some(format!("工程已另存为：{}", path.display())))
        }
        "play" | "播放" => {
            require_arity(command, args, 0)?;
            session.play().map(Some)
        }
        "export" => {
            let path = one_path_arg(command, args)?;
            session.export_wav(path)?;
            Ok(Some(format!("WAV 已导出：{}", path.display())))
        }
        "quit" | "exit" | "退出" => {
            require_arity(command, args, 0)?;
            Ok(None)
        }
        _ => Err(format!("未知命令“{command}”；输入 help 查看命令")),
    }
}

fn one_path_arg<'a>(command: &str, args: &'a [String]) -> Result<&'a Path, String> {
    if args.len() != 1 {
        return Err(format!("用法：{command} <路径>"));
    }
    Ok(Path::new(&args[0]))
}

fn require_arity(command: &str, args: &[String], expected: usize) -> Result<(), String> {
    if args.len() == expected {
        Ok(())
    } else {
        Err(format!("命令 {command} 参数数量不正确；输入 help 查看用法"))
    }
}

fn tokenize(line: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut quote = None;
    let mut token_started = false;
    for character in line.chars() {
        if let Some(quote_character) = quote {
            if character == quote_character {
                quote = None;
            } else {
                token.push(character);
            }
            continue;
        }
        match character {
            '"' | '\'' => {
                quote = Some(character);
                token_started = true;
            }
            character if character.is_whitespace() => {
                if token_started {
                    tokens.push(std::mem::take(&mut token));
                    token_started = false;
                }
            }
            _ => {
                token.push(character);
                token_started = true;
            }
        }
    }
    if quote.is_some() {
        return Err("路径或参数的引号没有闭合".to_string());
    }
    if token_started {
        tokens.push(token);
    }
    Ok(tokens)
}
