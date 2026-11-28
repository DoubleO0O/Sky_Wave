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
