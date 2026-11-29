//! Honest, dependency-free plugin boundary types.
//!
//! This crate intentionally does not load or process VST binaries. It defines the
//! control-plane contract needed by a future Windows/VST3 adapter and preserves
//! state when the runtime is unavailable.

use std::{fmt, path::Path};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginArchitecture {
    WindowsX64,
    WindowsArm64,
    MacArm64,
    MacX64,
    LinuxX64,
    Unknown(String),
}

impl PluginArchitecture {
    pub fn as_str(&self) -> &str {
        match self {
            Self::WindowsX64 => "windows_x64",
            Self::WindowsArm64 => "windows_arm64",
            Self::MacArm64 => "mac_arm64",
            Self::MacX64 => "mac_x64",
            Self::LinuxX64 => "linux_x64",
            Self::Unknown(value) => value,
        }
    }

    pub fn parse(value: impl Into<String>) -> Self {
        let value = value.into();
        match value.as_str() {
            "windows_x64" => Self::WindowsX64,
            "windows_arm64" => Self::WindowsArm64,
            "mac_arm64" => Self::MacArm64,
            "mac_x64" => Self::MacX64,
            "linux_x64" => Self::LinuxX64,
            _ => Self::Unknown(value),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginIdentity {
    vendor: String,
    name: String,
    version: String,
    uid: String,
}

impl PluginIdentity {
    pub fn new(
        vendor: impl Into<String>,
        name: impl Into<String>,
        version: impl Into<String>,
        uid: impl Into<String>,
    ) -> Self {
        Self {
            vendor: vendor.into(),
            name: name.into(),
            version: version.into(),
            uid: uid.into(),
        }
    }

    pub fn vendor(&self) -> &str {
        &self.vendor
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn uid(&self) -> &str {
        &self.uid
    }

    fn validate(&self) -> Result<(), PluginError> {
        if [&self.vendor, &self.name, &self.version, &self.uid]
            .iter()
            .any(|value| value.trim().is_empty())
        {
            return Err(PluginError::InvalidIdentifier);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginBus {
    name: String,
    inputs: u16,
    outputs: u16,
}

impl PluginBus {
    pub fn new(name: impl Into<String>, inputs: u16, outputs: u16) -> Result<Self, PluginError> {
        let name = name.into();
        if name.trim().is_empty() || (inputs == 0 && outputs == 0) {
            return Err(PluginError::InvalidBus);
        }
        Ok(Self {
            name,
            inputs,
            outputs,
        })
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn inputs(&self) -> u16 {
        self.inputs
    }
    pub fn outputs(&self) -> u16 {
        self.outputs
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginParameter {
    id: String,
    value: f32,
}

impl PluginParameter {
    pub fn new(id: impl Into<String>, value: f32) -> Result<Self, PluginError> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(PluginError::InvalidIdentifier);
        }
        if !value.is_finite() {
            return Err(PluginError::NonFiniteParameter { id });
        }
        Ok(Self { id, value })
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn value(&self) -> f32 {
        self.value
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginState {
    opaque_data: Vec<u8>,
    parameters: Vec<PluginParameter>,
}

impl PluginState {
    pub fn new(
        opaque_data: Vec<u8>,
        parameters: Vec<PluginParameter>,
    ) -> Result<Self, PluginError> {
        let mut ids = std::collections::BTreeSet::new();
        for parameter in &parameters {
            if !ids.insert(parameter.id()) {
                return Err(PluginError::DuplicateParameter {
                    id: parameter.id().into(),
                });
            }
        }
        Ok(Self {
            opaque_data,
            parameters,
        })
    }
    pub fn opaque_data(&self) -> &[u8] {
        &self.opaque_data
    }
    pub fn parameters(&self) -> &[PluginParameter] {
        &self.parameters
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginAvailability {
    Available,
    Unavailable(String),
    ScanFailed(String),
    UnsupportedArchitecture,
}

impl PluginAvailability {
    pub fn as_tag(&self) -> String {
        match self {
            Self::Available => "available".into(),
            Self::Unavailable(reason) => format!("unavailable:{reason}"),
            Self::ScanFailed(reason) => format!("scan_failed:{reason}"),
            Self::UnsupportedArchitecture => "unsupported_architecture".into(),
        }
    }

    pub fn from_tag(tag: &str) -> Result<Self, PluginError> {
        let availability = if tag == "available" {
            Self::Available
        } else if let Some(reason) = tag.strip_prefix("unavailable:") {
            Self::Unavailable(reason.into())
        } else if let Some(reason) = tag.strip_prefix("scan_failed:") {
            Self::ScanFailed(reason.into())
        } else if tag == "unsupported_architecture" {
            Self::UnsupportedArchitecture
        } else {
            return Err(PluginError::InvalidAvailabilityTag { tag: tag.into() });
        };
        availability.validate()?;
        Ok(availability)
    }

    pub fn validate(&self) -> Result<(), PluginError> {
        match self {
            Self::Unavailable(reason) | Self::ScanFailed(reason) if reason.trim().is_empty() => {
                Err(PluginError::InvalidAvailabilityReason)
            }
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginHostMode {
    ScanOnly,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginDescriptor {
    identity: PluginIdentity,
    architecture: PluginArchitecture,
    buses: Vec<PluginBus>,
    parameters: Vec<PluginParameter>,
    latency_frames: usize,
}

impl PluginDescriptor {
    pub fn new(
        identity: PluginIdentity,
        architecture: PluginArchitecture,
        buses: Vec<PluginBus>,
        parameters: Vec<PluginParameter>,
        latency_frames: usize,
    ) -> Result<Self, PluginError> {
        identity.validate()?;
        let mut names = std::collections::BTreeSet::new();
        for bus in &buses {
            if !names.insert(bus.name()) {
                return Err(PluginError::DuplicateBus {
                    name: bus.name().into(),
                });
            }
        }
        PluginState::new(Vec::new(), parameters.clone())?;
        Ok(Self {
            identity,
            architecture,
            buses,
            parameters,
            latency_frames,
        })
    }
    pub fn identity(&self) -> &PluginIdentity {
        &self.identity
    }
    pub fn architecture(&self) -> &PluginArchitecture {
        &self.architecture
    }
    pub fn buses(&self) -> &[PluginBus] {
        &self.buses
    }
    pub fn parameters(&self) -> &[PluginParameter] {
        &self.parameters
    }
    pub fn latency_frames(&self) -> usize {
        self.latency_frames
    }
    pub fn host_mode(&self) -> PluginHostMode {
        PluginHostMode::ScanOnly
    }
    pub fn validate_for(&self, expected: PluginArchitecture) -> Result<(), PluginError> {
        if self.architecture != expected {
            return Err(PluginError::UnsupportedArchitecture {
                found: self.architecture.clone(),
                expected,
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginSnapshot {
    descriptor: PluginDescriptor,
    availability: PluginAvailability,
    state: PluginState,
}

impl PluginSnapshot {
    pub fn new(
        descriptor: PluginDescriptor,
        availability: PluginAvailability,
        state: PluginState,
    ) -> Result<Self, PluginError> {
        let snapshot = Self {
            descriptor,
            availability,
            state,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }

    pub fn validate(&self) -> Result<(), PluginError> {
        self.availability.validate()?;
        if matches!(self.availability, PluginAvailability::Available)
            && matches!(
                self.descriptor.architecture(),
                PluginArchitecture::Unknown(_)
            )
        {
            return Err(PluginError::AvailableOnUnknownArchitecture);
        }
        let declared = self
            .descriptor
            .parameters()
            .iter()
            .map(|parameter| parameter.id())
            .collect::<std::collections::BTreeSet<_>>();
        for parameter in self.state.parameters() {
            if !declared.contains(parameter.id()) {
                return Err(PluginError::StateParameterNotDeclared {
                    id: parameter.id().into(),
                });
            }
        }
        Ok(())
    }
    pub fn descriptor(&self) -> &PluginDescriptor {
        &self.descriptor
    }
    pub fn availability(&self) -> &PluginAvailability {
        &self.availability
    }
    pub fn state(&self) -> &PluginState {
        &self.state
    }
}

pub trait PluginInstance {
    fn descriptor(&self) -> &PluginDescriptor;
    fn state(&self) -> &PluginState;
    fn set_state(&mut self, state: PluginState) -> Result<(), PluginError>;
    fn process(&mut self, _audio: &mut [f32]) -> Result<(), PluginError> {
        Err(PluginError::ProcessingUnavailable)
    }
}

pub trait PluginView {
    fn open(&mut self) -> Result<(), PluginError>;
    fn close(&mut self);
}

#[derive(Debug, Clone)]
pub struct PluginScanner {
    expected_architecture: PluginArchitecture,
}

impl PluginScanner {
    pub fn new(expected_architecture: PluginArchitecture) -> Self {
        Self {
            expected_architecture,
        }
    }

    pub fn scan(&self, path: impl AsRef<Path>) -> Result<PluginDescriptor, PluginError> {
        let path = path.as_ref();
        if !path.exists() {
            return Err(PluginError::ScanFailed(format!(
                "plugin path does not exist: {}",
                path.display()
            )));
        }
        let _ = &self.expected_architecture;
        Err(PluginError::RuntimeUnavailable)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginError {
    InvalidIdentifier,
    InvalidBus,
    DuplicateBus {
        name: String,
    },
    DuplicateParameter {
        id: String,
    },
    NonFiniteParameter {
        id: String,
    },
    UnsupportedArchitecture {
        found: PluginArchitecture,
        expected: PluginArchitecture,
    },
    ScanFailed(String),
    RuntimeUnavailable,
    InvalidAvailabilityReason,
    AvailableOnUnknownArchitecture,
    StateParameterNotDeclared {
        id: String,
    },
    InvalidAvailabilityTag {
        tag: String,
    },
    ProcessingUnavailable,
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for PluginError {}
