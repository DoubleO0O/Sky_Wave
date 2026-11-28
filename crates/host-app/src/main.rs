use std::{env, fs, path::PathBuf};
fn main() {
    let args: Vec<_> = env::args().collect();
    if args.len() == 3 && args[1] == "render-test" {
        let p = PathBuf::from(&args[2]);
        let source = audio_core::PcmBuffer::new(
            48_000,
            1,
            (0..48_000)
                .map(|i| (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin() * 0.25)
                .collect(),
        )
        .unwrap();
        let clip = project_core::Clip::new(
            "test",
            0,
            0,
            source.frames(),
            1.0,
            project_core::ChannelMapping::MonoToMono,
        )
        .unwrap();
        let mut samples = vec![0.0; source.frames()];
        clip.render_into(&source, &mut samples, 0).unwrap();
        let bytes = host_app::write_wav_f32(48_000, 1, &samples).unwrap();
        fs::write(&p, bytes).unwrap();
        println!("{}", p.display());
    } else {
        eprintln!("usage: host-app render-test <output.wav>");
    }
}
