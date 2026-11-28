use midi_core::{MeterChange, MeterMap, MusicalPosition, Tick};

#[test]
fn meter_map_roundtrips_basic_musical_positions() {
    let map = MeterMap::new(480, vec![MeterChange::new(Tick(0), 4, 4).unwrap()]).unwrap();
    assert_eq!(map.position_at(Tick(0)), MusicalPosition::new(1, 1, 0));
    assert_eq!(map.position_at(Tick(480)), MusicalPosition::new(1, 2, 0));
    assert_eq!(map.position_at(Tick(1_920)), MusicalPosition::new(2, 1, 0));
    assert_eq!(
        map.tick_at(MusicalPosition::new(2, 1, 0)),
        Some(Tick(1_920))
    );
}
