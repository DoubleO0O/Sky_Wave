use crate::{PhraseError, Tick};
use std::{
    fmt,
    sync::{Arc, RwLock},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NoteId(pub u64);
impl NoteId {
    pub fn get(self) -> u64 {
        self.0
    }
}
impl fmt::Display for NoteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub id: NoteId,
    pub start: Tick,
    pub duration: Tick,
    pub pitch: u8,
    pub velocity: u8,
    pub channel: u8,
}
impl Note {
    pub fn new(
        id: NoteId,
        start: Tick,
        duration: Tick,
        pitch: u8,
        velocity: u8,
        channel: u8,
    ) -> Result<Self, PhraseError> {
        if duration.0 == 0 {
            return Err(PhraseError::InvalidNote("duration must be nonzero".into()));
        }
        if start.0.checked_add(duration.0).is_none() {
            return Err(PhraseError::InvalidNote(
                "note end overflows tick range".into(),
            ));
        }
        if pitch > 127 || velocity > 127 || channel > 15 {
            return Err(PhraseError::InvalidNote("note data out of range".into()));
        }
        Ok(Self {
            id,
            start,
            duration,
            pitch,
            velocity,
            channel,
        })
    }
    pub fn end(&self) -> Option<Tick> {
        self.start.0.checked_add(self.duration.0).map(Tick)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phrase {
    notes: Vec<Note>,
    next_id: u64,
}
impl Phrase {
    pub fn new() -> Self {
        Self {
            notes: Vec::new(),
            next_id: 1,
        }
    }
    pub fn from_notes(notes: Vec<Note>) -> Result<Self, PhraseError> {
        let mut next_id = 1;
        for (index, note) in notes.iter().enumerate() {
            Note::new(
                note.id,
                note.start,
                note.duration,
                note.pitch,
                note.velocity,
                note.channel,
            )?;
            if notes[..index].iter().any(|other| other.id == note.id) {
                return Err(PhraseError::InvalidNote("duplicate note ID".into()));
            }
            next_id = next_id.max(note.id.0.saturating_add(1));
        }
        Ok(Self { notes, next_id })
    }
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }
    pub fn note(&self, id: NoteId) -> Option<&Note> {
        self.notes.iter().find(|note| note.id == id)
    }
    pub fn add_note(
        &self,
        start: Tick,
        duration: Tick,
        pitch: u8,
        velocity: u8,
        channel: u8,
    ) -> Result<(Self, NoteId), PhraseError> {
        let id = NoteId(self.next_id);
        let note = Note::new(id, start, duration, pitch, velocity, channel)?;
        let mut edited = self.clone();
        edited.notes.push(note);
        edited.next_id = edited.next_id.saturating_add(1);
        Ok((edited, id))
    }
    pub fn insert_note(
        &mut self,
        start: Tick,
        duration: Tick,
        pitch: u8,
        velocity: u8,
        channel: u8,
    ) -> Result<NoteId, PhraseError> {
        let (edited, id) = self.add_note(start, duration, pitch, velocity, channel)?;
        *self = edited;
        Ok(id)
    }
    pub fn add_note_in_place(
        &mut self,
        start: Tick,
        duration: Tick,
        pitch: u8,
        velocity: u8,
        channel: u8,
    ) -> Result<NoteId, PhraseError> {
        self.insert_note(start, duration, pitch, velocity, channel)
    }
    pub fn move_note(&self, id: NoteId, delta: i64) -> Result<Self, PhraseError> {
        self.edit_note(id, |note| {
            note.start = shift_tick(note.start, delta)?;
            Ok(())
        })
    }
    pub fn resize_note(&self, id: NoteId, duration: Tick) -> Result<Self, PhraseError> {
        self.edit_note(id, |note| {
            if duration.0 == 0 {
                return Err(PhraseError::InvalidNote("duration must be nonzero".into()));
            }
            if note.start.0.checked_add(duration.0).is_none() {
                return Err(PhraseError::InvalidNote(
                    "note end overflows tick range".into(),
                ));
            }
            note.duration = duration;
            Ok(())
        })
    }
    pub fn set_velocity(&self, id: NoteId, velocity: u8) -> Result<Self, PhraseError> {
        self.edit_note(id, |note| {
            if velocity > 127 {
                return Err(PhraseError::InvalidNote("velocity out of range".into()));
            }
            note.velocity = velocity;
            Ok(())
        })
    }
    pub fn transpose(&self, semitones: i8) -> Result<Self, PhraseError> {
        let mut edited = self.clone();
        for note in &mut edited.notes {
            let pitch = i16::from(note.pitch) + i16::from(semitones);
            if !(0..=127).contains(&pitch) {
                return Err(PhraseError::InvalidNote(
                    "transpose leaves MIDI range".into(),
                ));
            }
            note.pitch = pitch as u8;
        }
        Ok(edited)
    }
    pub fn moved_note(&self, id: NoteId, delta: i64) -> Result<Self, PhraseError> {
        self.move_note(id, delta)
    }
    pub fn resized_note(&self, id: NoteId, duration: Tick) -> Result<Self, PhraseError> {
        self.resize_note(id, duration)
    }
    pub fn with_velocity(&self, id: NoteId, velocity: u8) -> Result<Self, PhraseError> {
        self.set_velocity(id, velocity)
    }
    fn edit_note<F>(&self, id: NoteId, edit: F) -> Result<Self, PhraseError>
    where
        F: FnOnce(&mut Note) -> Result<(), PhraseError>,
    {
        let mut edited = self.clone();
        let note = edited
            .notes
            .iter_mut()
            .find(|note| note.id == id)
            .ok_or(PhraseError::NoteNotFound(id))?;
        edit(note)?;
        Ok(edited)
    }
}
impl Default for Phrase {
    fn default() -> Self {
        Self::new()
    }
}

fn shift_tick(tick: Tick, delta: i64) -> Result<Tick, PhraseError> {
    if delta >= 0 {
        tick.0
            .checked_add(delta as u64)
            .map(Tick)
            .ok_or_else(|| PhraseError::InvalidNote("start overflow".into()))
    } else {
        tick.0
            .checked_sub(delta.unsigned_abs())
            .map(Tick)
            .ok_or_else(|| PhraseError::InvalidNote("start before zero".into()))
    }
}

#[derive(Clone)]
pub struct SharedPhrase {
    inner: Arc<RwLock<Phrase>>,
}
pub type PhraseRef = SharedPhrase;
pub type PhraseReference = SharedPhrase;
impl fmt::Debug for SharedPhrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedPhrase")
            .field("shared", &self.is_shared())
            .finish()
    }
}
impl SharedPhrase {
    pub fn new(phrase: Phrase) -> Self {
        Self {
            inner: Arc::new(RwLock::new(phrase)),
        }
    }
    pub fn from_phrase(phrase: Phrase) -> Self {
        Self::new(phrase)
    }
    pub fn snapshot(&self) -> Result<Phrase, PhraseError> {
        self.inner
            .read()
            .map(|phrase| phrase.clone())
            .map_err(|_| PhraseError::LockPoisoned)
    }
    pub fn notes(&self) -> Result<Vec<Note>, PhraseError> {
        self.snapshot().map(|phrase| phrase.notes.clone())
    }
    pub fn note(&self, id: NoteId) -> Result<Option<Note>, PhraseError> {
        self.inner
            .read()
            .map(|phrase| phrase.note(id).cloned())
            .map_err(|_| PhraseError::LockPoisoned)
    }
    pub fn move_note(&self, id: NoteId, delta: i64) -> Result<(), PhraseError> {
        self.edit(|phrase| phrase.move_note_in_place(id, delta))
    }
    pub fn add_note(
        &self,
        start: Tick,
        duration: Tick,
        pitch: u8,
        velocity: u8,
        channel: u8,
    ) -> Result<NoteId, PhraseError> {
        let mut phrase = self.inner.write().map_err(|_| PhraseError::LockPoisoned)?;
        phrase.insert_note(start, duration, pitch, velocity, channel)
    }
    pub fn resize_note(&self, id: NoteId, duration: Tick) -> Result<(), PhraseError> {
        self.edit(|phrase| phrase.resize_note_in_place(id, duration))
    }
    pub fn set_velocity(&self, id: NoteId, velocity: u8) -> Result<(), PhraseError> {
        self.edit(|phrase| phrase.set_velocity_in_place(id, velocity))
    }
    pub fn transpose(&self, semitones: i8) -> Result<(), PhraseError> {
        self.edit(|phrase| phrase.transpose_in_place(semitones))
    }
    pub fn make_independent(&mut self) -> Result<(), PhraseError> {
        let snapshot = self.snapshot()?;
        self.inner = Arc::new(RwLock::new(snapshot));
        Ok(())
    }
    pub fn is_shared(&self) -> bool {
        Arc::strong_count(&self.inner) > 1
    }
    fn edit<F>(&self, edit: F) -> Result<(), PhraseError>
    where
        F: FnOnce(&mut Phrase) -> Result<(), PhraseError>,
    {
        let mut phrase = self.inner.write().map_err(|_| PhraseError::LockPoisoned)?;
        edit(&mut phrase)
    }
}
impl From<Phrase> for SharedPhrase {
    fn from(phrase: Phrase) -> Self {
        Self::new(phrase)
    }
}

impl Phrase {
    fn move_note_in_place(&mut self, id: NoteId, delta: i64) -> Result<(), PhraseError> {
        let note = self
            .notes
            .iter_mut()
            .find(|note| note.id == id)
            .ok_or(PhraseError::NoteNotFound(id))?;
        note.start = shift_tick(note.start, delta)?;
        Ok(())
    }
    fn resize_note_in_place(&mut self, id: NoteId, duration: Tick) -> Result<(), PhraseError> {
        let note = self
            .notes
            .iter_mut()
            .find(|note| note.id == id)
            .ok_or(PhraseError::NoteNotFound(id))?;
        if duration.0 == 0 {
            return Err(PhraseError::InvalidNote("duration must be nonzero".into()));
        }
        if note.start.0.checked_add(duration.0).is_none() {
            return Err(PhraseError::InvalidNote(
                "note end overflows tick range".into(),
            ));
        }
        note.duration = duration;
        Ok(())
    }
    fn set_velocity_in_place(&mut self, id: NoteId, velocity: u8) -> Result<(), PhraseError> {
        let note = self
            .notes
            .iter_mut()
            .find(|note| note.id == id)
            .ok_or(PhraseError::NoteNotFound(id))?;
        if velocity > 127 {
            return Err(PhraseError::InvalidNote("velocity out of range".into()));
        }
        note.velocity = velocity;
        Ok(())
    }
    fn transpose_in_place(&mut self, semitones: i8) -> Result<(), PhraseError> {
        let mut pitches = Vec::with_capacity(self.notes.len());
        for note in &self.notes {
            let pitch = i16::from(note.pitch) + i16::from(semitones);
            if !(0..=127).contains(&pitch) {
                return Err(PhraseError::InvalidNote(
                    "transpose leaves MIDI range".into(),
                ));
            }
            pitches.push(pitch as u8);
        }
        for (note, pitch) in self.notes.iter_mut().zip(pitches) {
            note.pitch = pitch;
        }
        Ok(())
    }
}
