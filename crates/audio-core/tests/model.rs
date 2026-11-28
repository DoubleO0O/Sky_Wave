use audio_core::{AudioError, PcmBuffer};

#[test]
fn rejects_invalid_pcm_shapes() {
    assert!(matches!(
        PcmBuffer::new(0, 2, vec![]),
        Err(AudioError::InvalidSampleRate)
    ));
    assert!(matches!(
        PcmBuffer::new(48_000, 0, vec![]),
        Err(AudioError::ZeroChannels)
    ));
    assert!(matches!(
        PcmBuffer::new(48_000, 2, vec![0.0]),
        Err(AudioError::MismatchedLength { .. })
    ));
}
