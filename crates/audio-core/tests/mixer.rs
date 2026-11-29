use audio_core::{
    AutomationInterpolation, AutomationLane, AutomationPoint, ChannelMap, CompressorSettings,
    MixerError, MixerGraph, NodeRef, Parameter, TrackInput,
};

#[test]
fn automation_is_frame_accurate_with_documented_linear_interpolation() {
    let lane = AutomationLane::new(
        AutomationInterpolation::Linear,
        vec![AutomationPoint::new(0, 0.0), AutomationPoint::new(4, 1.0)],
    )
    .unwrap();

    assert_eq!(lane.value_at(0), 0.0);
    assert_eq!(lane.value_at(2), 0.5);
    assert_eq!(lane.value_at(4), 1.0);
    assert_eq!(lane.value_at(99), 1.0);
}

#[test]
fn graph_rejects_cycles_and_channel_map_mismatches() {
    let mut graph = MixerGraph::new(48_000, 2).unwrap();
    let first = graph.add_bus("first", 2).unwrap();
    let second = graph.add_bus("second", 2).unwrap();

    graph
        .connect(first, second, ChannelMap::identity(2).unwrap())
        .unwrap();
    graph
        .connect(second, first, ChannelMap::identity(2).unwrap())
        .unwrap();
    assert!(matches!(
        graph.validate(),
        Err(MixerError::CycleDetected { .. })
    ));

    let mut graph = MixerGraph::new(48_000, 2).unwrap();
    let mono = graph.add_track("mono", 1).unwrap();
    let stereo_bus = graph.add_bus("stereo", 2).unwrap();
    let error = graph
        .connect(mono, stereo_bus, ChannelMap::identity(1).unwrap())
        .unwrap_err();
    assert!(matches!(error, MixerError::InvalidChannelMap { .. }));
}

#[test]
fn sidechain_compression_uses_detector_without_leaking_detector_audio() {
    let mut graph = MixerGraph::new(48_000, 1).unwrap();
    let target = graph.add_track("target", 1).unwrap();
    let detector = graph.add_track("detector", 1).unwrap();
    graph
        .connect(target, graph.master(), ChannelMap::identity(1).unwrap())
        .unwrap();
    graph
        .connect_sidechain(detector, target, ChannelMap::identity(1).unwrap())
        .unwrap();
    graph
        .set_compressor(target, CompressorSettings::new(0.25, 4.0, 1.0).unwrap())
        .unwrap();

    let target_audio = audio_core::PcmBuffer::new(48_000, 1, vec![0.8, 0.8, 0.8, 0.8]).unwrap();
    let silent_detector = audio_core::PcmBuffer::new(48_000, 1, vec![0.0; 4]).unwrap();
    let loud_detector = audio_core::PcmBuffer::new(48_000, 1, vec![1.0; 4]).unwrap();

    let uncompressed = graph
        .render(
            &[
                TrackInput::new(target, &target_audio),
                TrackInput::new(detector, &silent_detector),
            ],
            4,
        )
        .unwrap();
    let compressed = graph
        .render(
            &[
                TrackInput::new(target, &target_audio),
                TrackInput::new(detector, &loud_detector),
            ],
            4,
        )
        .unwrap();

    assert_eq!(uncompressed.samples(), &[0.8, 0.8, 0.8, 0.8]);
    assert_eq!(compressed.samples(), &[0.35, 0.35, 0.35, 0.35]);
}

#[test]
fn gain_automation_and_latency_metadata_are_deterministic() {
    let mut graph = MixerGraph::new(48_000, 1).unwrap();
    let track = graph.add_track("track", 1).unwrap();
    graph
        .connect(track, graph.master(), ChannelMap::identity(1).unwrap())
        .unwrap();
    graph
        .set_automation(
            track,
            Parameter::GainDb,
            Some(
                AutomationLane::new(
                    AutomationInterpolation::Linear,
                    vec![AutomationPoint::new(0, 0.0), AutomationPoint::new(3, -6.0)],
                )
                .unwrap(),
            ),
        )
        .unwrap();
    graph.set_latency(track, 12).unwrap();

    let input = audio_core::PcmBuffer::new(48_000, 1, vec![1.0; 4]).unwrap();
    let output = graph.render(&[TrackInput::new(track, &input)], 4).unwrap();

    assert_eq!(output.samples()[0], 1.0);
    assert!((output.samples()[3] - 0.5011872).abs() < 0.000001);
    assert_eq!(graph.latency_metadata().unwrap().reported_frames(), 12);
    assert!(!graph
        .latency_metadata()
        .unwrap()
        .compensation_is_implemented());
}

#[test]
fn node_refs_remain_typed_at_the_route_boundary() {
    let mut graph = MixerGraph::new(48_000, 2).unwrap();
    let track = graph.add_track("track", 2).unwrap();
    assert!(matches!(NodeRef::from(track), NodeRef::Track(_)));
}

#[test]
fn soloing_a_track_keeps_master_and_soloed_signal_audible() {
    let mut graph = MixerGraph::new(48_000, 1).unwrap();
    let soloed = graph.add_track("soloed", 1).unwrap();
    let other = graph.add_track("other", 1).unwrap();
    graph
        .connect(soloed, graph.master(), ChannelMap::identity(1).unwrap())
        .unwrap();
    graph
        .connect(other, graph.master(), ChannelMap::identity(1).unwrap())
        .unwrap();
    graph.set_solo(soloed, true).unwrap();

    let solo_audio = audio_core::PcmBuffer::new(48_000, 1, vec![0.75; 2]).unwrap();
    let other_audio = audio_core::PcmBuffer::new(48_000, 1, vec![0.25; 2]).unwrap();
    let output = graph
        .render(
            &[
                TrackInput::new(soloed, &solo_audio),
                TrackInput::new(other, &other_audio),
            ],
            2,
        )
        .unwrap();
    assert_eq!(output.samples(), &[0.75, 0.75]);
}

#[test]
fn render_rejects_frame_count_and_position_overflow() {
    let graph = MixerGraph::new(48_000, 1).unwrap();
    assert!(matches!(
        graph.render(&[], usize::MAX),
        Err(MixerError::RenderBufferSizeOverflow { .. })
    ));
    assert!(matches!(
        graph.render_from(&[], u64::MAX, 2),
        Err(MixerError::FramePositionOverflow { .. })
    ));
}

#[test]
fn latency_metadata_rejects_cycles_and_ignores_sidechain_only_paths() {
    let mut graph = MixerGraph::new(48_000, 1).unwrap();
    let target = graph.add_track("target", 1).unwrap();
    let detector = graph.add_track("detector", 1).unwrap();
    graph
        .connect(target, graph.master(), ChannelMap::identity(1).unwrap())
        .unwrap();
    graph
        .connect_sidechain(detector, target, ChannelMap::identity(1).unwrap())
        .unwrap();
    graph.set_latency(detector, 99).unwrap();
    graph.set_latency(target, 3).unwrap();
    assert_eq!(graph.latency_metadata().unwrap().reported_frames(), 3);

    graph
        .connect(target, detector, ChannelMap::identity(1).unwrap())
        .unwrap();
    assert!(matches!(
        graph.latency_metadata(),
        Err(MixerError::CycleDetected { .. })
    ));
}

#[test]
fn mono_pan_and_non_finite_input_are_rejected_explicitly() {
    let mut graph = MixerGraph::new(48_000, 1).unwrap();
    let track = graph.add_track("mono", 1).unwrap();
    assert!(matches!(
        graph.set_pan(track, 0.5),
        Err(MixerError::PanUnsupportedChannels { channels: 1 })
    ));
    graph
        .connect(track, graph.master(), ChannelMap::identity(1).unwrap())
        .unwrap();
    let invalid = audio_core::PcmBuffer::new(48_000, 1, vec![f32::NAN]).unwrap();
    assert!(matches!(
        graph.render(&[TrackInput::new(track, &invalid)], 1),
        Err(MixerError::NonFiniteInput { track: _ })
    ));
}
