//! Unprivileged client integration querying `onlyfox-daemon` over system D-Bus.
//!
//! Runs via `zbus::block_on` with zero Tokio dependency. Any unavailable,
//! denied, or unsupported response degrades gracefully to [`ServiceStatus::Unavailable`]
//! so the desktop app remains usable without root privileges or a running daemon.

use onlyfox_ipc::{ServiceCallOutcome, probe_service_info_blocking};
use onlyfox_ui::ServiceStatus;

/// Probe the privileged system service once during startup.
pub(crate) fn probe_service_status() -> ServiceStatus {
    match probe_service_info_blocking() {
        ServiceCallOutcome::Succeeded(info) => {
            tracing::info!(
                version = %info.service_version,
                protocol = info.protocol_version,
                capabilities = ?info.capabilities,
                "connected to onlyfox-daemon"
            );
            ServiceStatus::Connected {
                version: info.service_version,
            }
        }
        ServiceCallOutcome::ServiceUnavailable(reason) => {
            tracing::info!(%reason, "onlyfox-daemon is not running or unreachable");
            ServiceStatus::Unavailable {
                reason: "system service is not running".to_owned(),
            }
        }
        ServiceCallOutcome::AuthorizationDenied(reason) => {
            tracing::warn!(%reason, "system service denied access");
            ServiceStatus::Unavailable {
                reason: "authorization denied by system policy".to_owned(),
            }
        }
        ServiceCallOutcome::Interrupted(reason) => {
            tracing::warn!(%reason, "system service probe interrupted");
            ServiceStatus::Unavailable {
                reason: "system service probe timed out or was interrupted".to_owned(),
            }
        }
        ServiceCallOutcome::Unsupported(reason) => {
            tracing::warn!(%reason, "system service reported unsupported operation");
            ServiceStatus::Unavailable {
                reason: "incompatible system service version".to_owned(),
            }
        }
        ServiceCallOutcome::Failed(reason) => {
            tracing::warn!(%reason, "system service probe failed");
            ServiceStatus::Unavailable {
                reason: "system service probe failed".to_owned(),
            }
        }
    }
}
