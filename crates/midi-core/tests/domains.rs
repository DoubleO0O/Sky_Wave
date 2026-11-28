use midi_core::{MidiEvent, MidiEventKind, Position, Sample, Tick, TimeDivision};

#[test]
fn event_positions_cover_tick_sample_and_musical_domains() {
    let event = MidiEvent::note_on(Tick(480), 0, 60, 100).unwrap();
    assert_eq!(event.position(), Position::Ticks(Tick(480)));
    let sysex = MidiEvent::sysex(0, vec![0xf0, 1, 2, 0xf7]).unwrap();
    assert!(matches!(sysex.kind, MidiEventKind::SysEx(ref bytes) if bytes == &[0xf0, 1, 2, 0xf7]));
    assert_eq!(Sample::from(10).get(), 10);
}

#[test]
fn preserves_smpte_division_bytes() {
    let track = [0, 0xff, 0x2f, 0];
    let mut bytes = vec![
        b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 0, 0, 1, 0xe7, 40, b'M', b'T', b'r', b'k',
    ];
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&track);
    let file = midi_core::parse_smf(&bytes).unwrap();
    assert_eq!(
        file.division,
        TimeDivision::Smpte {
            frames_per_second: -25,
            ticks_per_frame: 40
        }
    );
    assert_eq!(file.to_bytes().unwrap(), bytes);
}
