use audio_core::PcmBuffer;
use plugin_core::{
    PluginArchitecture, PluginAvailability, PluginBus, PluginDescriptor, PluginIdentity,
    PluginParameter, PluginSnapshot, PluginState,
};
use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(unix)]
use std::os::fd::AsRawFd;

static TEMP_FILE_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq)]
pub enum ChannelMapping {
    MonoToMono,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub id: String,
    pub source_start_frame: usize,
    pub timeline_start_frame: usize,
    pub frame_length: usize,
    pub gain: f32,
    pub channel_mapping: ChannelMapping,
    pub crossfade: Option<Crossfade>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Crossfade {
    pub fade_in_frames: usize,
    pub fade_out_frames: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClipEditCommand {
    Move {
        track_id: String,
        clip_id: String,
        timeline_start_frame: usize,
    },
    Trim {
        track_id: String,
        clip_id: String,
        source_start_frame: usize,
        frame_length: usize,
    },
    Gain {
        track_id: String,
        clip_id: String,
        gain: f32,
    },
    Crossfade {
        track_id: String,
        clip_id: String,
        crossfade: Option<Crossfade>,
    },
}

impl ClipEditCommand {
    pub fn move_clip(
        track_id: impl Into<String>,
        clip_id: impl Into<String>,
        timeline_start_frame: usize,
    ) -> Self {
        Self::Move {
            track_id: track_id.into(),
            clip_id: clip_id.into(),
            timeline_start_frame,
        }
    }
    pub fn trim_clip(
        track_id: impl Into<String>,
        clip_id: impl Into<String>,
        source_start_frame: usize,
        frame_length: usize,
    ) -> Self {
        Self::Trim {
            track_id: track_id.into(),
            clip_id: clip_id.into(),
            source_start_frame,
            frame_length,
        }
    }
    pub fn set_gain(track_id: impl Into<String>, clip_id: impl Into<String>, gain: f32) -> Self {
        Self::Gain {
            track_id: track_id.into(),
            clip_id: clip_id.into(),
            gain,
        }
    }
    pub fn set_crossfade(
        track_id: impl Into<String>,
        clip_id: impl Into<String>,
        crossfade: Option<Crossfade>,
    ) -> Self {
        Self::Crossfade {
            track_id: track_id.into(),
            clip_id: clip_id.into(),
            crossfade,
        }
    }

    pub fn apply(&self, project: &Project) -> Result<Project, ProjectError> {
        let (track_id, clip_id) = self.target();
        let mut edited = project.clone();
        let track = edited
            .tracks
            .iter_mut()
            .find(|track| track.id == track_id)
            .ok_or_else(|| ProjectError::InvalidDocument("track not found".into()))?;
        let clip = track
            .clips
            .iter_mut()
            .find(|clip| clip.id == clip_id)
            .ok_or_else(|| ProjectError::InvalidDocument("clip not found".into()))?;
        match self {
            Self::Move {
                timeline_start_frame,
                ..
            } => {
                clip.timeline_start_frame = *timeline_start_frame;
            }
            Self::Trim {
                source_start_frame,
                frame_length,
                ..
            } => {
                if *frame_length == 0 {
                    return Err(ProjectError::InvalidDocument("invalid trim length".into()));
                }
                if let Some(crossfade) = &clip.crossfade {
                    validate_crossfade(crossfade, *frame_length)?;
                }
                clip.source_start_frame = *source_start_frame;
                clip.frame_length = *frame_length;
            }
            Self::Gain { gain, .. } => {
                if !gain.is_finite() {
                    return Err(ProjectError::InvalidDocument("invalid gain".into()));
                }
                clip.gain = *gain;
            }
            Self::Crossfade { crossfade, .. } => {
                if let Some(crossfade) = crossfade {
                    validate_crossfade(crossfade, clip.frame_length)?;
                }
                clip.crossfade = crossfade.clone();
            }
        }
        Ok(edited)
    }

    fn target(&self) -> (&str, &str) {
        match self {
            Self::Move {
                track_id, clip_id, ..
            }
            | Self::Trim {
                track_id, clip_id, ..
            }
            | Self::Gain {
                track_id, clip_id, ..
            }
            | Self::Crossfade {
                track_id, clip_id, ..
            } => (track_id, clip_id),
        }
    }
}

pub type EditCommand = ClipEditCommand;

fn validate_crossfade(crossfade: &Crossfade, frame_length: usize) -> Result<(), ProjectError> {
    if crossfade
        .fade_in_frames
        .checked_add(crossfade.fade_out_frames)
        .is_none_or(|total| total > frame_length)
    {
        return Err(ProjectError::InvalidDocument(
            "crossfade exceeds clip".into(),
        ));
    }
    Ok(())
}
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub id: String,
    pub clips: Vec<Clip>,
    pub source_reference: String,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    pub version: u32,
    pub sample_rate: u32,
    pub tracks: Vec<Track>,
    pub plugins: Vec<PluginSnapshot>,
}
#[derive(Debug)]
pub enum ProjectError {
    InvalidDocument(String),
    Io(io::Error),
}
impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ProjectError {}
impl From<io::Error> for ProjectError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl Clip {
    pub fn new(
        id: impl Into<String>,
        source_start_frame: usize,
        timeline_start_frame: usize,
        frame_length: usize,
        gain: f32,
        channel_mapping: ChannelMapping,
    ) -> Result<Self, ProjectError> {
        if frame_length == 0 || !gain.is_finite() {
            return Err(ProjectError::InvalidDocument("invalid clip".into()));
        }
        Ok(Self {
            id: id.into(),
            source_start_frame,
            timeline_start_frame,
            frame_length,
            gain,
            channel_mapping,
            crossfade: None,
        })
    }
    pub fn render_into(
        &self,
        source: &PcmBuffer,
        out: &mut [f32],
        out_start: usize,
    ) -> Result<(), ProjectError> {
        if source.channels() != 1 {
            return Err(ProjectError::InvalidDocument(
                "only mono mapping supported".into(),
            ));
        }
        for i in 0..self.frame_length {
            let Some(si) = self.source_start_frame.checked_add(i) else {
                continue;
            };
            let Some(oi) = out_start
                .checked_add(self.timeline_start_frame)
                .and_then(|v| v.checked_add(i))
            else {
                continue;
            };
            if si < source.frames() && oi < out.len() {
                out[oi] += source.samples()[si] * self.gain;
            }
        }
        Ok(())
    }
}
impl Track {
    pub fn new(
        id: impl Into<String>,
        clips: Vec<Clip>,
        source_reference: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            clips,
            source_reference: source_reference.into(),
        }
    }
}
impl Project {
    pub fn new(sample_rate: u32, tracks: Vec<Track>) -> Result<Self, ProjectError> {
        Self::new_with_plugins(sample_rate, tracks, Vec::new())
    }

    pub fn new_with_plugins(
        sample_rate: u32,
        tracks: Vec<Track>,
        plugins: Vec<PluginSnapshot>,
    ) -> Result<Self, ProjectError> {
        if sample_rate == 0 {
            return Err(ProjectError::InvalidDocument("invalid sample rate".into()));
        }
        Ok(Self {
            version: 1,
            sample_rate,
            tracks,
            plugins,
        })
    }

    pub fn validate(&self) -> Result<(), ProjectError> {
        if self.version != 1 {
            return Err(ProjectError::InvalidDocument("unsupported version".into()));
        }
        if self.sample_rate == 0 {
            return Err(ProjectError::InvalidDocument("invalid sample rate".into()));
        }
        for plugin in &self.plugins {
            plugin.validate().map_err(|error| {
                ProjectError::InvalidDocument(format!("invalid plugin snapshot: {error}"))
            })?;
        }
        for track in &self.tracks {
            for clip in &track.clips {
                if clip.frame_length == 0 || !clip.gain.is_finite() {
                    return Err(ProjectError::InvalidDocument("invalid clip".into()));
                }
                if let Some(crossfade) = &clip.crossfade {
                    validate_crossfade(crossfade, clip.frame_length)?;
                }
            }
        }
        Ok(())
    }

    pub fn save(&self, path: &Path) -> Result<(), ProjectError> {
        self.validate()?;
        let mut tmp = PathBuf::from(path);
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let file_id = TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed);
        tmp.set_extension(format!("tmp-{}-{}-{}", std::process::id(), suffix, file_id));
        if let Err(error) = fs::write(&tmp, self.to_json()) {
            let _ = fs::remove_file(&tmp);
            return Err(error.into());
        }
        if let Err(error) = atomic_replace(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(error.into());
        }
        Ok(())
    }
    pub fn load(path: &Path) -> Result<Self, ProjectError> {
        Self::from_json(&fs::read_to_string(path)?)
    }
    fn to_json(&self) -> String {
        fn esc(s: &str) -> String {
            s.chars()
                .flat_map(|c| match c {
                    '"' => "\\\"".chars().collect::<Vec<_>>(),
                    '\\' => "\\\\".chars().collect(),
                    '\n' => "\\n".chars().collect(),
                    '\r' => "\\r".chars().collect(),
                    '\t' => "\\t".chars().collect(),
                    c if c.is_control() => format!("\\u{:04x}", c as u32).chars().collect(),
                    c => vec![c],
                })
                .collect()
        }
        let tracks = self.tracks.iter().map(|t| { let clips = t.clips.iter().map(|c| {
            let crossfade = c
                .crossfade
                .as_ref()
                .map(|f| format!(r#","crossfade":{{"fade_in":{},"fade_out":{}}}"#, f.fade_in_frames, f.fade_out_frames))
                .unwrap_or_default();
            format!(r#"{{"id":"{}","source_start":{},"timeline_start":{},"length":{},"gain":{},"channel_mapping":"mono_to_mono"{}}}"#, esc(&c.id), c.source_start_frame, c.timeline_start_frame, c.frame_length, c.gain, crossfade)
        }).collect::<Vec<_>>().join(","); format!(r#"{{"id":"{}","source_reference":"{}","clips":[{}]}}"#, esc(&t.id), esc(&t.source_reference), clips) }).collect::<Vec<_>>().join(",");
        let plugins = self
            .plugins
            .iter()
            .map(|plugin| {
                let identity = plugin.descriptor().identity();
                let buses = plugin
                    .descriptor()
                    .buses()
                    .iter()
                    .map(|bus| {
                        format!(
                            r#"{{"name":"{}","inputs":{},"outputs":{}}}"#,
                            esc(bus.name()),
                            bus.inputs(),
                            bus.outputs()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                let descriptor_parameters = plugin
                    .descriptor()
                    .parameters()
                    .iter()
                    .map(|parameter| {
                        format!(
                            r#"{{"id":"{}","value":{}}}"#,
                            esc(parameter.id()),
                            parameter.value()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                let parameters = plugin
                    .state()
                    .parameters()
                    .iter()
                    .map(|parameter| {
                        format!(
                            r#"{{"id":"{}","value":{}}}"#,
                            esc(parameter.id()),
                            parameter.value()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                let opaque_hex = plugin
                    .state()
                    .opaque_data()
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>();
                format!(
                    r#"{{"vendor":"{}","name":"{}","plugin_version":"{}","uid":"{}","architecture":"{}","availability":"{}","latency":{},"buses":[{}],"descriptor_parameters":[{}],"parameters":[{}],"opaque_hex":"{}"}}"#,
                    esc(identity.vendor()),
                    esc(identity.name()),
                    esc(identity.version()),
                    esc(identity.uid()),
                    esc(plugin.descriptor().architecture().as_str()),
                    esc(&plugin.availability().as_tag()),
                    plugin.descriptor().latency_frames(),
                    buses,
                    descriptor_parameters,
                    parameters,
                    opaque_hex
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"version":{},"sample_rate":{},"tracks":[{}],"plugins":[{}]}}"#,
            self.version, self.sample_rate, tracks, plugins
        )
    }
    fn from_json(s: &str) -> Result<Self, ProjectError> {
        let value = JsonParser::new(s).parse()?;
        value.object()?;
        let version = value.u32("version")?;
        if version != 1 {
            return Err(ProjectError::InvalidDocument("unsupported version".into()));
        }
        let sample_rate = value.u32("sample_rate")?;
        let tracks = value
            .array("tracks")?
            .iter()
            .map(parse_track)
            .collect::<Result<Vec<_>, _>>()?;
        let plugins = value
            .optional_array("plugins")?
            .map(|items| items.iter().map(parse_plugin).collect())
            .transpose()?;
        Project::new_with_plugins(sample_rate, tracks, plugins.unwrap_or_default())
    }
}

#[derive(Debug, Clone)]
struct HistoryEntry {
    command: ClipEditCommand,
    before: Project,
    after: Project,
}

#[derive(Debug, Clone)]
pub struct EditHistory {
    current: Project,
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    limit: usize,
}

impl EditHistory {
    pub fn new(project: Project, limit: usize) -> Self {
        Self {
            current: project,
            undo: Vec::new(),
            redo: Vec::new(),
            limit,
        }
    }

    pub fn current(&self) -> &Project {
        &self.current
    }

    pub fn execute(&mut self, command: ClipEditCommand) -> Result<&Project, ProjectError> {
        let after = command.apply(&self.current)?;
        let before = self.current.clone();
        if self.limit > 0 {
            if let Some(last) = self.undo.last_mut() {
                if can_coalesce(&last.command, &command) {
                    last.after = after.clone();
                    last.command = command;
                    self.current = after;
                    self.redo.clear();
                    return Ok(&self.current);
                }
            }
            self.undo.push(HistoryEntry {
                command,
                before,
                after: after.clone(),
            });
            if self.undo.len() > self.limit {
                self.undo.remove(0);
            }
        }
        self.current = after;
        self.redo.clear();
        Ok(&self.current)
    }

    pub fn undo(&mut self) -> Option<&Project> {
        let entry = self.undo.pop()?;
        self.current = entry.before.clone();
        self.redo.push(entry);
        Some(&self.current)
    }

    pub fn redo(&mut self) -> Option<&Project> {
        let entry = self.redo.pop()?;
        self.current = entry.after.clone();
        self.undo.push(entry);
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        Some(&self.current)
    }

    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }
}

fn can_coalesce(previous: &ClipEditCommand, next: &ClipEditCommand) -> bool {
    match (previous, next) {
        (
            ClipEditCommand::Gain {
                track_id: previous_track,
                clip_id: previous_clip,
                ..
            },
            ClipEditCommand::Gain {
                track_id: next_track,
                clip_id: next_clip,
                ..
            },
        ) => previous_track == next_track && previous_clip == next_clip,
        _ => false,
    }
}

#[derive(Debug, Clone)]
pub struct RecoveryStore {
    directory: PathBuf,
    max_generations: usize,
}

struct RecoveryLock {
    #[cfg(unix)]
    file: fs::File,
    #[cfg(windows)]
    handle: *mut std::ffi::c_void,
}

impl RecoveryLock {
    fn acquire(directory: &Path) -> io::Result<Self> {
        #[cfg(windows)]
        {
            let name = recovery_mutex_name(directory)?;
            let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }

            match unsafe { WaitForSingleObject(handle, INFINITE) } {
                WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self { handle }),
                WAIT_FAILED => {
                    let error = io::Error::last_os_error();
                    unsafe {
                        CloseHandle(handle);
                    }
                    Err(error)
                }
                result => {
                    unsafe {
                        CloseHandle(handle);
                    }
                    Err(io::Error::new(
                        io::ErrorKind::Other,
                        format!("WaitForSingleObject returned {result:#x}"),
                    ))
                }
            }
        }

        #[cfg(unix)]
        {
            let path = directory.join(".recovery.lock");
            let file = fs::OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .open(&path)?;
            if unsafe { flock(file.as_raw_fd(), LOCK_EX) } != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { file })
        }

        #[cfg(not(any(unix, windows)))]
        {
            let _ = directory;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "recovery locking is unsupported on this platform",
            ))
        }
    }

    #[cfg(test)]
    fn try_acquire(directory: &Path) -> io::Result<Option<Self>> {
        #[cfg(windows)]
        {
            let name = recovery_mutex_name(directory)?;
            let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            match unsafe { WaitForSingleObject(handle, 0) } {
                WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Some(Self { handle })),
                WAIT_TIMEOUT => {
                    unsafe {
                        CloseHandle(handle);
                    }
                    Ok(None)
                }
                WAIT_FAILED => {
                    let error = io::Error::last_os_error();
                    unsafe {
                        CloseHandle(handle);
                    }
                    Err(error)
                }
                result => {
                    unsafe {
                        CloseHandle(handle);
                    }
                    Err(io::Error::new(
                        io::ErrorKind::Other,
                        format!("WaitForSingleObject returned {result:#x}"),
                    ))
                }
            }
        }

        #[cfg(unix)]
        {
            let path = directory.join(".recovery.lock");
            let file = fs::OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .open(&path)?;
            match unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) } {
                0 => Ok(Some(Self { file })),
                -1 => {
                    let error = io::Error::last_os_error();
                    if error.kind() == io::ErrorKind::WouldBlock {
                        Ok(None)
                    } else {
                        Err(error)
                    }
                }
                result => Err(io::Error::other(format!("flock returned {result}"))),
            }
        }

        #[cfg(not(any(unix, windows)))]
        {
            let _ = directory;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "recovery locking is unsupported on this platform",
            ))
        }
    }
}

impl Drop for RecoveryLock {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            ReleaseMutex(self.handle);
            CloseHandle(self.handle);
        }

        #[cfg(unix)]
        unsafe {
            let _ = flock(self.file.as_raw_fd(), LOCK_UN);
        }
    }
}

#[cfg(unix)]
const LOCK_EX: i32 = 2;

#[cfg(unix)]
const LOCK_UN: i32 = 8;

#[cfg(unix)]
const LOCK_NB: i32 = 4;

#[cfg(all(windows, test))]
const WAIT_TIMEOUT: u32 = 0x0000_0102;

#[cfg(unix)]
unsafe extern "C" {
    fn flock(fd: i32, operation: i32) -> i32;
}

impl RecoveryStore {
    pub fn new(
        directory: impl Into<PathBuf>,
        max_generations: usize,
    ) -> Result<Self, ProjectError> {
        let directory = directory.into();
        fs::create_dir_all(&directory)?;
        Ok(Self {
            directory,
            max_generations: max_generations.max(1),
        })
    }

    pub fn generation_path(&self, generation: u64) -> PathBuf {
        self.directory.join(format!("generation-{generation}.json"))
    }

    pub fn write_generation(&self, project: &Project) -> Result<u64, ProjectError> {
        project.validate()?;
        let _lock = RecoveryLock::acquire(&self.directory)?;
        let next = self
            .latest_generation()?
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| ProjectError::InvalidDocument("generation overflow".into()))?;
        let path = self.generation_path(next);
        let mut tmp = path.clone();
        let file_id = TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed);
        tmp.set_extension(format!("tmp-{}-{}", std::process::id(), file_id));
        if let Err(error) = fs::write(&tmp, project.to_json()) {
            let _ = fs::remove_file(&tmp);
            return Err(error.into());
        }
        if let Err(error) = atomic_replace(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(error.into());
        }
        self.prune_generations(next)?;
        Ok(next)
    }

    pub fn recover(&self) -> Result<Project, ProjectError> {
        let _lock = RecoveryLock::acquire(&self.directory)?;
        let mut generations = self.generations()?;
        generations.sort_unstable_by(|a, b| b.cmp(a));
        let found = !generations.is_empty();
        for generation in generations {
            match Project::load(&self.generation_path(generation)) {
                Ok(project) => return Ok(project),
                Err(ProjectError::InvalidDocument(_)) => continue,
                Err(error @ ProjectError::Io(_)) => return Err(error),
            }
        }
        if found {
            Err(ProjectError::InvalidDocument(
                "no valid recovery generation".into(),
            ))
        } else {
            Err(ProjectError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "no recovery generation",
            )))
        }
    }

    fn latest_generation(&self) -> Result<Option<u64>, ProjectError> {
        Ok(self.generations()?.into_iter().max())
    }

    fn generations(&self) -> Result<Vec<u64>, ProjectError> {
        let mut generations = Vec::new();
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Some(number) = name
                .strip_prefix("generation-")
                .and_then(|name| name.strip_suffix(".json"))
            else {
                continue;
            };
            if let Ok(generation) = number.parse::<u64>() {
                if generation.to_string() == number {
                    generations.push(generation);
                }
            }
        }
        Ok(generations)
    }

    fn prune_generations(&self, latest: u64) -> Result<(), ProjectError> {
        let minimum = latest.saturating_sub(self.max_generations as u64 - 1);
        for generation in self.generations()? {
            if generation < minimum {
                fs::remove_file(self.generation_path(generation))?;
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
fn recovery_mutex_name(directory: &Path) -> io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;

    let normalized = fs::canonicalize(directory)?;
    // Hash the canonical path into a fixed-length kernel object name.
    let mut hash = 0xcbf29ce484222325u64;
    for unit in normalized.as_os_str().encode_wide() {
        for byte in unit.to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    let name = format!("Local\\MaustudioRecovery-{hash:016x}");
    Ok(name.encode_utf16().chain(Some(0)).collect())
}

#[cfg(not(windows))]
fn atomic_replace(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

#[cfg(windows)]
fn atomic_replace(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;
    let from: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    let replaced = unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if replaced == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(
        mutex_attributes: *const std::ffi::c_void,
        initial_owner: i32,
        name: *const u16,
    ) -> *mut std::ffi::c_void;
    fn WaitForSingleObject(handle: *mut std::ffi::c_void, milliseconds: u32) -> u32;
    fn ReleaseMutex(handle: *mut std::ffi::c_void) -> i32;
    fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
    fn MoveFileExW(existing_file_name: *const u16, new_file_name: *const u16, flags: u32) -> i32;
}

#[cfg(windows)]
const WAIT_OBJECT_0: u32 = 0x0000_0000;
#[cfg(windows)]
const WAIT_ABANDONED: u32 = 0x0000_0080;
#[cfg(windows)]
const WAIT_FAILED: u32 = 0xffff_ffff;
#[cfg(windows)]
const INFINITE: u32 = 0xffff_ffff;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_atomic_replace_keeps_existing_project() {
        let directory =
            std::env::temp_dir().join(format!("maustudio-atomic-replace-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let destination = directory.join("project.json");
        let source = directory.join("replacement.tmp");
        let project = Project::new(48_000, Vec::new()).unwrap();
        project.save(&destination).unwrap();

        assert!(atomic_replace(&source, &destination).is_err());
        assert_eq!(Project::load(&destination).unwrap(), project);
        let _ = fs::remove_dir_all(directory);
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn recovery_lock_blocks_a_second_process_until_the_first_releases_it() {
        let directory = std::env::temp_dir().join(format!(
            "maustudio-recovery-lock-process-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let ready = directory.join("ready");
        let start = directory.join("start");
        let blocked = directory.join("blocked");
        let acquired = directory.join("acquired");
        let release = directory.join("release");
        let _lock = RecoveryLock::acquire(&directory).unwrap();
        let executable = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(executable)
            .args([
                "--exact",
                "tests::recovery_lock_child",
                "--ignored",
                "--nocapture",
            ])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("MAUSTUDIO_LOCK_DIR", &directory)
            .env("MAUSTUDIO_LOCK_READY", &ready)
            .env("MAUSTUDIO_LOCK_START", &start)
            .env("MAUSTUDIO_LOCK_BLOCKED", &blocked)
            .env("MAUSTUDIO_LOCK_ACQUIRED", &acquired)
            .env("MAUSTUDIO_LOCK_RELEASE", &release)
            .spawn()
            .unwrap();

        let result = (|| -> Result<(), String> {
            wait_for_test_path(&ready)?;
            fs::write(&start, b"go").map_err(|error| error.to_string())?;
            wait_for_test_path(&blocked)?;
            if acquired.exists() {
                return Err(
                    "child acquired the recovery lock before the first owner released it".into(),
                );
            }
            if child
                .try_wait()
                .map_err(|error| error.to_string())?
                .is_some()
            {
                return Err(
                    "child exited while the first owner still held the recovery lock".into(),
                );
            }
            drop(_lock);
            fs::write(&release, b"go").map_err(|error| error.to_string())?;
            wait_for_child(&mut child)
        })();
        if result.is_err() {
            let _ = fs::write(&start, b"stop");
            let _ = fs::write(&release, b"stop");
            let _ = child.kill();
            let cleanup_deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if std::time::Instant::now() < cleanup_deadline => {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    Ok(None) => panic!("lock child did not exit after termination"),
                    Err(error) => panic!("failed to reap lock child: {error}"),
                }
            }
        }
        let _ = fs::remove_dir_all(directory);
        result.unwrap();
    }

    #[cfg(any(unix, windows))]
    #[test]
    #[ignore]
    fn recovery_lock_child() {
        let directory = PathBuf::from(std::env::var_os("MAUSTUDIO_LOCK_DIR").unwrap());
        let ready = PathBuf::from(std::env::var_os("MAUSTUDIO_LOCK_READY").unwrap());
        let start = PathBuf::from(std::env::var_os("MAUSTUDIO_LOCK_START").unwrap());
        let blocked = PathBuf::from(std::env::var_os("MAUSTUDIO_LOCK_BLOCKED").unwrap());
        let acquired = PathBuf::from(std::env::var_os("MAUSTUDIO_LOCK_ACQUIRED").unwrap());
        let release = PathBuf::from(std::env::var_os("MAUSTUDIO_LOCK_RELEASE").unwrap());
        fs::write(&ready, b"ready").unwrap();
        wait_for_test_path(&start).unwrap();
        match RecoveryLock::try_acquire(&directory).unwrap() {
            Some(lock) => {
                drop(lock);
                fs::write(&acquired, b"acquired-before-release").unwrap();
                return;
            }
            None => fs::write(&blocked, b"blocked").unwrap(),
        }
        let _lock = RecoveryLock::acquire(&directory).unwrap();
        fs::write(&acquired, b"acquired").unwrap();
        wait_for_test_path(&release).unwrap();
    }

    fn wait_for_test_path(path: &Path) -> Result<(), String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !path.exists() {
            if std::time::Instant::now() >= deadline {
                return Err(format!("timed out waiting for {}", path.display()));
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Ok(())
    }

    fn wait_for_child(child: &mut std::process::Child) -> Result<(), String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match child.try_wait().map_err(|error| error.to_string())? {
                Some(status) if status.success() => return Ok(()),
                Some(status) => return Err(format!("lock child exited with {status}")),
                None if std::time::Instant::now() >= deadline => {
                    return Err("timed out waiting for lock child".into());
                }
                None => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn recovery_mutex_name_is_stable_and_directory_scoped() {
        let root = std::env::temp_dir().join(format!(
            "maustudio-recovery-mutex-name-{}",
            std::process::id()
        ));
        let first = root.join("first");
        let second = root.join("second");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();

        assert_eq!(
            recovery_mutex_name(&first).unwrap(),
            recovery_mutex_name(&first).unwrap()
        );
        assert_ne!(
            recovery_mutex_name(&first).unwrap(),
            recovery_mutex_name(&second).unwrap()
        );

        let _ = fs::remove_dir_all(root);
    }
}

#[derive(Debug)]
enum Json {
    Null,
    Bool(()),
    Number(String),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}
type JResult<T> = Result<T, ProjectError>;
impl Json {
    fn object(&self) -> JResult<&[(String, Json)]> {
        if let Self::Object(v) = self {
            Ok(v)
        } else {
            Err(ProjectError::InvalidDocument("expected object".into()))
        }
    }
    fn array(&self, k: &str) -> JResult<&[Json]> {
        self.field(k)?.array_value()
    }
    fn array_value(&self) -> JResult<&[Json]> {
        if let Self::Array(v) = self {
            Ok(v)
        } else {
            Err(ProjectError::InvalidDocument("expected array".into()))
        }
    }
    fn optional_array(&self, k: &str) -> JResult<Option<&[Json]>> {
        match self.object()?.iter().find(|(name, _)| name == k) {
            Some((_, value)) => value.array_value().map(Some),
            None => Ok(None),
        }
    }
    fn field(&self, k: &str) -> JResult<&Json> {
        self.object()?
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v)
            .ok_or_else(|| ProjectError::InvalidDocument(format!("missing {k}")))
    }
    fn string(&self, k: &str) -> JResult<&str> {
        match self.field(k)? {
            Self::String(v) => Ok(v),
            _ => Err(ProjectError::InvalidDocument(format!("invalid {k}"))),
        }
    }
    fn usize(&self, k: &str) -> JResult<usize> {
        self.string_or_number(k)?
            .parse()
            .map_err(|_| ProjectError::InvalidDocument(format!("invalid {k}")))
    }
    fn u32(&self, k: &str) -> JResult<u32> {
        self.usize(k)?
            .try_into()
            .map_err(|_| ProjectError::InvalidDocument(format!("invalid {k}")))
    }
    fn f32(&self, k: &str) -> JResult<f32> {
        self.string_or_number(k)?
            .parse()
            .map_err(|_| ProjectError::InvalidDocument(format!("invalid {k}")))
    }
    fn string_or_number(&self, k: &str) -> JResult<String> {
        match self.field(k)? {
            Self::String(v) => Ok(v.clone()),
            Self::Number(v) => Ok(v.clone()),
            _ => Err(ProjectError::InvalidDocument(format!("invalid {k}"))),
        }
    }
}
fn parse_track(v: &Json) -> JResult<Track> {
    let id = v.string("id")?.to_owned();
    let source = v.string("source_reference")?.to_owned();
    let clips = v
        .array("clips")?
        .iter()
        .map(|c| {
            let mapping = c.string("channel_mapping")?;
            if mapping != "mono_to_mono" {
                return Err(ProjectError::InvalidDocument(
                    "unsupported channel mapping".into(),
                ));
            }
            let mut clip = Clip::new(
                c.string("id")?.to_owned(),
                c.usize("source_start")?,
                c.usize("timeline_start")?,
                c.usize("length")?,
                c.f32("gain")?,
                ChannelMapping::MonoToMono,
            )?;
            if let Ok(crossfade) = c.field("crossfade") {
                let crossfade = Crossfade {
                    fade_in_frames: crossfade.usize("fade_in")?,
                    fade_out_frames: crossfade.usize("fade_out")?,
                };
                validate_crossfade(&crossfade, clip.frame_length)?;
                clip.crossfade = Some(crossfade);
            }
            Ok(clip)
        })
        .collect::<JResult<Vec<_>>>()?;
    Ok(Track::new(id, clips, source))
}
fn parse_plugin(v: &Json) -> JResult<PluginSnapshot> {
    let identity = PluginIdentity::new(
        v.string("vendor")?.to_owned(),
        v.string("name")?.to_owned(),
        v.string("plugin_version")?.to_owned(),
        v.string("uid")?.to_owned(),
    );
    let buses = v
        .array("buses")?
        .iter()
        .map(|bus| {
            PluginBus::new(
                bus.string("name")?.to_owned(),
                bus.usize("inputs")?.try_into().map_err(|_| {
                    ProjectError::InvalidDocument("invalid plugin bus inputs".into())
                })?,
                bus.usize("outputs")?.try_into().map_err(|_| {
                    ProjectError::InvalidDocument("invalid plugin bus outputs".into())
                })?,
            )
            .map_err(|error| ProjectError::InvalidDocument(format!("invalid plugin bus: {error}")))
        })
        .collect::<JResult<Vec<_>>>()?;
    let descriptor_parameters = v
        .array("descriptor_parameters")?
        .iter()
        .map(|parameter| {
            PluginParameter::new(parameter.string("id")?.to_owned(), parameter.f32("value")?)
                .map_err(|error| {
                    ProjectError::InvalidDocument(format!(
                        "invalid plugin descriptor parameter: {error}"
                    ))
                })
        })
        .collect::<JResult<Vec<_>>>()?;
    let parameters = v
        .array("parameters")?
        .iter()
        .map(|parameter| {
            PluginParameter::new(parameter.string("id")?.to_owned(), parameter.f32("value")?)
                .map_err(|error| {
                    ProjectError::InvalidDocument(format!("invalid plugin parameter: {error}"))
                })
        })
        .collect::<JResult<Vec<_>>>()?;
    let descriptor = PluginDescriptor::new(
        identity,
        PluginArchitecture::parse(v.string("architecture")?.to_owned()),
        buses,
        descriptor_parameters,
        v.usize("latency")?,
    )
    .map_err(|error| ProjectError::InvalidDocument(format!("invalid plugin: {error}")))?;
    let opaque_hex = v.string("opaque_hex")?;
    let opaque_data = decode_hex(opaque_hex)?;
    let state = PluginState::new(opaque_data, parameters)
        .map_err(|error| ProjectError::InvalidDocument(format!("invalid plugin state: {error}")))?;
    Ok(PluginSnapshot::new(
        descriptor,
        PluginAvailability::from_tag(v.string("availability")?).map_err(|error| {
            ProjectError::InvalidDocument(format!("invalid plugin availability: {error}"))
        })?,
        state,
    )
    .map_err(|error| ProjectError::InvalidDocument(format!("invalid plugin snapshot: {error}")))?)
}

fn decode_hex(value: &str) -> JResult<Vec<u8>> {
    if value.len() % 2 != 0 {
        return Err(ProjectError::InvalidDocument(
            "invalid plugin opaque hex".into(),
        ));
    }
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let text = std::str::from_utf8(pair)
                .map_err(|_| ProjectError::InvalidDocument("invalid plugin opaque hex".into()))?;
            u8::from_str_radix(text, 16)
                .map_err(|_| ProjectError::InvalidDocument("invalid plugin opaque hex".into()))
        })
        .collect()
}
struct JsonParser<'a> {
    s: &'a [u8],
    i: usize,
}
impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            s: s.as_bytes(),
            i: 0,
        }
    }
    fn parse(mut self) -> JResult<Json> {
        let v = self.value()?;
        self.ws();
        if self.i != self.s.len() {
            return Err(ProjectError::InvalidDocument("trailing JSON".into()));
        }
        Ok(v)
    }
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(|b| b.is_ascii_whitespace()) {
            self.i += 1
        }
    }
    fn value(&mut self) -> JResult<Json> {
        self.ws();
        match self.s.get(self.i) {
            Some(b'{') => self.object(),
            Some(b'[') => self.array_value(),
            Some(b'"') => self.string().map(Json::String),
            Some(b'-' | b'0'..=b'9') => self.number().map(Json::Number),
            Some(b't') => {
                self.word(b"true")?;
                Ok(Json::Bool(()))
            }
            Some(b'f') => {
                self.word(b"false")?;
                Ok(Json::Bool(()))
            }
            Some(b'n') => {
                self.word(b"null")?;
                Ok(Json::Null)
            }
            _ => Err(ProjectError::InvalidDocument("invalid JSON".into())),
        }
    }
    fn word(&mut self, w: &[u8]) -> JResult<()> {
        if self.s.get(self.i..self.i + w.len()) == Some(w) {
            self.i += w.len();
            Ok(())
        } else {
            Err(ProjectError::InvalidDocument("invalid JSON".into()))
        }
    }
    fn object(&mut self) -> JResult<Json> {
        self.i += 1;
        let mut v = Vec::new();
        self.ws();
        if self.s.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Ok(Json::Object(v));
        }
        loop {
            self.ws();
            let k = self.string()?;
            self.ws();
            if self.s.get(self.i) != Some(&b':') {
                return Err(ProjectError::InvalidDocument("invalid object".into()));
            }
            self.i += 1;
            v.push((k, self.value()?));
            self.ws();
            match self.s.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Json::Object(v));
                }
                _ => return Err(ProjectError::InvalidDocument("invalid object".into())),
            }
        }
    }
    fn array_value(&mut self) -> JResult<Json> {
        self.i += 1;
        let mut v = Vec::new();
        self.ws();
        if self.s.get(self.i) == Some(&b']') {
            self.i += 1;
            return Ok(Json::Array(v));
        }
        loop {
            v.push(self.value()?);
            self.ws();
            match self.s.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    return Ok(Json::Array(v));
                }
                _ => return Err(ProjectError::InvalidDocument("invalid array".into())),
            }
        }
    }
    fn string(&mut self) -> JResult<String> {
        self.i += 1;
        let mut out = String::new();
        while let Some(&b) = self.s.get(self.i) {
            self.i += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = *self
                        .s
                        .get(self.i)
                        .ok_or_else(|| ProjectError::InvalidDocument("invalid string".into()))?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.hex4()?;
                            let code = if (0xd800..=0xdbff).contains(&code) {
                                if self.s.get(self.i..self.i + 2) != Some(b"\\u") {
                                    return Err(ProjectError::InvalidDocument(
                                        "invalid unicode escape".into(),
                                    ));
                                }
                                self.i += 2;
                                let low = self.hex4()?;
                                if !(0xdc00..=0xdfff).contains(&low) {
                                    return Err(ProjectError::InvalidDocument(
                                        "invalid unicode escape".into(),
                                    ));
                                }
                                0x1_0000 + ((code - 0xd800) << 10) + (low - 0xdc00)
                            } else if (0xdc00..=0xdfff).contains(&code) {
                                return Err(ProjectError::InvalidDocument(
                                    "invalid unicode escape".into(),
                                ));
                            } else {
                                code
                            };
                            let Some(character) = char::from_u32(code) else {
                                return Err(ProjectError::InvalidDocument(
                                    "invalid unicode escape".into(),
                                ));
                            };
                            out.push(character);
                        }
                        _ => {
                            return Err(ProjectError::InvalidDocument("unsupported escape".into()))
                        }
                    }
                }
                b if b < 0x20 => {
                    return Err(ProjectError::InvalidDocument("invalid string".into()))
                }
                0x20..=0x7f => out.push(b as char),
                0xc2..=0xdf | 0xe0..=0xef | 0xf0..=0xf4 => {
                    let start = self.i - 1;
                    let width = if b <= 0xdf {
                        2
                    } else if b <= 0xef {
                        3
                    } else {
                        4
                    };
                    let end = start + width;
                    let bytes = self.s.get(start..end).ok_or_else(|| {
                        ProjectError::InvalidDocument("invalid utf-8 string".into())
                    })?;
                    let text = std::str::from_utf8(bytes).map_err(|_| {
                        ProjectError::InvalidDocument("invalid utf-8 string".into())
                    })?;
                    let character = text.chars().next().ok_or_else(|| {
                        ProjectError::InvalidDocument("invalid utf-8 string".into())
                    })?;
                    out.push(character);
                    self.i = end;
                }
                _ => return Err(ProjectError::InvalidDocument("invalid utf-8 string".into())),
            }
        }
        Err(ProjectError::InvalidDocument("unterminated string".into()))
    }
    fn hex4(&mut self) -> JResult<u32> {
        let start = self.i;
        let end = start + 4;
        let digits = self
            .s
            .get(start..end)
            .ok_or_else(|| ProjectError::InvalidDocument("invalid unicode escape".into()))?;
        self.i = end;
        let mut value = 0;
        for &digit in digits {
            value = value * 16
                + match digit {
                    b'0'..=b'9' => u32::from(digit - b'0'),
                    b'a'..=b'f' => u32::from(digit - b'a' + 10),
                    b'A'..=b'F' => u32::from(digit - b'A' + 10),
                    _ => {
                        return Err(ProjectError::InvalidDocument(
                            "invalid unicode escape".into(),
                        ))
                    }
                };
        }
        Ok(value)
    }
    fn number(&mut self) -> JResult<String> {
        let start = self.i;
        while self
            .s
            .get(self.i)
            .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E'))
        {
            self.i += 1
        }
        let n = String::from_utf8(self.s[start..self.i].to_vec()).unwrap();
        if n.parse::<f64>().is_err() {
            return Err(ProjectError::InvalidDocument("invalid number".into()));
        }
        Ok(n)
    }
}
