//! Pure, deterministic mixer graph evaluation.
//!
//! The graph uses explicit audible and sidechain route edges. Automation is
//! evaluated at each rendered frame. Linear lanes interpolate between their
//! surrounding frame points, while step lanes hold the latest point.
//!
//! Latency is metadata only. The renderer reports intrinsic and path latency,
//! but `LatencyCompensation::NotImplemented` stays explicit and no delay is
//! inserted into rendered audio.

use crate::{AudioError, PcmBuffer};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    error::Error,
    fmt,
};

macro_rules! id_type {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(u32);

        impl $name {
            pub const fn index(self) -> u32 {
                self.0
            }
        }
    };
}

id_type!(TrackId);
id_type!(BusId);
id_type!(ReturnId);
id_type!(MasterId);
id_type!(SendId);
id_type!(RouteId);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NodeRef {
    Track(TrackId),
    Bus(BusId),
    Return(ReturnId),
    Master(MasterId),
}

impl From<TrackId> for NodeRef {
    fn from(value: TrackId) -> Self {
        Self::Track(value)
    }
}

impl From<BusId> for NodeRef {
    fn from(value: BusId) -> Self {
        Self::Bus(value)
    }
}

impl From<ReturnId> for NodeRef {
    fn from(value: ReturnId) -> Self {
        Self::Return(value)
    }
}

impl From<MasterId> for NodeRef {
    fn from(value: MasterId) -> Self {
        Self::Master(value)
    }
}

impl fmt::Display for NodeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Track(id) => write!(f, "track-{}", id.index()),
            Self::Bus(id) => write!(f, "bus-{}", id.index()),
            Self::Return(id) => write!(f, "return-{}", id.index()),
            Self::Master(id) => write!(f, "master-{}", id.index()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum MixerError {
    InvalidSampleRate,
    ZeroChannels,
    InvalidName,
    InvalidAutomation(String),
    InvalidChannelMap {
        source_channels: u16,
        destination_channels: u16,
        coefficients: usize,
    },
    NonFiniteValue(String),
    NonFiniteInput {
        track: TrackId,
    },
    PanUnsupportedChannels {
        channels: u16,
    },
    RenderBufferSizeOverflow {
        frames: usize,
        channels: u16,
    },
    FramePositionOverflow {
        start_frame: u64,
        offset: u64,
    },
    UnknownNode(NodeRef),
    UnknownTrack(TrackId),
    UnknownSend(SendId),
    InvalidCompressor(String),
    CycleDetected {
        nodes: Vec<NodeRef>,
    },
    MissingTrackInput(TrackId),
    DuplicateTrackInput(TrackId),
    InputSampleRateMismatch {
        track: TrackId,
        expected: u32,
        actual: u32,
    },
    InputChannelMismatch {
        track: TrackId,
        expected: u16,
        actual: u16,
    },
    InputFrameCount {
        track: TrackId,
        requested: usize,
        available: usize,
    },
    OutputLengthMismatch {
        expected: usize,
        actual: usize,
    },
}

impl fmt::Display for MixerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSampleRate => write!(f, "mixer sample rate must be nonzero"),
            Self::ZeroChannels => write!(f, "mixer channel count must be nonzero"),
            Self::InvalidName => write!(f, "mixer node name must not be empty"),
            Self::InvalidAutomation(message) => write!(f, "invalid automation lane: {message}"),
            Self::InvalidChannelMap {
                source_channels,
                destination_channels,
                coefficients,
            } => write!(
                f,
                "invalid channel map from {source_channels} to {destination_channels} channels with {coefficients} coefficients"
            ),
            Self::NonFiniteValue(name) => write!(f, "mixer value for {name} must be finite"),
            Self::NonFiniteInput { track } => {
                write!(f, "track {} input contains a non-finite sample", track.index())
            }
            Self::PanUnsupportedChannels { channels } => {
                write!(f, "pan is only supported for stereo strips, not {channels} channels")
            }
            Self::RenderBufferSizeOverflow { frames, channels } => write!(
                f,
                "render buffer size overflows for {frames} frames and {channels} channels"
            ),
            Self::FramePositionOverflow {
                start_frame,
                offset,
            } => write!(
                f,
                "render frame position overflows at start {start_frame} plus offset {offset}"
            ),
            Self::UnknownNode(node) => write!(f, "unknown mixer node {node}"),
            Self::UnknownTrack(id) => write!(f, "unknown track {}", id.index()),
            Self::UnknownSend(id) => write!(f, "unknown send {}", id.index()),
            Self::InvalidCompressor(message) => write!(f, "invalid compressor: {message}"),
            Self::CycleDetected { nodes } => write!(f, "mixer route cycle detected through {nodes:?}"),
            Self::MissingTrackInput(id) => write!(f, "missing input for track {}", id.index()),
            Self::DuplicateTrackInput(id) => write!(f, "duplicate input for track {}", id.index()),
            Self::InputSampleRateMismatch {
                track,
                expected,
                actual,
            } => write!(
                f,
                "track {} input sample rate {actual} does not match graph sample rate {expected}",
                track.index()
            ),
            Self::InputChannelMismatch {
                track,
                expected,
                actual,
            } => write!(
                f,
                "track {} input has {actual} channels, expected {expected}",
                track.index()
            ),
            Self::InputFrameCount {
                track,
                requested,
                available,
            } => write!(
                f,
                "track {} input has {available} frames, but {requested} were requested",
                track.index()
            ),
            Self::OutputLengthMismatch { expected, actual } => write!(
                f,
                "mixer output needs {expected} samples, received {actual}"
            ),
        }
    }
}

impl Error for MixerError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutomationInterpolation {
    Step,
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutomationPoint {
    frame: u64,
    value: f32,
}

impl AutomationPoint {
    pub fn new(frame: u64, value: f32) -> Self {
        Self { frame, value }
    }

    pub fn frame(self) -> u64 {
        self.frame
    }

    pub fn value(self) -> f32 {
        self.value
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AutomationLane {
    interpolation: AutomationInterpolation,
    points: Vec<AutomationPoint>,
}

impl AutomationLane {
    pub fn new(
        interpolation: AutomationInterpolation,
        mut points: Vec<AutomationPoint>,
    ) -> Result<Self, MixerError> {
        for point in &points {
            if !point.value.is_finite() {
                return Err(MixerError::InvalidAutomation(
                    "point values must be finite".into(),
                ));
            }
        }
        points.sort_by_key(|point| point.frame);
        if points
            .windows(2)
            .any(|window| window[0].frame == window[1].frame)
        {
            return Err(MixerError::InvalidAutomation(
                "point frames must be unique".into(),
            ));
        }
        Ok(Self {
            interpolation,
            points,
        })
    }

    pub fn linear(points: Vec<AutomationPoint>) -> Result<Self, MixerError> {
        Self::new(AutomationInterpolation::Linear, points)
    }

    pub fn step(points: Vec<AutomationPoint>) -> Result<Self, MixerError> {
        Self::new(AutomationInterpolation::Step, points)
    }

    pub fn interpolation(&self) -> AutomationInterpolation {
        self.interpolation
    }

    pub fn points(&self) -> &[AutomationPoint] {
        &self.points
    }

    pub fn value_at(&self, frame: u64) -> f32 {
        let Some(first) = self.points.first().copied() else {
            return 0.0;
        };
        if frame <= first.frame {
            return first.value;
        }
        let Some(last) = self.points.last().copied() else {
            return 0.0;
        };
        if frame >= last.frame {
            return last.value;
        }
        let right_index = self.points.partition_point(|point| point.frame <= frame);
        let left = self.points[right_index - 1];
        let right = self.points[right_index];
        match self.interpolation {
            AutomationInterpolation::Step => left.value,
            AutomationInterpolation::Linear => {
                let position = (frame - left.frame) as f32 / (right.frame - left.frame) as f32;
                left.value + (right.value - left.value) * position
            }
        }
    }

    pub fn with_point(mut self, point: AutomationPoint) -> Result<Self, MixerError> {
        if !point.value.is_finite() {
            return Err(MixerError::InvalidAutomation(
                "point values must be finite".into(),
            ));
        }
        match self
            .points
            .binary_search_by_key(&point.frame, |item| item.frame)
        {
            Ok(index) => self.points[index] = point,
            Err(index) => self.points.insert(index, point),
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChannelMap {
    source_channels: u16,
    destination_channels: u16,
    coefficients: Vec<f32>,
}

impl ChannelMap {
    pub fn new(
        source_channels: u16,
        destination_channels: u16,
        coefficients: Vec<f32>,
    ) -> Result<Self, MixerError> {
        if source_channels == 0 || destination_channels == 0 {
            return Err(MixerError::InvalidChannelMap {
                source_channels,
                destination_channels,
                coefficients: coefficients.len(),
            });
        }
        let expected = usize::from(source_channels) * usize::from(destination_channels);
        if coefficients.len() != expected || coefficients.iter().any(|value| !value.is_finite()) {
            return Err(MixerError::InvalidChannelMap {
                source_channels,
                destination_channels,
                coefficients: coefficients.len(),
            });
        }
        Ok(Self {
            source_channels,
            destination_channels,
            coefficients,
        })
    }

    pub fn identity(channels: u16) -> Result<Self, MixerError> {
        let mut coefficients = vec![0.0; usize::from(channels) * usize::from(channels)];
        for channel in 0..usize::from(channels) {
            coefficients[channel * usize::from(channels) + channel] = 1.0;
        }
        Self::new(channels, channels, coefficients)
    }

    pub fn mono_to_stereo() -> Self {
        Self::new(1, 2, vec![1.0, 1.0]).expect("fixed mono-to-stereo map is valid")
    }

    pub fn stereo_to_mono() -> Self {
        Self::new(2, 1, vec![0.5, 0.5]).expect("fixed stereo-to-mono map is valid")
    }

    pub fn source_channels(&self) -> u16 {
        self.source_channels
    }

    pub fn destination_channels(&self) -> u16 {
        self.destination_channels
    }

    pub fn coefficients(&self) -> &[f32] {
        &self.coefficients
    }

    fn add_frame(&self, source: &[f32], destination: &mut [f32], gain: f32) {
        for (destination_channel, output) in destination.iter_mut().enumerate() {
            let row_start = destination_channel * usize::from(self.source_channels);
            let mapped = self.coefficients
                [row_start..row_start + usize::from(self.source_channels)]
                .iter()
                .zip(source.iter())
                .map(|(coefficient, sample)| coefficient * sample)
                .sum::<f32>();
            *output += mapped * gain;
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChannelStrip {
    gain_db: f32,
    pan: f32,
    mute: bool,
    solo: bool,
    gain_automation: Option<AutomationLane>,
    pan_automation: Option<AutomationLane>,
    mute_automation: Option<AutomationLane>,
    solo_automation: Option<AutomationLane>,
}

impl Default for ChannelStrip {
    fn default() -> Self {
        Self {
            gain_db: 0.0,
            pan: 0.0,
            mute: false,
            solo: false,
            gain_automation: None,
            pan_automation: None,
            mute_automation: None,
            solo_automation: None,
        }
    }
}

impl ChannelStrip {
    pub fn gain_db(&self) -> f32 {
        self.gain_db
    }

    pub fn pan(&self) -> f32 {
        self.pan
    }

    pub fn mute(&self) -> bool {
        self.mute
    }

    pub fn solo(&self) -> bool {
        self.solo
    }

    pub fn gain_automation(&self) -> Option<&AutomationLane> {
        self.gain_automation.as_ref()
    }

    pub fn pan_automation(&self) -> Option<&AutomationLane> {
        self.pan_automation.as_ref()
    }

    pub fn set_gain_db(&mut self, value: f32) -> Result<(), MixerError> {
        ensure_finite("gain", value)?;
        self.gain_db = value;
        Ok(())
    }

    pub fn set_pan(&mut self, value: f32) -> Result<(), MixerError> {
        ensure_finite("pan", value)?;
        if !(-1.0..=1.0).contains(&value) {
            return Err(MixerError::InvalidAutomation(
                "pan must be between -1 and 1".into(),
            ));
        }
        self.pan = value;
        Ok(())
    }

    pub fn set_mute(&mut self, value: bool) {
        self.mute = value;
    }

    pub fn set_solo(&mut self, value: bool) {
        self.solo = value;
    }

    fn set_automation(&mut self, parameter: Parameter, lane: Option<AutomationLane>) {
        match parameter {
            Parameter::GainDb => self.gain_automation = lane,
            Parameter::Pan => self.pan_automation = lane,
            Parameter::Mute => self.mute_automation = lane,
            Parameter::Solo => self.solo_automation = lane,
        }
    }

    fn values_at(&self, frame: u64) -> StripValues {
        let gain_db = self
            .gain_automation
            .as_ref()
            .map(|lane| lane.value_at(frame))
            .unwrap_or(self.gain_db);
        let pan = self
            .pan_automation
            .as_ref()
            .map(|lane| lane.value_at(frame))
            .unwrap_or(self.pan);
        let mute = self
            .mute_automation
            .as_ref()
            .map(|lane| lane.value_at(frame) >= 0.5)
            .unwrap_or(self.mute);
        let solo = self
            .solo_automation
            .as_ref()
            .map(|lane| lane.value_at(frame) >= 0.5)
            .unwrap_or(self.solo);
        StripValues {
            gain_db,
            pan: pan.clamp(-1.0, 1.0),
            mute,
            solo,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct StripValues {
    gain_db: f32,
    pan: f32,
    mute: bool,
    solo: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompressorSettings {
    threshold: f32,
    ratio: f32,
    makeup_gain: f32,
}

impl CompressorSettings {
    pub fn new(threshold: f32, ratio: f32, makeup_gain: f32) -> Result<Self, MixerError> {
        ensure_finite("compressor threshold", threshold)?;
        ensure_finite("compressor ratio", ratio)?;
        ensure_finite("compressor makeup gain", makeup_gain)?;
        if !(0.0..=1.0).contains(&threshold) {
            return Err(MixerError::InvalidCompressor(
                "threshold must be between 0 and 1".into(),
            ));
        }
        if ratio < 1.0 {
            return Err(MixerError::InvalidCompressor(
                "ratio must be at least 1".into(),
            ));
        }
        if makeup_gain < 0.0 {
            return Err(MixerError::InvalidCompressor(
                "makeup gain must be nonnegative".into(),
            ));
        }
        Ok(Self {
            threshold,
            ratio,
            makeup_gain,
        })
    }

    pub fn threshold(&self) -> f32 {
        self.threshold
    }

    pub fn ratio(&self) -> f32 {
        self.ratio
    }

    pub fn makeup_gain(&self) -> f32 {
        self.makeup_gain
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    id: TrackId,
    name: String,
    channels: u16,
    strip: ChannelStrip,
    compressor: Option<CompressorSettings>,
    latency_frames: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bus {
    id: BusId,
    name: String,
    channels: u16,
    strip: ChannelStrip,
    compressor: Option<CompressorSettings>,
    latency_frames: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Return {
    id: ReturnId,
    name: String,
    channels: u16,
    strip: ChannelStrip,
    compressor: Option<CompressorSettings>,
    latency_frames: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Master {
    id: MasterId,
    name: String,
    channels: u16,
    strip: ChannelStrip,
    compressor: Option<CompressorSettings>,
    latency_frames: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GraphNode {
    Track(Track),
    Bus(Bus),
    Return(Return),
    Master(Master),
}

impl GraphNode {
    pub fn id(&self) -> NodeRef {
        match self {
            Self::Track(node) => node.id.into(),
            Self::Bus(node) => node.id.into(),
            Self::Return(node) => node.id.into(),
            Self::Master(node) => node.id.into(),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Track(node) => &node.name,
            Self::Bus(node) => &node.name,
            Self::Return(node) => &node.name,
            Self::Master(node) => &node.name,
        }
    }

    pub fn channels(&self) -> u16 {
        match self {
            Self::Track(node) => node.channels,
            Self::Bus(node) => node.channels,
            Self::Return(node) => node.channels,
            Self::Master(node) => node.channels,
        }
    }

    pub fn strip(&self) -> &ChannelStrip {
        match self {
            Self::Track(node) => &node.strip,
            Self::Bus(node) => &node.strip,
            Self::Return(node) => &node.strip,
            Self::Master(node) => &node.strip,
        }
    }

    pub fn latency_frames(&self) -> usize {
        match self {
            Self::Track(node) => node.latency_frames,
            Self::Bus(node) => node.latency_frames,
            Self::Return(node) => node.latency_frames,
            Self::Master(node) => node.latency_frames,
        }
    }
}

macro_rules! node_accessors {
    ($name:ident, $id:ident) => {
        impl $name {
            pub fn id(&self) -> $id {
                self.id
            }

            pub fn name(&self) -> &str {
                &self.name
            }

            pub fn channels(&self) -> u16 {
                self.channels
            }

            pub fn strip(&self) -> &ChannelStrip {
                &self.strip
            }

            pub fn latency_frames(&self) -> usize {
                self.latency_frames
            }
        }
    };
}

node_accessors!(Track, TrackId);
node_accessors!(Bus, BusId);
node_accessors!(Return, ReturnId);
node_accessors!(Master, MasterId);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteKind {
    Audible,
    Sidechain,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RouteEdge {
    id: RouteId,
    source: NodeRef,
    destination: NodeRef,
    map: ChannelMap,
    kind: RouteKind,
    gain_db: f32,
}

impl RouteEdge {
    pub fn id(&self) -> RouteId {
        self.id
    }

    pub fn source(&self) -> NodeRef {
        self.source
    }

    pub fn destination(&self) -> NodeRef {
        self.destination
    }

    pub fn map(&self) -> &ChannelMap {
        &self.map
    }

    pub fn kind(&self) -> RouteKind {
        self.kind
    }

    pub fn gain_db(&self) -> f32 {
        self.gain_db
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Send {
    id: SendId,
    source: NodeRef,
    destination: ReturnId,
    map: ChannelMap,
    level_db: f32,
    route_id: RouteId,
}

impl Send {
    pub fn id(&self) -> SendId {
        self.id
    }

    pub fn source(&self) -> NodeRef {
        self.source
    }

    pub fn destination(&self) -> ReturnId {
        self.destination
    }

    pub fn level_db(&self) -> f32 {
        self.level_db
    }

    pub fn route_id(&self) -> RouteId {
        self.route_id
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parameter {
    GainDb,
    Pan,
    Mute,
    Solo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatencyCompensation {
    NotImplemented,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatencyMetadata {
    reported_frames: usize,
    compensation: LatencyCompensation,
}

impl LatencyMetadata {
    pub fn reported_frames(self) -> usize {
        self.reported_frames
    }

    pub fn compensation(self) -> LatencyCompensation {
        self.compensation
    }

    pub fn compensation_is_implemented(self) -> bool {
        match self.compensation {
            LatencyCompensation::NotImplemented => false,
        }
    }
}

#[derive(Debug)]
pub struct TrackInput<'a> {
    track: TrackId,
    buffer: &'a PcmBuffer,
}

impl<'a> TrackInput<'a> {
    pub fn new(track: TrackId, buffer: &'a PcmBuffer) -> Self {
        Self { track, buffer }
    }

    pub fn track(&self) -> TrackId {
        self.track
    }

    pub fn buffer(&self) -> &'a PcmBuffer {
        self.buffer
    }
}

#[derive(Debug, Clone)]
struct NodeState {
    node: GraphNode,
}

impl NodeState {
    fn strip(&self) -> &ChannelStrip {
        self.node.strip()
    }

    fn strip_mut(&mut self) -> &mut ChannelStrip {
        match &mut self.node {
            GraphNode::Track(node) => &mut node.strip,
            GraphNode::Bus(node) => &mut node.strip,
            GraphNode::Return(node) => &mut node.strip,
            GraphNode::Master(node) => &mut node.strip,
        }
    }

    fn compressor(&self) -> Option<&CompressorSettings> {
        match &self.node {
            GraphNode::Track(node) => node.compressor.as_ref(),
            GraphNode::Bus(node) => node.compressor.as_ref(),
            GraphNode::Return(node) => node.compressor.as_ref(),
            GraphNode::Master(node) => node.compressor.as_ref(),
        }
    }

    fn set_compressor(&mut self, compressor: CompressorSettings) {
        match &mut self.node {
            GraphNode::Track(node) => node.compressor = Some(compressor),
            GraphNode::Bus(node) => node.compressor = Some(compressor),
            GraphNode::Return(node) => node.compressor = Some(compressor),
            GraphNode::Master(node) => node.compressor = Some(compressor),
        }
    }

    fn set_latency(&mut self, frames: usize) {
        match &mut self.node {
            GraphNode::Track(node) => node.latency_frames = frames,
            GraphNode::Bus(node) => node.latency_frames = frames,
            GraphNode::Return(node) => node.latency_frames = frames,
            GraphNode::Master(node) => node.latency_frames = frames,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MixerGraph {
    sample_rate: u32,
    master: MasterId,
    nodes: BTreeMap<NodeRef, NodeState>,
    routes: Vec<RouteEdge>,
    sends: BTreeMap<SendId, Send>,
    next_track: u32,
    next_bus: u32,
    next_return: u32,
    next_send: u32,
    next_route: u32,
}

impl MixerGraph {
    pub fn new(sample_rate: u32, master_channels: u16) -> Result<Self, MixerError> {
        if sample_rate == 0 {
            return Err(MixerError::InvalidSampleRate);
        }
        if master_channels == 0 {
            return Err(MixerError::ZeroChannels);
        }
        let master = MasterId(0);
        let master_node = Master {
            id: master,
            name: "Master".into(),
            channels: master_channels,
            strip: ChannelStrip::default(),
            compressor: None,
            latency_frames: 0,
        };
        let mut nodes = BTreeMap::new();
        nodes.insert(
            NodeRef::Master(master),
            NodeState {
                node: GraphNode::Master(master_node),
            },
        );
        Ok(Self {
            sample_rate,
            master,
            nodes,
            routes: Vec::new(),
            sends: BTreeMap::new(),
            next_track: 0,
            next_bus: 0,
            next_return: 0,
            next_send: 0,
            next_route: 0,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn master(&self) -> MasterId {
        self.master
    }

    pub fn add_track(
        &mut self,
        name: impl Into<String>,
        channels: u16,
    ) -> Result<TrackId, MixerError> {
        let name = valid_name(name.into())?;
        validate_channels(channels)?;
        let id = TrackId(self.next_track);
        self.next_track = self.next_track.saturating_add(1);
        let track = Track {
            id,
            name,
            channels,
            strip: ChannelStrip::default(),
            compressor: None,
            latency_frames: 0,
        };
        self.nodes.insert(
            NodeRef::Track(id),
            NodeState {
                node: GraphNode::Track(track),
            },
        );
        Ok(id)
    }

    pub fn add_bus(&mut self, name: impl Into<String>, channels: u16) -> Result<BusId, MixerError> {
        let name = valid_name(name.into())?;
        validate_channels(channels)?;
        let id = BusId(self.next_bus);
        self.next_bus = self.next_bus.saturating_add(1);
        let bus = Bus {
            id,
            name,
            channels,
            strip: ChannelStrip::default(),
            compressor: None,
            latency_frames: 0,
        };
        self.nodes.insert(
            NodeRef::Bus(id),
            NodeState {
                node: GraphNode::Bus(bus),
            },
        );
        Ok(id)
    }

    pub fn add_return(
        &mut self,
        name: impl Into<String>,
        channels: u16,
    ) -> Result<ReturnId, MixerError> {
        let name = valid_name(name.into())?;
        validate_channels(channels)?;
        let id = ReturnId(self.next_return);
        self.next_return = self.next_return.saturating_add(1);
        let return_node = Return {
            id,
            name,
            channels,
            strip: ChannelStrip::default(),
            compressor: None,
            latency_frames: 0,
        };
        self.nodes.insert(
            NodeRef::Return(id),
            NodeState {
                node: GraphNode::Return(return_node),
            },
        );
        Ok(id)
    }

    pub fn node(&self, node: impl Into<NodeRef>) -> Result<&GraphNode, MixerError> {
        let node = node.into();
        self.nodes
            .get(&node)
            .map(|state| &state.node)
            .ok_or(MixerError::UnknownNode(node))
    }

    pub fn routes(&self) -> &[RouteEdge] {
        &self.routes
    }

    pub fn sends(&self) -> impl Iterator<Item = &Send> {
        self.sends.values()
    }

    pub fn connect(
        &mut self,
        source: impl Into<NodeRef>,
        destination: impl Into<NodeRef>,
        map: ChannelMap,
    ) -> Result<RouteId, MixerError> {
        self.connect_with_kind(source, destination, map, RouteKind::Audible, 0.0)
    }

    pub fn connect_sidechain(
        &mut self,
        source: impl Into<NodeRef>,
        destination: impl Into<NodeRef>,
        map: ChannelMap,
    ) -> Result<RouteId, MixerError> {
        self.connect_with_kind(source, destination, map, RouteKind::Sidechain, 0.0)
    }

    pub fn add_send(
        &mut self,
        source: impl Into<NodeRef>,
        destination: ReturnId,
        map: ChannelMap,
        level_db: f32,
    ) -> Result<SendId, MixerError> {
        ensure_finite("send level", level_db)?;
        let source = source.into();
        let route_id = self.connect_with_kind(
            source,
            NodeRef::Return(destination),
            map.clone(),
            RouteKind::Audible,
            level_db,
        )?;
        let id = SendId(self.next_send);
        self.next_send = self.next_send.saturating_add(1);
        self.sends.insert(
            id,
            Send {
                id,
                source,
                destination,
                map,
                level_db,
                route_id,
            },
        );
        Ok(id)
    }

    pub fn set_send_level(&mut self, send: SendId, level_db: f32) -> Result<(), MixerError> {
        ensure_finite("send level", level_db)?;
        let send_data = self
            .sends
            .get_mut(&send)
            .ok_or(MixerError::UnknownSend(send))?;
        send_data.level_db = level_db;
        let route = self
            .routes
            .iter_mut()
            .find(|route| route.id == send_data.route_id)
            .ok_or(MixerError::UnknownSend(send))?;
        route.gain_db = level_db;
        Ok(())
    }

    pub fn set_gain_db(
        &mut self,
        node: impl Into<NodeRef>,
        gain_db: f32,
    ) -> Result<(), MixerError> {
        let state = self.node_mut(node)?;
        state.strip_mut().set_gain_db(gain_db)
    }

    pub fn set_pan(&mut self, node: impl Into<NodeRef>, pan: f32) -> Result<(), MixerError> {
        let node = node.into();
        let channels = self.node(node)?.channels();
        if channels != 2 {
            return Err(MixerError::PanUnsupportedChannels { channels });
        }
        self.node_mut(node)?.strip_mut().set_pan(pan)
    }

    pub fn set_mute(&mut self, node: impl Into<NodeRef>, mute: bool) -> Result<(), MixerError> {
        self.node_mut(node)?.strip_mut().set_mute(mute);
        Ok(())
    }

    pub fn set_solo(&mut self, node: impl Into<NodeRef>, solo: bool) -> Result<(), MixerError> {
        self.node_mut(node)?.strip_mut().set_solo(solo);
        Ok(())
    }

    pub fn set_automation(
        &mut self,
        node: impl Into<NodeRef>,
        parameter: Parameter,
        lane: Option<AutomationLane>,
    ) -> Result<(), MixerError> {
        let node = node.into();
        if parameter == Parameter::Pan && self.node(node)?.channels() != 2 {
            return Err(MixerError::PanUnsupportedChannels {
                channels: self.node(node)?.channels(),
            });
        }
        self.node_mut(node)?
            .strip_mut()
            .set_automation(parameter, lane);
        Ok(())
    }

    pub fn set_compressor(
        &mut self,
        node: impl Into<NodeRef>,
        compressor: CompressorSettings,
    ) -> Result<(), MixerError> {
        self.node_mut(node)?.set_compressor(compressor);
        Ok(())
    }

    pub fn set_latency(
        &mut self,
        node: impl Into<NodeRef>,
        frames: usize,
    ) -> Result<(), MixerError> {
        self.node_mut(node)?.set_latency(frames);
        Ok(())
    }

    pub fn latency_metadata(&self) -> Result<LatencyMetadata, MixerError> {
        let order = self.topological_order()?;
        let mut path_latency = BTreeMap::new();
        for node in order {
            let own: usize = self
                .nodes
                .get(&node)
                .map(|state| state.node.latency_frames())
                .unwrap_or(0);
            let upstream = self
                .routes
                .iter()
                .filter(|route| route.destination == node && route.kind == RouteKind::Audible)
                .filter_map(|route| path_latency.get(&route.source).copied())
                .max()
                .unwrap_or(0);
            path_latency.insert(node, own.saturating_add(upstream));
        }
        Ok(LatencyMetadata {
            reported_frames: path_latency
                .get(&NodeRef::Master(self.master))
                .copied()
                .unwrap_or(0),
            compensation: LatencyCompensation::NotImplemented,
        })
    }

    pub fn validate(&self) -> Result<(), MixerError> {
        self.topological_order().map(|_| ())
    }

    pub fn render(
        &self,
        inputs: &[TrackInput<'_>],
        frames: usize,
    ) -> Result<PcmBuffer, MixerError> {
        let sample_count = checked_sample_count(frames, self.master_channels())?;
        let mut samples = vec![0.0; sample_count];
        self.render_into(inputs, 0, &mut samples)?;
        PcmBuffer::new(self.sample_rate, self.master_channels(), samples).map_err(|error| {
            match error {
                AudioError::InvalidSampleRate => MixerError::InvalidSampleRate,
                AudioError::ZeroChannels => MixerError::ZeroChannels,
                _ => MixerError::OutputLengthMismatch {
                    expected: sample_count,
                    actual: sample_count,
                },
            }
        })
    }

    pub fn render_from(
        &self,
        inputs: &[TrackInput<'_>],
        start_frame: u64,
        frames: usize,
    ) -> Result<PcmBuffer, MixerError> {
        let sample_count = checked_sample_count(frames, self.master_channels())?;
        let mut samples = vec![0.0; sample_count];
        self.render_into(inputs, start_frame, &mut samples)?;
        PcmBuffer::new(self.sample_rate, self.master_channels(), samples).map_err(|_| {
            MixerError::OutputLengthMismatch {
                expected: sample_count,
                actual: sample_count,
            }
        })
    }

    pub fn render_into(
        &self,
        inputs: &[TrackInput<'_>],
        start_frame: u64,
        output: &mut [f32],
    ) -> Result<(), MixerError> {
        let output_channels = usize::from(self.master_channels());
        let frames = output
            .len()
            .checked_div(output_channels)
            .filter(|_| output.len() % output_channels == 0)
            .ok_or(MixerError::OutputLengthMismatch {
                expected: output_channels,
                actual: output.len(),
            })?;
        checked_frame_position(start_frame, frames)?;
        self.validate_inputs(inputs, frames)?;
        let order = self.topological_order()?;
        let solo_active = (0..frames)
            .map(|offset| {
                let position = start_frame + offset as u64;
                order.iter().any(|node| {
                    matches!(node, NodeRef::Track(_))
                        && self
                            .nodes
                            .get(node)
                            .map(|state| state.strip().values_at(position).solo)
                            .unwrap_or(false)
                })
            })
            .collect::<Vec<_>>();
        let input_by_track = inputs
            .iter()
            .map(|input| (input.track, input.buffer))
            .collect::<BTreeMap<_, _>>();
        let mut rendered = BTreeMap::<NodeRef, NodeRender>::new();

        for node in order {
            let state = self.nodes.get(&node).ok_or(MixerError::UnknownNode(node))?;
            let channels = state.node.channels();
            let sample_count = checked_sample_count(frames, channels)?;
            let mut audible_input = vec![0.0; sample_count];
            let mut sidechain_input = vec![0.0; sample_count];
            let mut has_sidechain = false;
            if let NodeRef::Track(track) = node {
                let input = input_by_track
                    .get(&track)
                    .ok_or(MixerError::MissingTrackInput(track))?;
                audible_input.copy_from_slice(&input.samples()[..sample_count]);
            }
            for route in self.routes.iter().filter(|route| route.destination == node) {
                let source_render = rendered
                    .get(&route.source)
                    .ok_or(MixerError::UnknownNode(route.source))?;
                let source = match route.kind {
                    RouteKind::Audible => &source_render.audible,
                    RouteKind::Sidechain => {
                        has_sidechain = true;
                        &source_render.sidechain
                    }
                };
                let source_channels = usize::from(route.map.source_channels());
                let destination_channels = usize::from(route.map.destination_channels());
                let edge_gain = db_to_gain(route.gain_db);
                for frame in 0..frames {
                    let source_start = frame * source_channels;
                    let destination_start = frame * destination_channels;
                    let target = match route.kind {
                        RouteKind::Audible => &mut audible_input,
                        RouteKind::Sidechain => &mut sidechain_input,
                    };
                    route.map.add_frame(
                        &source[source_start..source_start + source_channels],
                        &mut target[destination_start..destination_start + destination_channels],
                        edge_gain,
                    );
                }
            }
            let node_render = render_node(
                state,
                audible_input,
                sidechain_input,
                has_sidechain,
                frames,
                start_frame,
                &solo_active,
                matches!(node, NodeRef::Track(_)),
            );
            rendered.insert(node, node_render);
        }

        let master_render = rendered
            .get(&NodeRef::Master(self.master))
            .ok_or(MixerError::UnknownNode(NodeRef::Master(self.master)))?;
        output.copy_from_slice(&master_render.audible);
        Ok(())
    }

    fn master_channels(&self) -> u16 {
        self.nodes
            .get(&NodeRef::Master(self.master))
            .map(|state| state.node.channels())
            .unwrap_or(0)
    }

    fn node_mut(&mut self, node: impl Into<NodeRef>) -> Result<&mut NodeState, MixerError> {
        let node = node.into();
        self.nodes
            .get_mut(&node)
            .ok_or(MixerError::UnknownNode(node))
    }

    fn connect_with_kind(
        &mut self,
        source: impl Into<NodeRef>,
        destination: impl Into<NodeRef>,
        map: ChannelMap,
        kind: RouteKind,
        gain_db: f32,
    ) -> Result<RouteId, MixerError> {
        ensure_finite("route gain", gain_db)?;
        let source = source.into();
        let destination = destination.into();
        let source_channels = self.node(source)?.channels();
        let destination_channels = self.node(destination)?.channels();
        if map.source_channels() != source_channels
            || map.destination_channels() != destination_channels
        {
            return Err(MixerError::InvalidChannelMap {
                source_channels,
                destination_channels,
                coefficients: map.coefficients.len(),
            });
        }
        let id = RouteId(self.next_route);
        self.next_route = self.next_route.saturating_add(1);
        self.routes.push(RouteEdge {
            id,
            source,
            destination,
            map,
            kind,
            gain_db,
        });
        Ok(id)
    }

    fn validate_inputs(&self, inputs: &[TrackInput<'_>], frames: usize) -> Result<(), MixerError> {
        let mut seen = BTreeSet::new();
        for input in inputs {
            if !seen.insert(input.track) {
                return Err(MixerError::DuplicateTrackInput(input.track));
            }
            let node = self
                .nodes
                .get(&NodeRef::Track(input.track))
                .ok_or(MixerError::UnknownTrack(input.track))?;
            let expected_channels = node.node.channels();
            if input.buffer.sample_rate() != self.sample_rate {
                return Err(MixerError::InputSampleRateMismatch {
                    track: input.track,
                    expected: self.sample_rate,
                    actual: input.buffer.sample_rate(),
                });
            }
            if input.buffer.channels() != expected_channels {
                return Err(MixerError::InputChannelMismatch {
                    track: input.track,
                    expected: expected_channels,
                    actual: input.buffer.channels(),
                });
            }
            if input.buffer.frames() < frames {
                return Err(MixerError::InputFrameCount {
                    track: input.track,
                    requested: frames,
                    available: input.buffer.frames(),
                });
            }
            if input.buffer.samples()[..checked_sample_count(frames, expected_channels)?]
                .iter()
                .any(|sample| !sample.is_finite())
            {
                return Err(MixerError::NonFiniteInput { track: input.track });
            }
        }
        Ok(())
    }

    fn topological_order(&self) -> Result<Vec<NodeRef>, MixerError> {
        let mut indegree = self
            .nodes
            .keys()
            .map(|node| (*node, 0usize))
            .collect::<BTreeMap<_, _>>();
        let mut outgoing = BTreeMap::<NodeRef, Vec<NodeRef>>::new();
        for route in &self.routes {
            let count = indegree
                .get_mut(&route.destination)
                .ok_or(MixerError::UnknownNode(route.destination))?;
            *count += 1;
            outgoing
                .entry(route.source)
                .or_default()
                .push(route.destination);
        }
        let mut queue = VecDeque::new();
        for (node, degree) in &indegree {
            if *degree == 0 {
                queue.push_back(*node);
            }
        }
        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some(node) = queue.pop_front() {
            order.push(node);
            if let Some(destinations) = outgoing.get(&node) {
                for destination in destinations {
                    let degree = indegree
                        .get_mut(destination)
                        .ok_or(MixerError::UnknownNode(*destination))?;
                    *degree -= 1;
                    if *degree == 0 {
                        queue.push_back(*destination);
                    }
                }
            }
        }
        if order.len() != self.nodes.len() {
            let nodes = indegree
                .into_iter()
                .filter_map(|(node, degree)| (degree > 0).then_some(node))
                .collect();
            return Err(MixerError::CycleDetected { nodes });
        }
        Ok(order)
    }
}

#[derive(Debug)]
struct NodeRender {
    audible: Vec<f32>,
    sidechain: Vec<f32>,
}

fn render_node(
    state: &NodeState,
    mut audible_input: Vec<f32>,
    sidechain_input: Vec<f32>,
    has_sidechain: bool,
    frames: usize,
    start_frame: u64,
    solo_active: &[bool],
    solo_gate: bool,
) -> NodeRender {
    let channels = usize::from(state.node.channels());
    let mut pre_mute = vec![0.0; audible_input.len()];
    for frame in 0..frames {
        let values = state.strip().values_at(start_frame + frame as u64);
        let gain = db_to_gain(values.gain_db);
        let source_start = frame * channels;
        for channel in 0..channels {
            audible_input[source_start + channel] *= gain;
        }
        apply_compressor(
            &mut audible_input[source_start..source_start + channels],
            &sidechain_input[source_start..source_start + channels],
            has_sidechain,
            state.compressor(),
        );
        apply_pan(
            &mut audible_input[source_start..source_start + channels],
            values.pan,
        );
        pre_mute[source_start..source_start + channels]
            .copy_from_slice(&audible_input[source_start..source_start + channels]);
    }
    let mut audible = pre_mute.clone();
    for frame in 0..frames {
        let values = state.strip().values_at(start_frame + frame as u64);
        if values.mute
            || (solo_gate && solo_active.get(frame).copied().unwrap_or(false) && !values.solo)
        {
            let start = frame * channels;
            audible[start..start + channels].fill(0.0);
        }
    }
    NodeRender {
        audible,
        sidechain: pre_mute,
    }
}

fn apply_compressor(
    audio: &mut [f32],
    sidechain: &[f32],
    has_sidechain: bool,
    settings: Option<&CompressorSettings>,
) {
    let Some(settings) = settings else {
        return;
    };
    let detector = if has_sidechain {
        sidechain.iter().copied().map(f32::abs).fold(0.0, f32::max)
    } else {
        audio.iter().copied().map(f32::abs).fold(0.0, f32::max)
    };
    if detector <= settings.threshold || detector == 0.0 {
        return;
    }
    let compressed = settings.threshold + (detector - settings.threshold) / settings.ratio;
    let reduction = compressed / detector;
    let makeup = settings.makeup_gain;
    for sample in audio {
        *sample *= reduction * makeup;
    }
}

fn apply_pan(audio: &mut [f32], pan: f32) {
    if audio.len() != 2 {
        return;
    }
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    audio[0] *= angle.cos() * std::f32::consts::SQRT_2;
    audio[1] *= angle.sin() * std::f32::consts::SQRT_2;
}

fn valid_name(name: String) -> Result<String, MixerError> {
    if name.trim().is_empty() {
        return Err(MixerError::InvalidName);
    }
    Ok(name)
}

fn validate_channels(channels: u16) -> Result<(), MixerError> {
    (channels != 0)
        .then_some(())
        .ok_or(MixerError::ZeroChannels)
}

fn ensure_finite(name: &str, value: f32) -> Result<(), MixerError> {
    value
        .is_finite()
        .then_some(())
        .ok_or_else(|| MixerError::NonFiniteValue(name.into()))
}

fn checked_sample_count(frames: usize, channels: u16) -> Result<usize, MixerError> {
    let sample_count = frames
        .checked_mul(usize::from(channels))
        .ok_or(MixerError::RenderBufferSizeOverflow { frames, channels })?;
    if sample_count > isize::MAX as usize {
        return Err(MixerError::RenderBufferSizeOverflow { frames, channels });
    }
    Ok(sample_count)
}

fn checked_frame_position(start_frame: u64, frames: usize) -> Result<(), MixerError> {
    let offset = frames.saturating_sub(1) as u64;
    start_frame
        .checked_add(offset)
        .map(|_| ())
        .ok_or(MixerError::FramePositionOverflow {
            start_frame,
            offset,
        })
}

fn db_to_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}
