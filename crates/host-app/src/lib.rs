pub fn write_wav_f32(sample_rate: u32, channels: u16, samples: &[f32]) -> Result<Vec<u8>, String> {
    let channels_usize = channels as usize;
    let data_len = samples
        .len()
        .checked_mul(4)
        .filter(|_| sample_rate != 0 && channels != 0 && samples.len() % channels_usize == 0)
        .ok_or_else(|| "unsupported format".to_string())?;
    let data_len_u32 = u32::try_from(data_len).map_err(|_| "unsupported format".to_string())?;
    let riff_len = 36u32
        .checked_add(data_len_u32)
        .ok_or_else(|| "unsupported format".to_string())?;
    let byte_rate = sample_rate
        .checked_mul(u32::from(channels))
        .and_then(|v| v.checked_mul(4))
        .ok_or_else(|| "unsupported format".to_string())?;
    let block_align = channels
        .checked_mul(4)
        .ok_or_else(|| "unsupported format".to_string())?;
    let mut b = Vec::with_capacity(44 + data_len);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&riff_len.to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&sample_rate.to_le_bytes());
    b.extend_from_slice(&byte_rate.to_le_bytes());
    b.extend_from_slice(&block_align.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len_u32.to_le_bytes());
    for sample in samples {
        b.extend_from_slice(&sample.to_le_bytes());
    }
    Ok(b)
}
