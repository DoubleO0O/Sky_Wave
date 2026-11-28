use host_app::write_wav_f32;

#[test]
fn wav_header_and_data_are_consistent() {
    let bytes = write_wav_f32(48_000, 1, &[0.25, -0.5]).unwrap();
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    assert_eq!(&bytes[12..16], b"fmt ");
    assert_eq!(&bytes[36..40], b"data");
    assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 8);
    assert_eq!(bytes.len(), 44 + 8);
    assert_eq!(f32::from_le_bytes(bytes[44..48].try_into().unwrap()), 0.25);
}
