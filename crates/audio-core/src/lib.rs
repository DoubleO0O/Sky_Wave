mod mixer;

pub use mixer::{
    AutomationInterpolation, AutomationLane, AutomationPoint, Bus, BusId, ChannelMap, ChannelStrip,
    CompressorSettings, GraphNode, LatencyCompensation, LatencyMetadata, Master, MasterId,
    MixerError, MixerGraph, NodeRef, Parameter, Return, ReturnId, RouteEdge, RouteId, RouteKind,
    Send, SendId, Track, TrackId, TrackInput,
};

#[derive(Debug, Clone, PartialEq)]
pub struct PcmBuffer {
    sample_rate: u32,
    channels: u16,
    samples: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AudioError {
    InvalidSampleRate,
    ZeroChannels,
    MismatchedLength { samples: usize, channels: u16 },
    DeviceUnavailable,
    AlreadyRunning,
    CallbackInUse,
    InvalidBufferPeriod,
    BufferAllocationFailed,
    WasapiUnavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioConfig {
    sample_rate: u32,
    channels: u16,
    buffer_period_frames: usize,
}

impl AudioConfig {
    pub fn new(
        sample_rate: u32,
        channels: u16,
        buffer_period_frames: usize,
    ) -> Result<Self, AudioError> {
        if sample_rate == 0 {
            return Err(AudioError::InvalidSampleRate);
        }
        if channels == 0 {
            return Err(AudioError::ZeroChannels);
        }
        if buffer_period_frames == 0 {
            return Err(AudioError::InvalidBufferPeriod);
        }
        Ok(Self {
            sample_rate,
            channels,
            buffer_period_frames,
        })
    }
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn channels(&self) -> u16 {
        self.channels
    }
    pub fn buffer_period_frames(&self) -> usize {
        self.buffer_period_frames
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamState {
    Stopped,
    Running,
}

pub trait AudioDevice {
    type Stream: AudioStream;
    fn open(&self, requested: AudioConfig) -> Result<Self::Stream, AudioError>;
}

pub trait AudioStream {
    fn config(&self) -> AudioConfig;
    fn start(
        &mut self,
        callback: Box<dyn FnMut(&mut [f32]) + std::marker::Send + 'static>,
    ) -> Result<(), AudioError>;
    fn stop(&mut self) -> Result<(), AudioError>;
    fn state(&self) -> StreamState;
}

#[derive(Debug, Clone, Copy)]
pub struct DummyAudioDevice {
    available: bool,
}

impl DummyAudioDevice {
    pub fn available() -> Self {
        Self { available: true }
    }
    pub fn unavailable() -> Self {
        Self { available: false }
    }
}

pub struct DummyAudioStream {
    config: AudioConfig,
    state: StreamState,
    callback: Option<Box<dyn FnMut(&mut [f32]) + std::marker::Send + 'static>>,
    completed_callbacks: usize,
}

impl AudioDevice for DummyAudioDevice {
    type Stream = DummyAudioStream;
    fn open(&self, requested: AudioConfig) -> Result<Self::Stream, AudioError> {
        if !self.available {
            return Err(AudioError::DeviceUnavailable);
        }
        let period = if requested.buffer_period_frames <= 128 {
            128
        } else {
            requested.buffer_period_frames
        };
        Ok(DummyAudioStream {
            config: AudioConfig {
                buffer_period_frames: period,
                ..requested
            },
            state: StreamState::Stopped,
            callback: None,
            completed_callbacks: 0,
        })
    }
}

impl AudioStream for DummyAudioStream {
    fn config(&self) -> AudioConfig {
        self.config
    }
    fn start(
        &mut self,
        callback: Box<dyn FnMut(&mut [f32]) + std::marker::Send + 'static>,
    ) -> Result<(), AudioError> {
        if self.state == StreamState::Running {
            return Err(AudioError::AlreadyRunning);
        }
        if self.callback.is_some() {
            return Err(AudioError::CallbackInUse);
        }
        let buffer_len = self
            .config
            .buffer_period_frames
            .checked_mul(self.config.channels as usize)
            .ok_or(AudioError::InvalidBufferPeriod)?;
        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(buffer_len)
            .map_err(|_| AudioError::BufferAllocationFailed)?;
        buffer.resize(buffer_len, 0.0);

        self.callback = Some(callback);
        self.state = StreamState::Running;
        let callback_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let callback = self
                .callback
                .as_mut()
                .expect("callback is stored before invocation");
            callback(&mut buffer);
        }));
        match callback_result {
            Ok(()) => {
                self.completed_callbacks += 1;
                Ok(())
            }
            Err(payload) => {
                self.state = StreamState::Stopped;
                self.callback.take();
                std::panic::resume_unwind(payload);
            }
        }
    }
    fn stop(&mut self) -> Result<(), AudioError> {
        self.state = StreamState::Stopped;
        self.callback.take();
        Ok(())
    }
    fn state(&self) -> StreamState {
        self.state
    }
}

impl DummyAudioStream {
    pub fn completed_callbacks(&self) -> usize {
        self.completed_callbacks
    }
    pub fn callback_is_owned(&self) -> bool {
        self.callback.is_some()
    }
}

#[cfg(windows)]
pub mod wasapi {
    use super::{AudioConfig, AudioError};

    /// WASAPI boundary reserved for the Windows adapter.
    ///
    /// The current workspace has no sanctioned Windows bindings in its dependency
    /// cache, so this function refuses to claim device enumeration until a reviewed
    /// `windows-sys` or equivalent dependency is introduced and verified on Windows.
    pub fn enumerate_devices() -> Result<Vec<String>, AudioError> {
        Err(AudioError::WasapiUnavailable)
    }

    pub struct WasapiDevice;
    impl WasapiDevice {
        pub fn open(_config: AudioConfig) -> Result<(), AudioError> {
            Err(AudioError::WasapiUnavailable)
        }
    }
}

impl PcmBuffer {
    pub fn new(sample_rate: u32, channels: u16, samples: Vec<f32>) -> Result<Self, AudioError> {
        if sample_rate == 0 {
            return Err(AudioError::InvalidSampleRate);
        }
        if channels == 0 {
            return Err(AudioError::ZeroChannels);
        }
        if samples.len() % channels as usize != 0 {
            return Err(AudioError::MismatchedLength {
                samples: samples.len(),
                channels,
            });
        }
        Ok(Self {
            sample_rate,
            channels,
            samples,
        })
    }
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn channels(&self) -> u16 {
        self.channels
    }
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels as usize
    }
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }
}

#[cfg(test)]
pub mod test_support {
    use super::PcmBuffer;
    use std::f32::consts::TAU;
    pub fn sine(frames: usize, channels: u16, cycles: f32, amplitude: f32) -> PcmBuffer {
        let mut s = Vec::with_capacity(frames * channels as usize);
        for f in 0..frames {
            let v = (TAU * cycles * f as f32 / frames as f32).sin() * amplitude;
            s.extend(std::iter::repeat_n(v, channels as usize));
        }
        PcmBuffer::new(48_000, channels, s).unwrap()
    }
}
