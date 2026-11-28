use audio_core::{
    AudioConfig, AudioDevice, AudioError, AudioStream, DummyAudioDevice, StreamState,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn config() -> AudioConfig {
    AudioConfig::new(48_000, 2, 128).unwrap()
}

#[test]
fn starts_and_completes_requested_callbacks() {
    let mut stream = DummyAudioDevice::available().open(config()).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let callback_calls = Arc::clone(&calls);
    stream
        .start(Box::new(move |buffer| {
            callback_calls.fetch_add(1, Ordering::SeqCst);
            assert_eq!(buffer.len(), 256);
            buffer.fill(0.25);
        }))
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(stream.state(), StreamState::Running);
    assert_eq!(stream.completed_callbacks(), 1);
}

#[test]
fn stop_is_idempotent_and_cleans_up_callback_ownership() {
    let mut stream = DummyAudioDevice::available().open(config()).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let callback_calls = Arc::clone(&calls);
    stream
        .start(Box::new(move |_| {
            callback_calls.fetch_add(1, Ordering::SeqCst);
        }))
        .unwrap();
    stream.stop().unwrap();
    stream.stop().unwrap();
    assert_eq!(stream.state(), StreamState::Stopped);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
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
    stream.start(Box::new(|_| {})).unwrap();
    assert!(matches!(
        stream.start(Box::new(|_| {})),
        Err(AudioError::AlreadyRunning)
    ));
}

#[test]
fn rejects_buffer_length_overflow() {
    let requested = AudioConfig::new(48_000, u16::MAX, usize::MAX).unwrap();
    let mut stream = DummyAudioDevice::available().open(requested).unwrap();
    assert!(matches!(
        stream.start(Box::new(|_| {})),
        Err(AudioError::InvalidBufferPeriod)
    ));
    assert_eq!(stream.state(), StreamState::Stopped);
    assert!(!stream.callback_is_owned());
}

#[test]
fn reports_buffer_allocation_failure() {
    let requested = AudioConfig::new(48_000, 1, usize::MAX).unwrap();
    let mut stream = DummyAudioDevice::available().open(requested).unwrap();
    assert!(matches!(
        stream.start(Box::new(|_| {})),
        Err(AudioError::BufferAllocationFailed)
    ));
    assert_eq!(stream.state(), StreamState::Stopped);
    assert!(!stream.callback_is_owned());
}

#[test]
fn owns_callback_until_stop_and_drops_it() {
    struct DropProbe(Arc<AtomicUsize>);

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    let drops = Arc::new(AtomicUsize::new(0));
    let mut stream = DummyAudioDevice::available().open(config()).unwrap();
    let probe = DropProbe(Arc::clone(&drops));
    stream
        .start(Box::new(move |_| {
            let _ = &probe;
        }))
        .unwrap();

    assert!(stream.callback_is_owned());
    assert_eq!(drops.load(Ordering::SeqCst), 0);

    stream.stop().unwrap();

    assert!(!stream.callback_is_owned());
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn callback_panic_cleans_up_stream_state() {
    let mut stream = DummyAudioDevice::available().open(config()).unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        stream
            .start(Box::new(|_| panic!("callback failure")))
            .unwrap();
    }));

    assert!(result.is_err());
    assert_eq!(stream.state(), StreamState::Stopped);
    assert!(!stream.callback_is_owned());
    assert_eq!(stream.completed_callbacks(), 0);
    stream.start(Box::new(|_| {})).unwrap();
}
