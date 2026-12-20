//! Core domain models, typed errors, configuration/application-data paths,
//! shell-free subprocess execution, and backend trait contracts for OnlyFox.
//!
//! This crate has zero GUI, D-Bus, or distribution-specific dependencies.

pub mod error;
pub mod exec;
pub mod installation;
pub mod package;
pub mod paths;

pub use error::{BackendError, CoreError, ExecError, PathError, Result};
pub use exec::{CommandOutput, CommandSpec, ProcessRunner, StdProcessRunner};
pub use installation::{
    ApplicationIni, DetectionConfidence, DetectionDiagnostic, DiagnosticSeverity, FirefoxChannel,
    InstallSource, Installation, InstallationHealth, InstallationId, PackageOwnership,
    UpdateMechanism,
};
pub use package::{
    BackendDetection, ChannelVersionStatus, PackageBackend, SourcePolicyCapability,
    SourcePolicySupport, VersionInspector,
};
pub use paths::{AppPaths, EnvSnapshot, SystemPaths};
