use audio_core::PcmBuffer;
use std::{fmt, fs, io, path::Path};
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
            let si = self.source_start_frame + i;
            let oi = out_start + self.timeline_start_frame + i;
            if si >= source.frames() || oi >= out.len() {
                continue;
            }
            out[oi] += source.samples()[si] * self.gain;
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
        if sample_rate == 0 {
            return Err(ProjectError::InvalidDocument("invalid sample rate".into()));
        }
        Ok(Self {
            version: 1,
            sample_rate,
            tracks,
        })
    }
    pub fn save(&self, path: &Path) -> Result<(), ProjectError> {
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, self.to_json())?;
        fs::rename(tmp, path)?;
        Ok(())
    }
    pub fn load(path: &Path) -> Result<Self, ProjectError> {
        let text = fs::read_to_string(path)?;
        Self::from_json(&text)
    }
    fn to_json(&self) -> String {
        let tracks=self.tracks.iter().map(|t|{let clips=t.clips.iter().map(|c|format!(r#"{{"id":"{}","source_start":{},"timeline_start":{},"length":{},"gain":{}}}"#,c.id,c.source_start_frame,c.timeline_start_frame,c.frame_length,c.gain)).collect::<Vec<_>>().join(",");format!(r#"{{"id":"{}","source":"{}","clips":[{}]}}"#,t.id,t.source_reference,clips)}).collect::<Vec<_>>().join(",");
        format!(
            r#"{{"version":1,"sample_rate":{},"tracks":[{}]}}"#,
            self.sample_rate, tracks
        )
    }
    fn from_json(s: &str) -> Result<Self, ProjectError> {
        fn val<'a>(s: &'a str, k: &str) -> Option<&'a str> {
            let p = s.find(&format!("\"{k}\":"))?;
            let x = &s[p + k.len() + 3..];
            Some(x.split([',', '}']).next()?.trim_matches('"'))
        }
        let sr = val(s, "sample_rate")
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| ProjectError::InvalidDocument("missing sample_rate".into()))?;
        let clip_section = s
            .split("\"clips\":[{\"id\":\"")
            .nth(1)
            .ok_or_else(|| ProjectError::InvalidDocument("missing clip".into()))?;
        let id = clip_section
            .split("\"")
            .next()
            .ok_or_else(|| ProjectError::InvalidDocument("missing id".into()))?;
        let source = val(s, "source")
            .ok_or_else(|| ProjectError::InvalidDocument("missing source".into()))?;
        let ss = val(s, "source_start")
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| ProjectError::InvalidDocument("missing clip".into()))?;
        let ts = val(s, "timeline_start")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let len = val(s, "length")
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| ProjectError::InvalidDocument("missing length".into()))?;
        let gain = val(s, "gain")
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| ProjectError::InvalidDocument("missing gain".into()))?;
        Project::new(
            sr,
            vec![Track::new(
                "track",
                vec![Clip::new(
                    id,
                    ss,
                    ts,
                    len,
                    gain,
                    ChannelMapping::MonoToMono,
                )?],
                source,
            )],
        )
    }
}
