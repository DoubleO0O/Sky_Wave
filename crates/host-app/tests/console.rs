use host_app::{run_console, HostSession};
use project_core::{ChannelMapping, Clip, Project, Track};
use std::{
    fs,
    io::Cursor,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

fn unique_root() -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("maustudio-console-{}-{nonce}", std::process::id()))
}

fn expected_example_project() -> Project {
    Project::new(
        48_000,
        vec![Track::new(
            "轨道 1",
            vec![Clip::new("示例片段", 0, 0, 48_000, 1.0, ChannelMapping::MonoToMono).unwrap()],
            "builtin:example-440hz",
        )],
    )
    .unwrap()
}

#[test]
fn console_creates_reopens_and_exports_a_project_at_a_chinese_path_with_spaces() {
    let root = unique_root();
    let project_path = root.join("天空 项目").join("我的工程.sky");
    let wav_path = root.join("导出 文件").join("示例音频.wav");
    let input = format!(
        "new \"{}\"\nshow\nsave\nopen \"{}\"\nshow\nexport \"{}\"\nquit\n",
        project_path.display(),
        project_path.display(),
        wav_path.display(),
    );
    let mut output = Vec::new();

    run_console(Cursor::new(input), &mut output).unwrap();

    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("命令行版"), "{output}");
    assert!(output.contains("工程已创建并保存"), "{output}");
    assert!(output.contains("轨道 1"), "{output}");
    assert!(output.contains("工程已打开"), "{output}");
    assert!(output.contains("WAV 已导出"), "{output}");
    assert_eq!(
        Project::load(&project_path).unwrap(),
        expected_example_project()
    );

    let wav = fs::read(&wav_path).unwrap();
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(&wav[8..12], b"WAVE");
    assert_eq!(&wav[36..40], b"data");
    assert_eq!(wav.len(), 44 + 48_000 * 4);
    let second_sample = f32::from_le_bytes(wav[48..52].try_into().unwrap());
    assert!(second_sample > 0.0 && second_sample < 0.1);

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn console_shows_project_and_audio_device_failures_instead_of_claiming_success() {
    let root = unique_root();
    let project_path = root.join("示例 工程.sky");
    let missing_path = root.join("不存在 工程.sky");
    let input = format!(
        "export \"{}\"\nopen \"{}\"\nnew \"{}\"\nplay\nquit\n",
        root.join("无工程.wav").display(),
        missing_path.display(),
        project_path.display(),
    );
    let mut output = Vec::new();

    run_console(Cursor::new(input), &mut output).unwrap();

    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("错误：请先新建或打开工程"), "{output}");
    assert!(output.contains("错误：无法打开工程"), "{output}");
    assert!(output.contains("音频设备不可用"), "{output}");
    assert!(output.contains("WASAPI 尚未实现"), "{output}");

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn creating_a_project_does_not_overwrite_an_existing_file() {
    let root = unique_root();
    fs::create_dir_all(&root).unwrap();
    let project_path = root.join("已有工程.sky");
    fs::write(&project_path, b"keep this file").unwrap();
    let mut session = HostSession::default();

    let error = session.new_project(&project_path).unwrap_err();

    assert!(error.contains("工程文件已存在"));
    assert_eq!(fs::read(&project_path).unwrap(), b"keep this file");
    fs::remove_dir_all(root).unwrap();
}
