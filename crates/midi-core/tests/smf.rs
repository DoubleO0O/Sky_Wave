use midi_core::{parse_smf, MidiEventKind, MidiFile, MidiTrack, SmfFormat, Tick, TimeDivision};

#[test]
fn parses_and_writes_supported_type_zero_events() {
    let bytes = [
        b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 0, 0, 1, 1, 0, b'M', b'T', b'r', b'k', 0, 0, 0, 27,
        0, 0x90, 60, 100, 0x81, 0x70, 0xFF, 0x51, 3, 0x07, 0xA1, 0x20, 0, 0xC0, 5, 0, 0xB0, 7, 100,
        0, 0x80, 60, 0, 0, 0xFF, 0x2F, 0,
    ];
    let file = parse_smf(&bytes).expect("valid SMF");
    assert_eq!(file.format, SmfFormat::Type0);
    assert_eq!(file.division, TimeDivision::Ppqn(256));
    assert_eq!(file.tracks[0].events.len(), 5);
    assert!(matches!(
        file.tracks[0].events[0].kind,
        MidiEventKind::NoteOn { .. }
    ));
    assert!(matches!(
        file.tracks[0].events[1].kind,
        MidiEventKind::Tempo { .. }
    ));
    let canonical = MidiFile::new(
        SmfFormat::Type0,
        TimeDivision::Ppqn(256),
        vec![MidiTrack::new(file.tracks[0].events.clone()).unwrap()],
    )
    .unwrap();
    let encoded = canonical.to_bytes().unwrap();
    assert_eq!(encoded, bytes);
}

#[test]
fn rejects_malformed_smf_bytes() {
    for bytes in [
        b"".as_slice(),
        b"MThd\0\0\0\x05\0\0\0\x01\x01\0".as_slice(),
        b"MThd\0\0\0\x06\0\x02\0\x01\x01\0MTrk\0\0\0\0".as_slice(),
        b"MThd\0\0\0\x06\0\0\0\x01\x01\0MTrk\0\0\0\x02\0\x90".as_slice(),
    ] {
        assert!(
            parse_smf(bytes).is_err(),
            "accepted malformed bytes: {bytes:?}"
        );
    }
}

#[test]
fn exposes_tick_domain() {
    let tick = Tick::from(480_u64);
    assert_eq!(tick.get(), 480);
}
