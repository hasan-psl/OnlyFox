//! Strongly typed D-Bus error enum and client-side outcome classification.

use zbus::DBusError;

/// D-Bus error types emitted by `onlyfox-daemon` under `org.onlyfox.SystemService1.Error.*`.
#[derive(Debug, Clone, PartialEq, Eq, DBusError)]
#[zbus(prefix = "org.onlyfox.SystemService1.Error")]
pub enum IpcError {
    /// The system service could not be reached or is not running.
    ServiceUnavailable(String),

    /// Caller was not authorized by Polkit (or lacked verifiable bus identity).
    AuthorizationDenied(String),

    /// Input failed strict allow-list validation.
    InvalidArgument(String),

    /// Operation failed during execution.
    OperationFailed(String),

    /// Operation timed out or was cancelled before completion.
    OperationInterrupted(String),

    /// Requested operation is not supported by this backend/version.
    UnsupportedOperation(String),
}

/// High-level client outcome allowing `onlyfox-desktop` to handle every
/// required IPC state distinctly without string-matching ad-hoc errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceCallOutcome<T> {
    /// Remote call succeeded and returned a typed payload.
    Succeeded(T),
    /// System daemon is offline, not installed, or unreachable.
    ServiceUnavailable(String),
    /// Polkit denied authorization or dismissed authentication.
    AuthorizationDenied(String),
    /// Operation failed (validation or execution error).
    Failed(String),
    /// Operation timed out or was cancelled/interrupted.
    Interrupted(String),
    /// Operation is unsupported on this host or protocol version.
    Unsupported(String),
}

impl<T> ServiceCallOutcome<T> {
    /// Whether the operation succeeded.
    pub fn is_succeeded(&self) -> bool {
        matches!(self, Self::Succeeded(_))
    }
}

/// Classify a [`zbus::Error`] into a structured [`ServiceCallOutcome`].
pub fn classify_zbus_error<T>(err: &zbus::Error) -> ServiceCallOutcome<T> {
    classify_error_message(&err.to_string())
}

/// Classify a D-Bus error name or formatted error message into a [`ServiceCallOutcome`].
pub fn classify_error_message<T>(msg: &str) -> ServiceCallOutcome<T> {
    let msg = msg.to_owned();

    if msg.contains("org.onlyfox.SystemService1.Error.AuthorizationDenied")
        || msg.contains("org.freedesktop.DBus.Error.AccessDenied")
        || msg.contains("org.freedesktop.DBus.Error.AuthFailed")
    {
        return ServiceCallOutcome::AuthorizationDenied(msg);
    }

    if msg.contains("org.onlyfox.SystemService1.Error.ServiceUnavailable")
        || msg.contains("org.freedesktop.DBus.Error.ServiceUnknown")
        || msg.contains("org.freedesktop.DBus.Error.NameHasNoOwner")
        || msg.contains("org.freedesktop.DBus.Error.Spawn")
    {
        return ServiceCallOutcome::ServiceUnavailable(msg);
    }

    if msg.contains("org.onlyfox.SystemService1.Error.OperationInterrupted")
        || msg.contains("org.freedesktop.DBus.Error.Timeout")
        || msg.contains("org.freedesktop.DBus.Error.NoReply")
        || msg.contains("cancelled")
    {
        return ServiceCallOutcome::Interrupted(msg);
    }

    if msg.contains("org.onlyfox.SystemService1.Error.UnsupportedOperation")
        || msg.contains("org.freedesktop.DBus.Error.UnknownMethod")
        || msg.contains("org.freedesktop.DBus.Error.UnknownInterface")
    {
        return ServiceCallOutcome::Unsupported(msg);
    }

    ServiceCallOutcome::Failed(msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_error_formats_clear_messages() {
        let err = IpcError::AuthorizationDenied("polkit denied".to_owned());
        assert!(err.to_string().contains("AuthorizationDenied"));
        let interrupted = IpcError::OperationInterrupted("timed out".to_owned());
        assert!(interrupted.to_string().contains("OperationInterrupted"));
        let unsupported = IpcError::UnsupportedOperation("dnf not present".to_owned());
        assert!(unsupported.to_string().contains("UnsupportedOperation"));
    }
}
