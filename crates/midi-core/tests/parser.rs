use midi_core::{parse_smf, MidiEventKind, SmfFormat};

#[test]
fn parses_running_status_and_normalizes_zero_velocity_note_off() {
    let track = [0, 0x90, 60, 100, 0, 62, 110, 0, 64, 0, 0, 0xff, 0x2f, 0];
    let mut bytes = vec![
        b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 0, 0, 1, 0, 96, b'M', b'T', b'r', b'k',
    ];
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&track);
    let file = parse_smf(&bytes).unwrap();
    assert!(matches!(
        file.tracks[0].events[1].kind,
        MidiEventKind::NoteOn { note: 62, .. }
    ));
    assert!(matches!(
        file.tracks[0].events[2].kind,
        MidiEventKind::NoteOff {
            note: 64,
            velocity: 0,
            ..
        }
    ));
}

#[test]
fn parses_sysex_and_type_one_tracks() {
    let track = [0, 0xf0, 3, 1, 2, 0xf7, 0, 0xff, 0x2f, 0];
    let mut bytes = vec![b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 1, 0, 2, 1, 224];
    for _ in 0..2 {
        bytes.extend_from_slice(b"MTrk");
        bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&track);
    }
    let file = parse_smf(&bytes).unwrap();
    assert_eq!(file.format, SmfFormat::Type1);
    assert_eq!(file.tracks.len(), 2);
    assert!(
        matches!(file.tracks[0].events[0].kind, MidiEventKind::SysEx(ref data) if data == &[1, 2, 0xf7])
    );
    assert_eq!(file.to_bytes().unwrap(), bytes);
}

#[test]
fn rejects_data_without_running_status_and_noncanonical_vlq() {
    for track in [
        vec![0, 60, 100, 0, 0xff, 0x2f, 0],
        vec![0x80, 0, 0xff, 0x2f, 0],
    ] {
        let mut bytes = vec![
            b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 0, 0, 1, 0, 96, b'M', b'T', b'r', b'k',
        ];
        bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&track);
        assert!(parse_smf(&bytes).is_err());
    }
}
