/// Stable identity for the audio domain crate.
pub const fn crate_name() -> &'static str {
    "audio-core"
}

#[cfg(test)]
mod tests {
    use super::crate_name;

    #[test]
    fn smoke_audio_core_has_expected_identity() {
        assert_eq!(crate_name(), "audio-core");
    }
}
