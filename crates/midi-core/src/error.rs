use crate::phrase::NoteId;
use std::{error::Error, fmt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidiError {
    UnexpectedEnd,
    InvalidHeader,
    InvalidTrackChunk,
    InvalidVlq,
    InvalidEvent(String),
    UnsupportedFormat(u16),
    UnsupportedTimeDivision,
    InvalidDocument(String),
}

impl fmt::Display for MidiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEnd => write!(f, "unexpected end of MIDI data"),
            Self::InvalidHeader => write!(f, "invalid MIDI header"),
            Self::InvalidTrackChunk => write!(f, "invalid MIDI track chunk"),
            Self::InvalidVlq => write!(f, "invalid MIDI variable-length quantity"),
            Self::InvalidEvent(message) => write!(f, "invalid MIDI event: {message}"),
            Self::UnsupportedFormat(format) => write!(f, "unsupported MIDI format {format}"),
            Self::UnsupportedTimeDivision => write!(f, "unsupported MIDI time division"),
            Self::InvalidDocument(message) => write!(f, "invalid MIDI document: {message}"),
        }
    }
}
impl Error for MidiError {}

pub type MidiParseError = MidiError;
pub type MidiWriteError = MidiError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhraseError {
    InvalidNote(String),
    NoteNotFound(NoteId),
    LockPoisoned,
}
impl fmt::Display for PhraseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidNote(message) => write!(f, "invalid note: {message}"),
            Self::NoteNotFound(id) => write!(f, "note {id} was not found"),
            Self::LockPoisoned => write!(f, "phrase lock was poisoned"),
        }
    }
}
impl Error for PhraseError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimingError {
    InvalidSampleRate,
    InvalidPpqn,
    UnsupportedTimeDivision,
    Overflow,
}
impl fmt::Display for TimingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSampleRate => write!(f, "sample rate must be nonzero"),
            Self::InvalidPpqn => write!(f, "PPQN must be nonzero"),
            Self::UnsupportedTimeDivision => write!(f, "tempo mapping needs PPQN time division"),
            Self::Overflow => write!(f, "tempo mapping overflow"),
        }
    }
}
impl Error for TimingError {}
