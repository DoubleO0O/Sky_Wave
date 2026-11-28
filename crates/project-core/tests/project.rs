use audio_core::PcmBuffer;
use project_core::{ChannelMapping, Clip, Project, ProjectError, Track};

fn source() -> PcmBuffer {
    PcmBuffer::new(48_000, 1, vec![1.0, 2.0, 3.0, 4.0]).unwrap()
}

#[test]
fn renders_clip_at_timeline_position_with_gain() {
    let clip = Clip::new("clip", 1, 2, 2, 0.5, ChannelMapping::MonoToMono).unwrap();
    let mut output = vec![0.0; 5];
    clip.render_into(&source(), &mut output, 0).unwrap();
    assert_eq!(output, vec![0.0, 0.0, 1.0, 1.5, 0.0]);
}

#[test]
fn project_roundtrip_and_malformed_rejection_preserves_document() {
    let project = Project::new(
        48_000,
        vec![Track::new(
            "track",
            vec![Clip::new("clip", 0, 0, 2, 1.0, ChannelMapping::MonoToMono).unwrap()],
            "tone.wav",
        )],
    )
    .unwrap();
    let path = std::env::temp_dir().join(format!("maustudio-test-{}.json", std::process::id()));
    project.save(&path).unwrap();
    assert_eq!(Project::load(&path).unwrap(), project);
    std::fs::write(&path, b"{bad json").unwrap();
    assert!(matches!(
        Project::load(&path),
        Err(ProjectError::InvalidDocument(_))
    ));
    let _ = std::fs::remove_file(path);
}
