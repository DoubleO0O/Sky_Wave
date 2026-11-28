pub fn write_wav_f32(sample_rate: u32, channels: u16, samples: &[f32]) -> Result<Vec<u8>, String> {
    if sample_rate == 0 || channels == 0 {
        return Err("unsupported format".into());
    }
    if samples.len() % channels as usize != 0 {
        return Err("unsupported format".into());
    }
    let data_len = (samples.len() * 4) as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&sample_rate.to_le_bytes());
    let rate = sample_rate as u32 * channels as u32 * 4;
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(channels as u16 * 4).to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes())
    }
    Ok(b)
}
