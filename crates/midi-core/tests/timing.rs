use midi_core::{
    MidiEvent, MidiFile, MidiTrack, SmfFormat, TempoChange, TempoMap, Tick, TimeDivision,
};

#[test]
fn tempo_map_converts_ticks_and_samples() {
    let track = MidiTrack::new(vec![MidiEvent::tempo(480, 250_000).unwrap()]).unwrap();
    let file = MidiFile::new(SmfFormat::Type0, TimeDivision::Ppqn(480), vec![track]).unwrap();
    let map = TempoMap::from_file(&file, 48_000).unwrap();
    assert_eq!(map.ticks_to_samples(Tick(480)).unwrap().get(), 24_000);
    assert_eq!(map.ticks_to_samples(Tick(960)).unwrap().get(), 36_000);
    assert_eq!(map.samples_to_ticks(36_000.into()).unwrap(), Tick(960));
}

#[test]
fn tempo_map_uses_default_tempo_and_replaces_same_tick_changes() {
    let map = TempoMap::new(
        480,
        48_000,
        vec![
            TempoChange::new(Tick(0), 600_000),
            TempoChange::new(Tick(480), 300_000),
            TempoChange::new(Tick(480), 250_000),
        ],
    )
    .unwrap();
    assert_eq!(map.ticks_to_samples(Tick(480)).unwrap().get(), 28_800);
    assert_eq!(map.changes().len(), 2);
}
