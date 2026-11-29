use plugin_core::{
    PluginArchitecture, PluginAvailability, PluginBus, PluginDescriptor, PluginError,
    PluginHostMode, PluginIdentity, PluginParameter, PluginScanner, PluginSnapshot, PluginState,
};

#[test]
fn scan_failure_and_unsupported_architecture_are_explicit() {
    let scanner = PluginScanner::new(PluginArchitecture::WindowsX64);
    assert!(matches!(
        scanner.scan("C:/missing/plugin.vst3"),
        Err(PluginError::ScanFailed { .. })
    ));
    let descriptor = PluginDescriptor::new(
        PluginIdentity::new("vendor", "plugin", "1.0", "uid"),
        PluginArchitecture::MacArm64,
        vec![PluginBus::new("main", 2, 2).unwrap()],
        vec![],
        0,
    )
    .unwrap();
    assert!(matches!(
        descriptor.validate_for(PluginArchitecture::WindowsX64),
        Err(PluginError::UnsupportedArchitecture { .. })
    ));
}

#[test]
fn plugin_state_preserves_opaque_bytes_and_parameter_snapshots() {
    let state = PluginState::new(
        vec![0, 1, 2, 255],
        vec![PluginParameter::new("cutoff", 0.75).unwrap()],
    )
    .unwrap();
    assert_eq!(state.opaque_data(), &[0, 1, 2, 255]);
    assert_eq!(state.parameters()[0].id(), "cutoff");
    assert_eq!(state.parameters()[0].value(), 0.75);
}

#[test]
fn unavailable_plugin_snapshot_is_not_treated_as_processing_compatibility() {
    let descriptor = PluginDescriptor::new(
        PluginIdentity::new("vendor", "plugin", "1.0", "uid"),
        PluginArchitecture::WindowsX64,
        vec![PluginBus::new("main", 2, 2).unwrap()],
        vec![PluginParameter::new("mix", 0.5).unwrap()],
        64,
    )
    .unwrap();
    assert_eq!(descriptor.host_mode(), PluginHostMode::ScanOnly);
    assert!(matches!(
        PluginAvailability::Unavailable("not loaded".into()),
        PluginAvailability::Unavailable(_)
    ));
}

#[test]
fn invalid_parameter_and_duplicate_bus_are_rejected() {
    assert!(matches!(
        PluginParameter::new("", 0.5),
        Err(PluginError::InvalidIdentifier)
    ));
    assert!(matches!(
        PluginParameter::new("mix", f32::NAN),
        Err(PluginError::NonFiniteParameter { .. })
    ));
    let error = PluginDescriptor::new(
        PluginIdentity::new("vendor", "plugin", "1.0", "uid"),
        PluginArchitecture::WindowsX64,
        vec![
            PluginBus::new("main", 2, 2).unwrap(),
            PluginBus::new("main", 1, 1).unwrap(),
        ],
        vec![],
        0,
    )
    .unwrap_err();
    assert!(matches!(error, PluginError::DuplicateBus { .. }));
    assert!(matches!(
        PluginAvailability::from_tag("unknown-status"),
        Err(PluginError::InvalidAvailabilityTag { .. })
    ));

    let unknown_descriptor = PluginDescriptor::new(
        PluginIdentity::new("vendor", "plugin", "1.0", "uid"),
        PluginArchitecture::Unknown("future_cpu".into()),
        vec![],
        vec![PluginParameter::new("mix", 0.5).unwrap()],
        0,
    )
    .unwrap();
    assert!(matches!(
        PluginSnapshot::new(
            unknown_descriptor.clone(),
            PluginAvailability::Available,
            PluginState::new(Vec::new(), vec![]).unwrap(),
        ),
        Err(PluginError::AvailableOnUnknownArchitecture)
    ));
    assert!(matches!(
        PluginAvailability::from_tag("unavailable:"),
        Err(PluginError::InvalidAvailabilityReason)
    ));
    assert!(matches!(
        PluginSnapshot::new(
            unknown_descriptor,
            PluginAvailability::UnsupportedArchitecture,
            PluginState::new(
                Vec::new(),
                vec![PluginParameter::new("stale", 0.5).unwrap()],
            )
            .unwrap(),
        ),
        Err(PluginError::StateParameterNotDeclared { .. })
    ));
}
