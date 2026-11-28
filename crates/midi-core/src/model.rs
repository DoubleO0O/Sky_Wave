use crate::{MidiError, MidiParseError, MidiWriteError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tick(pub u64);
impl Tick {
    pub fn new(value: u64) -> Self {
        Self(value)
    }
    pub fn get(self) -> u64 {
        self.0
    }
}
impl From<u64> for Tick {
    fn from(value: u64) -> Self {
        Self(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sample(pub u64);
impl Sample {
    pub fn new(value: u64) -> Self {
        Self(value)
    }
    pub fn get(self) -> u64 {
        self.0
    }
}
impl From<u64> for Sample {
    fn from(value: u64) -> Self {
        Self(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MusicalPosition {
    pub bar: u32,
    pub beat: u32,
    pub tick: u32,
}
impl MusicalPosition {
    pub fn new(bar: u32, beat: u32, tick: u32) -> Self {
        Self { bar, beat, tick }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Samples(Sample),
    Ticks(Tick),
    Musical(MusicalPosition),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmfFormat {
    Type0,
    Type1,
}
impl SmfFormat {
    pub(crate) fn number(self) -> u16 {
        match self {
            Self::Type0 => 0,
            Self::Type1 => 1,
        }
    }
    pub(crate) fn from_number(value: u16) -> Result<Self, MidiError> {
        match value {
            0 => Ok(Self::Type0),
            1 => Ok(Self::Type1),
            other => Err(MidiError::UnsupportedFormat(other)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeDivision {
    Ppqn(u16),
    Smpte {
        frames_per_second: i8,
        ticks_per_frame: u8,
    },
}
impl TimeDivision {
    pub(crate) fn from_raw(raw: u16) -> Result<Self, MidiError> {
        if raw & 0x8000 == 0 {
            let ppqn = raw & 0x7fff;
            return (ppqn != 0)
                .then_some(Self::Ppqn(ppqn))
                .ok_or(MidiError::InvalidHeader);
        }
        let fps = (raw >> 8) as u8 as i8;
        let ticks_per_frame = (raw & 0xff) as u8;
        if !matches!(fps, -24 | -25 | -29 | -30) || ticks_per_frame == 0 {
            return Err(MidiError::InvalidHeader);
        }
        Ok(Self::Smpte {
            frames_per_second: fps,
            ticks_per_frame,
        })
    }
    pub(crate) fn raw(self) -> u16 {
        match self {
            Self::Ppqn(ppqn) => ppqn,
            Self::Smpte {
                frames_per_second,
                ticks_per_frame,
            } => (frames_per_second as i16 as u16) << 8 | u16::from(ticks_per_frame),
        }
    }
    pub fn ppqn(self) -> Option<u16> {
        match self {
            Self::Ppqn(ppqn) => Some(ppqn),
            Self::Smpte { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidiEventKind {
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    NoteOff {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    ControlChange {
        channel: u8,
        controller: u8,
        value: u8,
    },
    ProgramChange {
        channel: u8,
        program: u8,
    },
    Tempo {
        microseconds_per_quarter: u32,
    },
    TimeSignature {
        numerator: u8,
        denominator_power: u8,
        clocks_per_click: u8,
        notated_32nd_notes: u8,
    },
    SysEx(Vec<u8>),
}
impl MidiEventKind {
    pub fn time_signature(numerator: u8, denominator: u8) -> Result<Self, MidiError> {
        if numerator == 0 || denominator == 0 || !denominator.is_power_of_two() {
            return Err(MidiError::InvalidEvent("invalid time signature".into()));
        }
        Ok(Self::TimeSignature {
            numerator,
            denominator_power: denominator.trailing_zeros() as u8,
            clocks_per_click: 24,
            notated_32nd_notes: 8,
        })
    }
    pub fn denominator(&self) -> Option<u8> {
        match self {
            Self::TimeSignature {
                denominator_power, ..
            } => 1u8.checked_shl(u32::from(*denominator_power)),
            _ => None,
        }
    }
    pub(crate) fn rank(&self) -> u8 {
        match self {
            Self::TimeSignature { .. } => 0,
            Self::Tempo { .. } => 1,
            Self::ProgramChange { .. } => 2,
            Self::ControlChange { .. } => 3,
            Self::NoteOff { .. } => 4,
            Self::NoteOn { .. } => 5,
            Self::SysEx(_) => 6,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiEvent {
    pub tick: Tick,
    pub kind: MidiEventKind,
}
impl MidiEvent {
    pub fn new(tick: impl Into<Tick>, kind: MidiEventKind) -> Self {
        Self {
            tick: tick.into(),
            kind,
        }
    }
    pub fn note_on(
        tick: impl Into<Tick>,
        channel: u8,
        note: u8,
        velocity: u8,
    ) -> Result<Self, MidiError> {
        validate_channel_data(channel, note, velocity)?;
        Ok(Self::new(
            tick,
            MidiEventKind::NoteOn {
                channel,
                note,
                velocity,
            },
        ))
    }
    pub fn note_off(
        tick: impl Into<Tick>,
        channel: u8,
        note: u8,
        velocity: u8,
    ) -> Result<Self, MidiError> {
        validate_channel_data(channel, note, velocity)?;
        Ok(Self::new(
            tick,
            MidiEventKind::NoteOff {
                channel,
                note,
                velocity,
            },
        ))
    }
    pub fn control_change(
        tick: impl Into<Tick>,
        channel: u8,
        controller: u8,
        value: u8,
    ) -> Result<Self, MidiError> {
        validate_channel_data(channel, controller, value)?;
        Ok(Self::new(
            tick,
            MidiEventKind::ControlChange {
                channel,
                controller,
                value,
            },
        ))
    }
    pub fn program_change(
        tick: impl Into<Tick>,
        channel: u8,
        program: u8,
    ) -> Result<Self, MidiError> {
        if channel > 15 || program > 127 {
            return Err(MidiError::InvalidEvent("channel data out of range".into()));
        }
        Ok(Self::new(
            tick,
            MidiEventKind::ProgramChange { channel, program },
        ))
    }
    pub fn tempo(tick: impl Into<Tick>, microseconds_per_quarter: u32) -> Result<Self, MidiError> {
        if microseconds_per_quarter == 0 || microseconds_per_quarter > 0x00ff_ffff {
            return Err(MidiError::InvalidEvent("invalid tempo".into()));
        }
        Ok(Self::new(
            tick,
            MidiEventKind::Tempo {
                microseconds_per_quarter,
            },
        ))
    }
    pub fn time_signature(
        tick: impl Into<Tick>,
        numerator: u8,
        denominator: u8,
    ) -> Result<Self, MidiError> {
        Ok(Self::new(
            tick,
            MidiEventKind::time_signature(numerator, denominator)?,
        ))
    }
    pub fn sysex(tick: impl Into<Tick>, data: Vec<u8>) -> Result<Self, MidiError> {
        Ok(Self::new(tick, MidiEventKind::SysEx(data)))
    }
    pub fn position(&self) -> Position {
        Position::Ticks(self.tick)
    }
}

fn validate_channel_data(channel: u8, first: u8, second: u8) -> Result<(), MidiError> {
    if channel > 15 || first > 127 || second > 127 {
        return Err(MidiError::InvalidEvent("channel data out of range".into()));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiTrack {
    pub events: Vec<MidiEvent>,
}
impl MidiTrack {
    pub fn new(events: Vec<MidiEvent>) -> Result<Self, MidiError> {
        if events.iter().any(|event| matches!(event.kind, MidiEventKind::Tempo { microseconds_per_quarter } if microseconds_per_quarter == 0)) {
            return Err(MidiError::InvalidEvent("invalid tempo".into()));
        }
        Ok(Self { events })
    }
    pub fn empty() -> Self {
        Self { events: Vec::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiFile {
    pub format: SmfFormat,
    pub division: TimeDivision,
    pub tracks: Vec<MidiTrack>,
}
impl MidiFile {
    pub fn new(
        format: SmfFormat,
        division: TimeDivision,
        tracks: Vec<MidiTrack>,
    ) -> Result<Self, MidiError> {
        if tracks.is_empty() || matches!(format, SmfFormat::Type0) && tracks.len() != 1 {
            return Err(MidiError::InvalidDocument(
                "track count does not match format".into(),
            ));
        }
        match division {
            TimeDivision::Ppqn(0) => return Err(MidiError::InvalidHeader),
            TimeDivision::Smpte {
                frames_per_second,
                ticks_per_frame,
            } if !matches!(frames_per_second, -24 | -25 | -29 | -30) || ticks_per_frame == 0 => {
                return Err(MidiError::InvalidHeader)
            }
            _ => {}
        }
        Ok(Self {
            format,
            division,
            tracks,
        })
    }
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, MidiParseError> {
        crate::smf::parse_smf(bytes)
    }
    pub fn to_bytes(&self) -> Result<Vec<u8>, MidiWriteError> {
        crate::smf::write_smf(self)
    }
}
