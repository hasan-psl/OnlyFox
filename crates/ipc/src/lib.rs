//! Versioned D-Bus wire contract between `onlyfox-desktop` and `onlyfox-daemon`.
//!
//! Owns independent, allow-listed IPC identifiers, wire DTOs, typed errors,
//! and the unprivileged [`SystemServiceClient`] so internal domain refactors
//! cannot silently break the privileged D-Bus ABI.

pub mod client;
pub mod constants;
pub mod error;
pub mod types;

pub use client::{SystemServiceClient, probe_service_info_blocking, with_system_client_blocking};
pub use error::{IpcError, ServiceCallOutcome, classify_error_message, classify_zbus_error};
pub use types::{
    ChannelDto, OpReportDto, OpStatusDto, RepositoryStatusDto, ServiceInfoDto, SourcePreferenceDto,
};
