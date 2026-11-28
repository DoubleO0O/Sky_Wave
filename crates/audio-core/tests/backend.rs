use audio_core::{
    AudioConfig, AudioDevice, AudioError, AudioStream, DummyAudioDevice, StreamState,
};

fn config() -> AudioConfig {
    AudioConfig::new(48_000, 2, 128).unwrap()
}

#[test]
fn starts_and_completes_requested_callbacks() {
    let mut stream = DummyAudioDevice::available().open(config()).unwrap();
    let mut calls = 0;
    stream
        .start(&mut |buffer| {
            calls += 1;
            assert_eq!(buffer.len(), 256);
            buffer.fill(0.25);
        })
        .unwrap();
    assert_eq!(calls, 1);
    assert_eq!(stream.state(), StreamState::Running);
    assert_eq!(stream.completed_callbacks(), 1);
}

#[test]
fn stop_is_idempotent_and_cleans_up_callback_ownership() {
    let mut stream = DummyAudioDevice::available().open(config()).unwrap();
    let mut calls = 0;
    stream.start(&mut |_| calls += 1).unwrap();
    stream.stop().unwrap();
    stream.stop().unwrap();
    assert_eq!(stream.state(), StreamState::Stopped);
    assert_eq!(calls, 1);
    assert_eq!(stream.callback_is_owned(), false);
}

#[test]
fn unavailable_device_is_reported() {
    assert!(matches!(
        DummyAudioDevice::unavailable().open(config()),
        Err(AudioError::DeviceUnavailable)
    ));
}

#[test]
fn buffer_period_is_negotiated_to_supported_period() {
    let requested = AudioConfig::new(48_000, 2, 100).unwrap();
    let stream = DummyAudioDevice::available().open(requested).unwrap();
    assert_eq!(stream.config().buffer_period_frames(), 128);
}

#[test]
fn start_requires_stopped_stream() {
    let mut stream = DummyAudioDevice::available().open(config()).unwrap();
    stream.start(&mut |_| {}).unwrap();
    assert!(matches!(
        stream.start(&mut |_| {}),
        Err(AudioError::AlreadyRunning)
    ));
}
