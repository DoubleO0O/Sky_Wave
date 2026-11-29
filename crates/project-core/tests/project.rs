use audio_core::PcmBuffer;
use plugin_core::{
    PluginArchitecture, PluginAvailability, PluginBus, PluginDescriptor, PluginIdentity,
    PluginParameter, PluginSnapshot, PluginState,
};
use project_core::{
    ChannelMapping, Clip, ClipEditCommand, Crossfade, EditHistory, Project, ProjectError,
    RecoveryStore, Track,
};
use std::{
    fs,
    path::PathBuf,
    process::{Child, Command},
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

fn wait_for_path(path: &std::path::Path, timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    while !path.exists() {
        if Instant::now() >= deadline {
            return Err(format!("timed out waiting for {}", path.display()));
        }
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

fn wait_for_children(children: &mut [Child], timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    let mut finished = vec![false; children.len()];
    loop {
        let mut all_finished = true;
        for (index, child) in children.iter_mut().enumerate() {
            if finished[index] {
                continue;
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    finished[index] = true;
                    if !status.success() {
                        return Err(format!("writer {index} exited with {status}"));
                    }
                }
                Ok(None) => all_finished = false,
                Err(error) => return Err(format!("failed waiting for writer {index}: {error}")),
            }
        }
        if all_finished {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("timed out waiting for recovery writers".into());
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn stop_children(children: &mut [Child]) {
    for child in children.iter_mut() {
        let _ = child.kill();
    }
    for (index, child) in children.iter_mut().enumerate() {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                Ok(None) => panic!("child {index} did not exit after termination"),
                Err(error) => panic!("failed to reap child {index}: {error}"),
            }
        }
    }
}

fn wait_for_child_status(
    child: &mut Child,
    timeout: Duration,
) -> Result<std::process::ExitStatus, String> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            Ok(None) => return Err("timed out waiting for child".into()),
            Err(error) => return Err(format!("failed waiting for child: {error}")),
        }
    }
}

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
fn history_clears_redo_after_new_command_and_keeps_distinct_gain_edits() {
    let project = edit_project();
    let mut history = EditHistory::new(project, 8);
    history
        .execute(ClipEditCommand::set_gain("track", "clip", 0.5))
        .unwrap();
    history.undo();
    assert_eq!(history.redo_depth(), 1);
    history
        .execute(ClipEditCommand::move_clip("track", "clip", 9))
        .unwrap();
    assert_eq!(history.redo_depth(), 0);

    history
        .execute(ClipEditCommand::set_gain("track", "clip", 0.7))
        .unwrap();
    history
        .execute(ClipEditCommand::move_clip("track", "clip", 10))
        .unwrap();
    history
        .execute(ClipEditCommand::set_gain("track", "clip", 0.8))
        .unwrap();
    assert_eq!(history.undo_depth(), 4);
}

#[test]
fn history_drops_the_oldest_command_when_limit_is_reached() {
    let project = edit_project();
    let mut history = EditHistory::new(project, 2);
    history
        .execute(ClipEditCommand::move_clip("track", "clip", 8))
        .unwrap();
    history
        .execute(ClipEditCommand::trim_clip("track", "clip", 1, 4))
        .unwrap();
    history
        .execute(ClipEditCommand::set_gain("track", "clip", 0.25))
        .unwrap();

    history.undo();
    history.undo();
    assert_eq!(history.current().tracks[0].clips[0].timeline_start_frame, 8);
    assert!(history.undo().is_none());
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
fn recovery_propagates_io_errors_from_the_newest_generation() {
    let project = edit_project();
    let dir = std::env::temp_dir().join(format!(
        "maustudio-recovery-read-error-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let store = RecoveryStore::new(&dir, 3).unwrap();
    store.write_generation(&project).unwrap();
    fs::create_dir(store.generation_path(2)).unwrap();

    assert!(matches!(store.recover(), Err(ProjectError::Io(_))));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn recovery_ignores_noncanonical_generation_aliases() {
    let project = edit_project();
    let dir = std::env::temp_dir().join(format!(
        "maustudio-recovery-generation-alias-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let store = RecoveryStore::new(&dir, 1).unwrap();
    store.write_generation(&project).unwrap();
    fs::copy(store.generation_path(1), dir.join("generation-01.json")).unwrap();

    assert_eq!(store.write_generation(&project).unwrap(), 2);
    assert!(dir.join("generation-01.json").is_file());
    let _ = fs::remove_dir_all(dir);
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
fn recovery_store_allocates_distinct_generations_across_processes() {
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "maustudio-recovery-process-{}-{suffix}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let start = dir.join("start");
    let proceed = dir.join("proceed");
    let executable = std::env::current_exe().unwrap();
    let mut children = Vec::new();

    for (index, timeline_start_frame) in [101, 202].into_iter().enumerate() {
        let ready = dir.join(format!("ready-{index}"));
        let child = Command::new(&executable)
            .args([
                "--exact",
                "recovery_store_generation_writer",
                "--ignored",
                "--nocapture",
            ])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("MAUSTUDIO_RECOVERY_DIR", &dir)
            .env("MAUSTUDIO_RECOVERY_READY", &ready)
            .env("MAUSTUDIO_RECOVERY_START", &start)
            .env(
                "MAUSTUDIO_RECOVERY_PREPARED",
                dir.join(format!("prepared-{index}")),
            )
            .env("MAUSTUDIO_RECOVERY_PROCEED", &proceed)
            .env(
                "MAUSTUDIO_RECOVERY_TIMELINE",
                timeline_start_frame.to_string(),
            )
            .spawn();
        match child {
            Ok(child) => children.push(child),
            Err(error) => {
                let _ = fs::write(&start, b"stop");
                stop_children(&mut children);
                let _ = fs::remove_dir_all(&dir);
                panic!("failed to spawn recovery writer {index}: {error}");
            }
        }
    }

    let result = (|| -> Result<(), String> {
        for index in 0..2 {
            wait_for_path(&dir.join(format!("ready-{index}")), Duration::from_secs(5))?;
        }
        fs::write(&start, b"go").map_err(|error| format!("failed to release writers: {error}"))?;
        for index in 0..2 {
            wait_for_path(
                &dir.join(format!("prepared-{index}")),
                Duration::from_secs(5),
            )?;
        }
        fs::write(&proceed, b"go")
            .map_err(|error| format!("failed to release prepared writers: {error}"))?;
        wait_for_children(&mut children, Duration::from_secs(10))?;

        let mut generation_names = fs::read_dir(&dir)
            .map_err(|error| format!("failed to read recovery directory: {error}"))?
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.starts_with("generation-") && name.ends_with(".json"))
            .collect::<Vec<_>>();
        generation_names.sort();
        if generation_names != ["generation-1.json", "generation-2.json"] {
            return Err(format!("unexpected generation files: {generation_names:?}"));
        }

        let mut payloads = [1_u64, 2_u64]
            .into_iter()
            .map(|generation| {
                let project = Project::load(&dir.join(format!("generation-{generation}.json")))
                    .map_err(|error| {
                        format!("failed to load generation {generation}: {error:?}")
                    })?;
                Ok::<_, String>((
                    project.tracks[0].clips[0].timeline_start_frame,
                    project.tracks[0].source_reference.clone(),
                ))
            })
            .collect::<Result<Vec<_>, _>>()?;
        payloads.sort();
        if payloads != [(101, "child-101".into()), (202, "child-202".into())] {
            return Err(format!("unexpected generation payloads: {payloads:?}"));
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::write(&start, b"stop");
        stop_children(&mut children);
    }
    let _ = fs::remove_dir_all(&dir);
    result.unwrap();
}

#[test]
fn recovery_store_does_not_block_on_a_stale_lock_directory() {
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "maustudio-recovery-stale-lock-{}-{suffix}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir(dir.join(".recovery.lock")).unwrap();
    let start = dir.join("start");
    let ready = dir.join("ready");
    let executable = std::env::current_exe().unwrap();
    let mut child = Command::new(executable)
        .args([
            "--exact",
            "recovery_store_generation_writer",
            "--ignored",
            "--nocapture",
        ])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("MAUSTUDIO_RECOVERY_DIR", &dir)
        .env("MAUSTUDIO_RECOVERY_READY", &ready)
        .env("MAUSTUDIO_RECOVERY_START", &start)
        .env("MAUSTUDIO_RECOVERY_TIMELINE", "303")
        .spawn()
        .unwrap();

    let result = (|| -> Result<(), String> {
        wait_for_path(&ready, Duration::from_secs(5))?;
        fs::write(&start, b"go").map_err(|error| format!("failed to release writer: {error}"))?;
        let status = wait_for_child_status(&mut child, Duration::from_secs(5))?;
        #[cfg(unix)]
        {
            if status.success() {
                return Err("legacy lock directory was accepted instead of failing closed".into());
            }
            if dir.join("generation-1.json").exists() {
                return Err("legacy lock directory allowed a generation write".into());
            }
        }
        #[cfg(windows)]
        {
            if !status.success() {
                return Err(format!("Windows stale-lock writer failed with {status}"));
            }
            let project = Project::load(&dir.join("generation-1.json"))
                .map_err(|error| format!("failed to load generated project: {error:?}"))?;
            if project.tracks[0].clips[0].timeline_start_frame != 303 {
                return Err("stale lock writer produced the wrong payload".into());
            }
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::write(&start, b"stop");
        stop_children(std::slice::from_mut(&mut child));
    }
    let _ = fs::remove_dir_all(&dir);
    result.unwrap();
}

#[test]
#[ignore]
fn recovery_store_generation_writer() {
    let directory = PathBuf::from(
        std::env::var_os("MAUSTUDIO_RECOVERY_DIR")
            .expect("MAUSTUDIO_RECOVERY_DIR must be set for the writer helper"),
    );
    let ready = PathBuf::from(
        std::env::var_os("MAUSTUDIO_RECOVERY_READY")
            .expect("MAUSTUDIO_RECOVERY_READY must be set for the writer helper"),
    );
    let start = PathBuf::from(
        std::env::var_os("MAUSTUDIO_RECOVERY_START")
            .expect("MAUSTUDIO_RECOVERY_START must be set for the writer helper"),
    );
    let timeline_start_frame = std::env::var("MAUSTUDIO_RECOVERY_TIMELINE")
        .expect("MAUSTUDIO_RECOVERY_TIMELINE must be set for the writer helper")
        .parse::<usize>()
        .expect("MAUSTUDIO_RECOVERY_TIMELINE must be a number");
    fs::write(&ready, b"ready").unwrap();
    wait_for_path(&start, Duration::from_secs(10)).unwrap();
    if let Some(prepared) = std::env::var_os("MAUSTUDIO_RECOVERY_PREPARED") {
        let proceed = PathBuf::from(
            std::env::var_os("MAUSTUDIO_RECOVERY_PROCEED")
                .expect("MAUSTUDIO_RECOVERY_PROCEED must be set with prepared barrier"),
        );
        fs::write(prepared, b"prepared").unwrap();
        wait_for_path(&proceed, Duration::from_secs(10)).unwrap();
    }

    let mut project = edit_project();
    project.tracks[0].clips[0].timeline_start_frame = timeline_start_frame;
    project.tracks[0].source_reference = format!("child-{timeline_start_frame}");
    RecoveryStore::new(directory, 8)
        .unwrap()
        .write_generation(&project)
        .unwrap();
}

#[test]
fn recovery_store_remains_recoverable_during_concurrent_writes() {
    let dir =
        std::env::temp_dir().join(format!("maustudio-recovery-recover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Arc::new(RecoveryStore::new(&dir, 1).unwrap());
    store.write_generation(&edit_project()).unwrap();

    let writer_store = Arc::clone(&store);
    let writer = thread::spawn(move || {
        for timeline_start_frame in 0..64 {
            let project = ClipEditCommand::move_clip("track", "clip", timeline_start_frame)
                .apply(&edit_project())
                .unwrap();
            writer_store.write_generation(&project).unwrap();
        }
    });

    let mut recoveries = 0;
    for _ in 0..128 {
        store.recover().unwrap();
        recoveries += 1;
    }
    writer.join().unwrap();
    assert!(recoveries > 0);
    assert!(store.recover().is_ok());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn recovery_store_propagates_generation_cleanup_errors() {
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
    assert!(store.generation_path(2).exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn persistence_rejects_invalid_public_project_fields() {
    let root = std::env::temp_dir().join(format!(
        "maustudio-persistence-invariant-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();

    let mut invalid = edit_project();
    invalid.tracks[0].clips[0].frame_length = 0;
    let project_path = root.join("project.json");
    assert!(matches!(
        invalid.save(&project_path),
        Err(ProjectError::InvalidDocument(_))
    ));
    assert!(!project_path.exists());

    invalid.tracks[0].clips[0].frame_length = 8;
    invalid.tracks[0].clips[0].gain = f32::NAN;
    let store = RecoveryStore::new(root.join("recovery"), 2).unwrap();
    assert!(matches!(
        store.write_generation(&invalid),
        Err(ProjectError::InvalidDocument(_))
    ));
    assert!(!store.generation_path(1).exists());

    invalid.tracks[0].clips[0].gain = 1.0;
    invalid.tracks[0].clips[0].crossfade = Some(Crossfade {
        fade_in_frames: 5,
        fade_out_frames: 4,
    });
    assert!(matches!(
        invalid.save(&project_path),
        Err(ProjectError::InvalidDocument(_))
    ));
    assert!(matches!(
        store.write_generation(&invalid),
        Err(ProjectError::InvalidDocument(_))
    ));
    assert!(!store.generation_path(1).exists());

    let _ = fs::remove_dir_all(root);
}

#[test]
fn project_save_preserves_an_existing_valid_target_when_validation_fails() {
    let root = std::env::temp_dir().join(format!(
        "maustudio-persistence-existing-target-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let path = root.join("project.json");
    let valid = edit_project();
    valid.save(&path).unwrap();

    let mut invalid = valid.clone();
    invalid.tracks[0].clips[0].frame_length = 0;
    assert!(matches!(
        invalid.save(&path),
        Err(ProjectError::InvalidDocument(_))
    ));
    assert_eq!(Project::load(&path).unwrap(), valid);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn recovery_store_propagates_generation_directory_errors() {
    let dir = std::env::temp_dir().join(format!(
        "maustudio-recovery-directory-error-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let store = RecoveryStore::new(&dir, 2).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, b"not a directory").unwrap();

    assert!(matches!(store.recover(), Err(ProjectError::Io(_))));
    let _ = std::fs::remove_file(dir);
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
fn roundtrip_preserves_unicode_and_control_characters() {
    let project = Project::new(
        48_000,
        vec![Track::new(
            "轨道 🚀\u{0000}\u{0008}\u{000c}",
            vec![Clip::new("片段 🐈\u{0001}", 0, 0, 1, 0.5, ChannelMapping::MonoToMono).unwrap()],
            "音频/源.wav\u{000b}",
        )],
    )
    .unwrap();
    let path = std::env::temp_dir().join(format!(
        "maustudio-unicode-roundtrip-{}.json",
        std::process::id()
    ));
    project.save(&path).unwrap();
    assert_eq!(Project::load(&path).unwrap(), project);
    let _ = std::fs::remove_file(path);
}

#[test]
fn parser_decodes_unicode_escape_sequences() {
    let path = std::env::temp_dir().join(format!(
        "maustudio-unicode-escape-{}.json",
        std::process::id()
    ));
    std::fs::write(
        &path,
        br#"{"version":1,"sample_rate":48000,"tracks":[{"id":"\u8f68\u9053 \ud83d\ude80","source_reference":"source","clips":[{"id":"clip","source_start":0,"timeline_start":0,"length":1,"gain":1,"channel_mapping":"mono_to_mono"}]}]}"#,
    )
    .unwrap();

    let project = Project::load(&path).unwrap();
    assert_eq!(project.tracks[0].id, "轨道 🚀");
    let _ = std::fs::remove_file(path);
}

#[test]
fn project_save_keeps_existing_target_when_atomic_replace_fails() {
    let root = std::env::temp_dir().join(format!(
        "maustudio-project-save-atomic-error-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let destination = root.join("project.json");
    std::fs::create_dir(&destination).unwrap();

    assert!(edit_project().save(&destination).is_err());
    assert!(destination.is_dir());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn recovery_falls_back_from_corrupt_latest_generation() {
    let project = edit_project();
    let dir = std::env::temp_dir().join(format!(
        "maustudio-recovery-corrupt-latest-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let store = RecoveryStore::new(&dir, 3).unwrap();
    store.write_generation(&project).unwrap();
    store
        .write_generation(
            &ClipEditCommand::move_clip("track", "clip", 20)
                .apply(&project)
                .unwrap(),
        )
        .unwrap();
    std::fs::write(store.generation_path(2), b"{\"version\":1").unwrap();

    assert_eq!(store.recover().unwrap(), project);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn recovery_reports_error_when_all_generations_are_corrupt() {
    let project = edit_project();
    let dir = std::env::temp_dir().join(format!(
        "maustudio-recovery-all-corrupt-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let store = RecoveryStore::new(&dir, 3).unwrap();
    store.write_generation(&project).unwrap();
    std::fs::write(store.generation_path(1), b"truncated").unwrap();

    assert!(matches!(
        store.recover(),
        Err(ProjectError::InvalidDocument(_))
    ));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn project_save_cleans_up_temporary_file_when_write_cannot_start() {
    let root = std::env::temp_dir().join(format!(
        "maustudio-project-save-write-error-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let parent = root.join("parent");
    std::fs::write(&parent, b"file").unwrap();
    let path = parent.join("project.json");

    assert!(edit_project().save(&path).is_err());
    assert!(!std::fs::read_dir(&root)
        .unwrap()
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().contains(".tmp-")));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn recovery_write_cleans_up_temporary_file_when_write_cannot_start() {
    let root = std::env::temp_dir().join(format!(
        "maustudio-recovery-write-error-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let directory = root.join("recovery");
    std::fs::create_dir(&directory).unwrap();
    let store = RecoveryStore::new(&directory, 1).unwrap();
    std::fs::remove_dir(&directory).unwrap();
    std::fs::write(&directory, b"file").unwrap();

    assert!(store.write_generation(&edit_project()).is_err());
    assert!(!std::fs::read_dir(&root)
        .unwrap()
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().contains(".tmp-")));
    let _ = std::fs::remove_dir_all(root);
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

#[test]
fn unavailable_plugin_state_roundtrips_without_loss() {
    let descriptor = PluginDescriptor::new(
        PluginIdentity::new("厂商", "效果器", "1.2", "uid-123"),
        PluginArchitecture::Unknown("vendor\"architecture".into()),
        vec![PluginBus::new("main", 2, 2).unwrap()],
        vec![PluginParameter::new("mix", 0.75).unwrap()],
        128,
    )
    .unwrap();
    let state = PluginState::new(
        vec![0, 1, 254, 255],
        vec![PluginParameter::new("mix", 0.25).unwrap()],
    )
    .unwrap();
    let snapshot = PluginSnapshot::new(
        descriptor,
        PluginAvailability::Unavailable("未安装".into()),
        state,
    )
    .unwrap();
    let project = Project::new_with_plugins(48_000, vec![], vec![snapshot]).unwrap();
    let path = std::env::temp_dir().join(format!(
        "maustudio-plugin-roundtrip-{}.json",
        std::process::id()
    ));
    project.save(&path).unwrap();
    let loaded = Project::load(&path).unwrap();
    assert_eq!(loaded.plugins, project.plugins);
    let _ = fs::remove_file(path);
}

#[test]
fn unknown_available_plugin_architecture_is_rejected() {
    let path = std::env::temp_dir().join(format!(
        "maustudio-unknown-plugin-{}.json",
        std::process::id()
    ));
    fs::write(
        &path,
        br#"{"version":1,"sample_rate":48000,"tracks":[],"plugins":[{"vendor":"vendor","name":"plugin","plugin_version":"1.0","uid":"uid","architecture":"future_cpu","availability":"available","latency":0,"buses":[],"descriptor_parameters":[],"parameters":[],"opaque_hex":""}]}"#,
    )
    .unwrap();
    assert!(matches!(
        Project::load(&path),
        Err(ProjectError::InvalidDocument(_))
    ));
    let _ = fs::remove_file(path);
}
#[test]
fn old_project_without_plugins_loads_with_empty_plugin_list() {
    let path =
        std::env::temp_dir().join(format!("maustudio-old-project-{}.json", std::process::id()));
    fs::write(&path, br#"{"version":1,"sample_rate":48000,"tracks":[]}"#).unwrap();
    let project = Project::load(&path).unwrap();
    assert!(project.plugins.is_empty());
    let _ = fs::remove_file(path);
}

#[test]
fn malformed_plugin_availability_is_rejected() {
    let path = std::env::temp_dir().join(format!(
        "maustudio-malformed-plugin-{}.json",
        std::process::id()
    ));
    fs::write(
        &path,
        br#"{"version":1,"sample_rate":48000,"tracks":[],"plugins":[{"vendor":"vendor","name":"plugin","plugin_version":"1.0","uid":"uid","architecture":"windows_x64","availability":"not-a-status","latency":0,"buses":[],"descriptor_parameters":[],"parameters":[],"opaque_hex":""}]}"#,
    )
    .unwrap();
    assert!(matches!(
        Project::load(&path),
        Err(ProjectError::InvalidDocument(_))
    ));
    let _ = fs::remove_file(path);
}

#[test]
fn mismatched_plugin_state_parameter_is_rejected() {
    let path = std::env::temp_dir().join(format!(
        "maustudio-mismatched-plugin-state-{}.json",
        std::process::id()
    ));
    fs::write(
        &path,
        br#"{"version":1,"sample_rate":48000,"tracks":[],"plugins":[{"vendor":"vendor","name":"plugin","plugin_version":"1.0","uid":"uid","architecture":"windows_x64","availability":"unavailable:not-loaded","latency":0,"buses":[],"descriptor_parameters":[{"id":"mix","value":0.75}],"parameters":[{"id":"stale","value":0.25}],"opaque_hex":""}]}"#,
    )
    .unwrap();
    assert!(matches!(
        Project::load(&path),
        Err(ProjectError::InvalidDocument(_))
    ));
    let _ = fs::remove_file(path);
}
