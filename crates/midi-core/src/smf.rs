use crate::{
    MidiError, MidiEvent, MidiEventKind, MidiFile, MidiTrack, SmfFormat, Tick, TimeDivision,
};

pub fn parse_smf(bytes: &[u8]) -> Result<MidiFile, MidiError> {
    let mut cursor = Cursor::new(bytes);
    if cursor.take(4)? != b"MThd" {
        return Err(MidiError::InvalidHeader);
    }
    let header_len = cursor.u32()?;
    if header_len != 6 {
        return Err(MidiError::InvalidHeader);
    }
    let format = SmfFormat::from_number(cursor.u16()?)?;
    let track_count = usize::from(cursor.u16()?);
    let division = TimeDivision::from_raw(cursor.u16()?)?;
    if track_count == 0 || matches!(format, SmfFormat::Type0) && track_count != 1 {
        return Err(MidiError::InvalidHeader);
    }
    let mut tracks = Vec::with_capacity(track_count);
    for _ in 0..track_count {
        if cursor.take(4)? != b"MTrk" {
            return Err(MidiError::InvalidTrackChunk);
        }
        let track_len = usize::try_from(cursor.u32()?).map_err(|_| MidiError::InvalidTrackChunk)?;
        let track_bytes = cursor.take(track_len)?.to_vec();
        tracks.push(parse_track(&track_bytes)?);
    }
    if !cursor.is_empty() {
        return Err(MidiError::InvalidHeader);
    }
    MidiFile::new(format, division, tracks)
}

pub(crate) fn write_smf(file: &MidiFile) -> Result<Vec<u8>, MidiError> {
    if file.tracks.is_empty() || matches!(file.format, SmfFormat::Type0) && file.tracks.len() != 1 {
        return Err(MidiError::InvalidDocument(
            "track count does not match format".into(),
        ));
    }
    match file.division {
        TimeDivision::Ppqn(1..=0x7fff) => {}
        TimeDivision::Ppqn(0) => {
            return Err(MidiError::InvalidDocument("invalid time division".into()));
        }
        TimeDivision::Ppqn(0x8000..=u16::MAX) => {
            return Err(MidiError::InvalidDocument("invalid time division".into()));
        }
        TimeDivision::Smpte {
            frames_per_second,
            ticks_per_frame,
        } if matches!(frames_per_second, -24 | -25 | -29 | -30) && ticks_per_frame != 0 => {}
        TimeDivision::Smpte { .. } => {
            return Err(MidiError::InvalidDocument("invalid time division".into()));
        }
    }
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"MThd");
    bytes.extend_from_slice(&6u32.to_be_bytes());
    bytes.extend_from_slice(&file.format.number().to_be_bytes());
    let track_count = u16::try_from(file.tracks.len())
        .map_err(|_| MidiError::InvalidDocument("too many tracks".into()))?;
    bytes.extend_from_slice(&track_count.to_be_bytes());
    bytes.extend_from_slice(&file.division.raw().to_be_bytes());
    for track in &file.tracks {
        let data = write_track(track)?;
        let len = u32::try_from(data.len())
            .map_err(|_| MidiError::InvalidDocument("track is too large".into()))?;
        bytes.extend_from_slice(b"MTrk");
        bytes.extend_from_slice(&len.to_be_bytes());
        bytes.extend_from_slice(&data);
    }
    Ok(bytes)
}

fn parse_track(bytes: &[u8]) -> Result<MidiTrack, MidiError> {
    let mut cursor = Cursor::new(bytes);
    let mut events = Vec::new();
    let mut tick = 0u64;
    let mut running_status = None;
    let mut ended = false;
    while !cursor.is_empty() {
        let delta = decode_vlq(&mut cursor)?;
        tick = tick
            .checked_add(u64::from(delta))
            .ok_or(MidiError::InvalidEvent("tick overflow".into()))?;
        let first = cursor.peek()?.to_owned();
        let status = if first & 0x80 != 0 {
            cursor.skip(1)?;
            first
        } else {
            running_status
                .ok_or_else(|| MidiError::InvalidEvent("data byte without running status".into()))?
        };
        match status {
            0x80..=0x8f => {
                let note = read_data_byte(&mut cursor)?;
                let velocity = read_data_byte(&mut cursor)?;
                events.push(MidiEvent::new(
                    Tick(tick),
                    MidiEventKind::NoteOff {
                        channel: status & 0x0f,
                        note,
                        velocity,
                    },
                ));
                running_status = Some(status);
            }
            0x90..=0x9f => {
                let note = read_data_byte(&mut cursor)?;
                let velocity = read_data_byte(&mut cursor)?;
                let kind = if velocity == 0 {
                    MidiEventKind::NoteOff {
                        channel: status & 0x0f,
                        note,
                        velocity: 0,
                    }
                } else {
                    MidiEventKind::NoteOn {
                        channel: status & 0x0f,
                        note,
                        velocity,
                    }
                };
                events.push(MidiEvent::new(Tick(tick), kind));
                running_status = Some(status);
            }
            0xb0..=0xbf => {
                let controller = read_data_byte(&mut cursor)?;
                let value = read_data_byte(&mut cursor)?;
                events.push(MidiEvent::new(
                    Tick(tick),
                    MidiEventKind::ControlChange {
                        channel: status & 0x0f,
                        controller,
                        value,
                    },
                ));
                running_status = Some(status);
            }
            0xc0..=0xcf => {
                let program = read_data_byte(&mut cursor)?;
                events.push(MidiEvent::new(
                    Tick(tick),
                    MidiEventKind::ProgramChange {
                        channel: status & 0x0f,
                        program,
                    },
                ));
                running_status = Some(status);
            }
            0xf0 | 0xf7 => {
                let length = decode_vlq(&mut cursor)? as usize;
                let data = cursor.take(length)?.to_vec();
                events.push(MidiEvent::new(Tick(tick), MidiEventKind::SysEx(data)));
                running_status = None;
            }
            0xff => {
                let meta_type = cursor.take(1)?[0];
                let length = decode_vlq(&mut cursor)? as usize;
                match meta_type {
                    0x2f if length == 0 => {
                        if ended {
                            return Err(MidiError::InvalidEvent("duplicate end-of-track".into()));
                        }
                        ended = true;
                        running_status = None;
                        if !cursor.is_empty() {
                            return Err(MidiError::InvalidEvent("data after end-of-track".into()));
                        }
                    }
                    0x51 if length == 3 => {
                        let data = cursor.take(3)?;
                        let tempo = (u32::from(data[0]) << 16)
                            | (u32::from(data[1]) << 8)
                            | u32::from(data[2]);
                        if tempo == 0 {
                            return Err(MidiError::InvalidEvent("zero tempo".into()));
                        }
                        events.push(MidiEvent::new(
                            Tick(tick),
                            MidiEventKind::Tempo {
                                microseconds_per_quarter: tempo,
                            },
                        ));
                        running_status = None;
                    }
                    0x58 if length == 4 => {
                        let data = cursor.take(4)?;
                        if data[0] == 0 || data[1] > 7 || data[2] == 0 || data[3] == 0 {
                            return Err(MidiError::InvalidEvent("invalid time signature".into()));
                        }
                        events.push(MidiEvent::new(
                            Tick(tick),
                            MidiEventKind::TimeSignature {
                                numerator: data[0],
                                denominator_power: data[1],
                                clocks_per_click: data[2],
                                notated_32nd_notes: data[3],
                            },
                        ));
                        running_status = None;
                    }
                    _ => {
                        return Err(MidiError::InvalidEvent(format!(
                            "unsupported meta event 0x{meta_type:02x}"
                        )))
                    }
                }
            }
            0xf1..=0xfe => {
                return Err(MidiError::InvalidEvent(format!(
                    "unsupported status 0x{status:02x}"
                )))
            }
            _ => {
                return Err(MidiError::InvalidEvent(format!(
                    "invalid status 0x{status:02x}"
                )))
            }
        }
        if ended {
            break;
        }
    }
    if !ended {
        return Err(MidiError::InvalidEvent("missing end-of-track".into()));
    }
    MidiTrack::new(events)
}

fn write_track(track: &MidiTrack) -> Result<Vec<u8>, MidiError> {
    let mut events: Vec<_> = track.events.iter().collect();
    events.sort_by_key(|event| (event.tick.0, event.kind.rank()));
    let mut output = Vec::new();
    let mut previous_tick = 0u64;
    for event in events {
        let delta = event
            .tick
            .0
            .checked_sub(previous_tick)
            .ok_or_else(|| MidiError::InvalidDocument("events move backwards".into()))?;
        let delta = u32::try_from(delta)
            .map_err(|_| MidiError::InvalidDocument("delta exceeds MIDI VLQ".into()))?;
        if delta > 0x0fff_ffff {
            return Err(MidiError::InvalidDocument("delta exceeds MIDI VLQ".into()));
        }
        encode_vlq(delta, &mut output)?;
        write_event(&event.kind, &mut output)?;
        previous_tick = event.tick.0;
    }
    output.push(0);
    output.extend_from_slice(&[0xff, 0x2f, 0]);
    Ok(output)
}

fn write_event(kind: &MidiEventKind, output: &mut Vec<u8>) -> Result<(), MidiError> {
    match kind {
        MidiEventKind::NoteOn {
            channel,
            note,
            velocity,
        } => {
            validate_channel_data(*channel, *note, *velocity)?;
            output.extend_from_slice(&[0x90 | *channel, *note, *velocity]);
        }
        MidiEventKind::NoteOff {
            channel,
            note,
            velocity,
        } => {
            validate_channel_data(*channel, *note, *velocity)?;
            output.extend_from_slice(&[0x80 | *channel, *note, *velocity]);
        }
        MidiEventKind::ControlChange {
            channel,
            controller,
            value,
        } => {
            validate_channel_data(*channel, *controller, *value)?;
            output.extend_from_slice(&[0xb0 | *channel, *controller, *value]);
        }
        MidiEventKind::ProgramChange { channel, program } => {
            if *channel > 15 || *program > 127 {
                return Err(MidiError::InvalidEvent("channel data out of range".into()));
            }
            output.extend_from_slice(&[0xc0 | *channel, *program]);
        }
        MidiEventKind::Tempo {
            microseconds_per_quarter,
        } => {
            if *microseconds_per_quarter == 0 || *microseconds_per_quarter > 0x00ff_ffff {
                return Err(MidiError::InvalidEvent("invalid tempo".into()));
            }
            output.extend_from_slice(&[
                0xff,
                0x51,
                3,
                (*microseconds_per_quarter >> 16) as u8,
                (*microseconds_per_quarter >> 8) as u8,
                *microseconds_per_quarter as u8,
            ]);
        }
        MidiEventKind::TimeSignature {
            numerator,
            denominator_power,
            clocks_per_click,
            notated_32nd_notes,
        } => {
            if *numerator == 0
                || *denominator_power > 7
                || *clocks_per_click == 0
                || *notated_32nd_notes == 0
            {
                return Err(MidiError::InvalidEvent("invalid time signature".into()));
            }
            output.extend_from_slice(&[
                0xff,
                0x58,
                4,
                *numerator,
                *denominator_power,
                *clocks_per_click,
                *notated_32nd_notes,
            ]);
        }
        MidiEventKind::SysEx(data) => {
            output.push(0xf0);
            let length = u32::try_from(data.len())
                .map_err(|_| MidiError::InvalidDocument("SysEx is too large".into()))?;
            encode_vlq(length, output)?;
            output.extend_from_slice(data);
        }
    }
    Ok(())
}

fn validate_channel_data(channel: u8, first: u8, second: u8) -> Result<(), MidiError> {
    if channel > 15 || first > 127 || second > 127 {
        return Err(MidiError::InvalidEvent("channel data out of range".into()));
    }
    Ok(())
}
fn read_data_byte(cursor: &mut Cursor<'_>) -> Result<u8, MidiError> {
    let byte = cursor.take(1)?[0];
    if byte & 0x80 != 0 {
        return Err(MidiError::InvalidEvent(
            "data byte has status bit set".into(),
        ));
    }
    Ok(byte)
}
fn decode_vlq(cursor: &mut Cursor<'_>) -> Result<u32, MidiError> {
    let mut value = 0u32;
    for index in 0..4 {
        let byte = cursor.take(1)?[0];
        if index == 1 && value == 0 {
            return Err(MidiError::InvalidVlq);
        }
        value = value.checked_shl(7).ok_or(MidiError::InvalidVlq)? | u32::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(MidiError::InvalidVlq)
}
fn encode_vlq(mut value: u32, output: &mut Vec<u8>) -> Result<(), MidiError> {
    if value > 0x0fff_ffff {
        return Err(MidiError::InvalidDocument("value exceeds MIDI VLQ".into()));
    }
    let mut bytes = [0u8; 5];
    let mut index = 4;
    bytes[index] = (value & 0x7f) as u8;
    while {
        value >>= 7;
        value != 0
    } {
        index -= 1;
        bytes[index] = ((value & 0x7f) as u8) | 0x80;
    }
    output.extend_from_slice(&bytes[index..]);
    Ok(())
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}
impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }
    fn take(&mut self, count: usize) -> Result<&'a [u8], MidiError> {
        let end = self
            .offset
            .checked_add(count)
            .ok_or(MidiError::UnexpectedEnd)?;
        if end > self.bytes.len() {
            return Err(MidiError::UnexpectedEnd);
        }
        let slice = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(slice)
    }
    fn peek(&self) -> Result<&u8, MidiError> {
        self.bytes.get(self.offset).ok_or(MidiError::UnexpectedEnd)
    }
    fn skip(&mut self, count: usize) -> Result<(), MidiError> {
        self.take(count).map(|_| ())
    }
    fn u16(&mut self) -> Result<u16, MidiError> {
        Ok(u16::from_be_bytes(
            self.take(2)?
                .try_into()
                .map_err(|_| MidiError::UnexpectedEnd)?,
        ))
    }
    fn u32(&mut self) -> Result<u32, MidiError> {
        Ok(u32::from_be_bytes(
            self.take(4)?
                .try_into()
                .map_err(|_| MidiError::UnexpectedEnd)?,
        ))
    }
    fn is_empty(&self) -> bool {
        self.offset == self.bytes.len()
    }
}
