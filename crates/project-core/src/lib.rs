use audio_core::PcmBuffer;
use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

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
        let mut tmp = PathBuf::from(path);
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        tmp.set_extension(format!("tmp-{}-{}", std::process::id(), suffix));
        fs::write(&tmp, self.to_json())?;
        if path.exists() {
            fs::remove_file(path)?;
        }
        if let Err(error) = fs::rename(&tmp, path) {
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
        let tracks = self.tracks.iter().map(|t| { let clips = t.clips.iter().map(|c| format!(r#"{{"id":"{}","source_start":{},"timeline_start":{},"length":{},"gain":{},"channel_mapping":"mono_to_mono"}}"#, esc(&c.id), c.source_start_frame, c.timeline_start_frame, c.frame_length, c.gain)).collect::<Vec<_>>().join(","); format!(r#"{{"id":"{}","source_reference":"{}","clips":[{}]}}"#, esc(&t.id), esc(&t.source_reference), clips) }).collect::<Vec<_>>().join(",");
        format!(
            r#"{{"version":{},"sample_rate":{},"tracks":[{}]}}"#,
            self.version, self.sample_rate, tracks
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
        Project::new(sample_rate, tracks)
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
            Clip::new(
                c.string("id")?.to_owned(),
                c.usize("source_start")?,
                c.usize("timeline_start")?,
                c.usize("length")?,
                c.f32("gain")?,
                ChannelMapping::MonoToMono,
            )
        })
        .collect::<JResult<Vec<_>>>()?;
    Ok(Track::new(id, clips, source))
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
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        _ => {
                            return Err(ProjectError::InvalidDocument("unsupported escape".into()))
                        }
                    }
                }
                b if b < 0x20 => {
                    return Err(ProjectError::InvalidDocument("invalid string".into()))
                }
                b => out.push(b as char),
            }
        }
        Err(ProjectError::InvalidDocument("unterminated string".into()))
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
