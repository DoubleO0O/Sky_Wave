use audio_core::PcmBuffer;
use project_core::{
    ChannelMapping, Clip, ClipEditCommand, Crossfade, EditHistory, Project, ProjectError,
    RecoveryStore, Track,
};
use std::{sync::Arc, thread};

fn source() -> PcmBuffer {
    PcmBuffer::new(48_000, 1, vec![1.0, 2.0, 3.0, 4.0]).unwrap()
}

fn edit_project() -> Project {
    Project::new(
        48_000,
        vec![Track::new(
            "track",
            vec![Clip::new("clip", 0, 4, 8, 1.0, ChannelMapping::MonoToMono).unwrap()],
            "tone.wav",
        )],
    )
    .unwrap()
}

#[test]
fn move_command_returns_an_edited_copy_without_mutating_the_source() {
    let project = edit_project();
    let command = ClipEditCommand::move_clip("track", "clip", 12);

    let edited = command.apply(&project).unwrap();

    assert_eq!(project.tracks[0].clips[0].timeline_start_frame, 4);
    assert_eq!(edited.tracks[0].clips[0].timeline_start_frame, 12);
}

#[test]
fn edit_commands_cover_trim_gain_and_crossfade_with_bounds() {
    let project = edit_project();
    let trimmed = ClipEditCommand::trim_clip("track", "clip", 2, 6)
        .apply(&project)
        .unwrap();
    assert_eq!(trimmed.tracks[0].clips[0].source_start_frame, 2);
    assert_eq!(trimmed.tracks[0].clips[0].frame_length, 6);

    let gained = ClipEditCommand::set_gain("track", "clip", -2.5)
        .apply(&project)
        .unwrap();
    assert_eq!(gained.tracks[0].clips[0].gain, -2.5);

    let faded = ClipEditCommand::set_crossfade(
        "track",
        "clip",
        Some(Crossfade {
            fade_in_frames: 2,
            fade_out_frames: 3,
        }),
    )
    .apply(&project)
    .unwrap();
    assert_eq!(
        faded.tracks[0].clips[0].crossfade,
        Some(Crossfade {
            fade_in_frames: 2,
            fade_out_frames: 3,
        })
    );

    assert!(ClipEditCommand::trim_clip("track", "clip", 0, 0)
        .apply(&project)
        .is_err());
    assert!(ClipEditCommand::set_gain("track", "clip", f32::NAN)
        .apply(&project)
        .is_err());
    assert!(ClipEditCommand::set_crossfade(
        "track",
        "clip",
        Some(Crossfade {
            fade_in_frames: 5,
            fade_out_frames: 4,
        }),
    )
    .apply(&project)
    .is_err());
}

#[test]
fn history_undo_redo_coalesces_fader_changes_and_is_bounded() {
    let project = edit_project();
    let mut history = EditHistory::new(project, 2);
    history
        .execute(ClipEditCommand::set_gain("track", "clip", 0.5))
        .unwrap();
    history
        .execute(ClipEditCommand::set_gain("track", "clip", 0.6))
        .unwrap();
    assert_eq!(history.undo_depth(), 1);
    history
        .execute(ClipEditCommand::move_clip("track", "clip", 8))
        .unwrap();
    history
        .execute(ClipEditCommand::trim_clip("track", "clip", 1, 4))
        .unwrap();
    assert_eq!(history.undo_depth(), 2);
    assert_eq!(
        history.undo().unwrap().tracks[0].clips[0].timeline_start_frame,
        8
    );
    assert_eq!(history.redo().unwrap().tracks[0].clips[0].frame_length, 4);
    assert!(history.redo().is_none());
}

#[test]
fn recovery_store_keeps_last_known_good_document_on_malformed_generation() {
    let good = edit_project();
    let changed = ClipEditCommand::move_clip("track", "clip", 20)
        .apply(&good)
        .unwrap();
    let dir = std::env::temp_dir().join(format!("maustudio-recovery-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = RecoveryStore::new(&dir, 3).unwrap();
    store.write_generation(&good).unwrap();
    std::fs::write(store.generation_path(2), b"{\"version\":1").unwrap();
    assert_eq!(store.recover().unwrap(), good);
    store.write_generation(&changed).unwrap();
    assert_eq!(store.recover().unwrap(), changed);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn recovery_store_prunes_old_generations_after_atomic_writes() {
    let project = edit_project();
    let dir = std::env::temp_dir().join(format!("maustudio-recovery-prune-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = RecoveryStore::new(&dir, 2).unwrap();
    assert_eq!(store.write_generation(&project).unwrap(), 1);
    assert_eq!(store.write_generation(&project).unwrap(), 2);
    assert_eq!(store.write_generation(&project).unwrap(), 3);
    assert!(!store.generation_path(1).exists());
    assert!(store.generation_path(2).exists());
    assert!(store.generation_path(3).exists());
    assert!(!std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().contains(".tmp-")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn recovery_store_serializes_concurrent_generation_writes() {
    let dir = std::env::temp_dir().join(format!(
        "maustudio-recovery-concurrent-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Arc::new(RecoveryStore::new(&dir, 8).unwrap());
    let mut handles = Vec::new();
    for timeline_start_frame in 0..8 {
        let store = Arc::clone(&store);
        handles.push(thread::spawn(move || {
            let project = ClipEditCommand::move_clip("track", "clip", timeline_start_frame)
                .apply(&edit_project())
                .unwrap();
            (store.write_generation(&project).unwrap(), project)
        }));
    }

    let mut writes = handles
        .into_iter()
        .map(|handle| handle.join().unwrap())
        .collect::<Vec<_>>();
    writes.sort_by_key(|(generation, _)| *generation);
    assert_eq!(
        writes
            .iter()
            .map(|(generation, _)| *generation)
            .collect::<Vec<_>>(),
        (1..=8).collect::<Vec<_>>()
    );
    let expected = writes.last().unwrap().1.clone();
    assert_eq!(store.recover().unwrap(), expected);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn recovery_store_reports_generation_cleanup_failures() {
    let project = edit_project();
    let dir = std::env::temp_dir().join(format!(
        "maustudio-recovery-cleanup-error-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let store = RecoveryStore::new(&dir, 1).unwrap();
    store.write_generation(&project).unwrap();
    std::fs::remove_file(store.generation_path(1)).unwrap();
    std::fs::create_dir(store.generation_path(1)).unwrap();

    assert!(matches!(
        store.write_generation(&project),
        Err(ProjectError::Io(_))
    ));
    let _ = std::fs::remove_dir_all(dir);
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

#[test]
fn roundtrip_preserves_multiple_tracks_empty_clips_and_escaped_strings() {
    let project = Project::new(
        48_000,
        vec![
            Track::new(
                "track \"one\"",
                vec![
                    Clip::new("a\\b", 0, 0, 1, 0.5, ChannelMapping::MonoToMono).unwrap(),
                    Clip::new("second", 1, 2, 1, 1.0, ChannelMapping::MonoToMono).unwrap(),
                ],
                "source\none.wav",
            ),
            Track::new("empty", vec![], ""),
        ],
    )
    .unwrap();
    let path =
        std::env::temp_dir().join(format!("maustudio-roundtrip-{}.json", std::process::id()));
    project.save(&path).unwrap();
    assert_eq!(Project::load(&path).unwrap(), project);
    project.save(&path).unwrap();
    assert_eq!(Project::load(&path).unwrap(), project);
    let _ = std::fs::remove_file(path);
}

#[test]
fn roundtrip_preserves_crossfade_metadata() {
    let mut clip = Clip::new("clip", 0, 0, 8, 1.0, ChannelMapping::MonoToMono).unwrap();
    clip.crossfade = Some(Crossfade {
        fade_in_frames: 2,
        fade_out_frames: 3,
    });
    let project = Project::new(48_000, vec![Track::new("track", vec![clip], "tone.wav")]).unwrap();
    let path =
        std::env::temp_dir().join(format!("maustudio-crossfade-{}.json", std::process::id()));
    project.save(&path).unwrap();
    assert_eq!(Project::load(&path).unwrap(), project);
    let _ = std::fs::remove_file(path);
}

#[test]
fn rejects_wrong_version_and_trailing_json() {
    let path = std::env::temp_dir().join(format!("maustudio-invalid-{}.json", std::process::id()));
    std::fs::write(&path, br#"{"version":2,"sample_rate":48000,"tracks":[]}"#).unwrap();
    assert!(matches!(
        Project::load(&path),
        Err(ProjectError::InvalidDocument(_))
    ));
    std::fs::write(
        &path,
        br#"{"version":1,"sample_rate":48000,"tracks":[]} trailing"#,
    )
    .unwrap();
    assert!(matches!(
        Project::load(&path),
        Err(ProjectError::InvalidDocument(_))
    ));
    let _ = std::fs::remove_file(path);
}
