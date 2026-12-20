//! Polkit authorization gate for privileged `onlyfox-daemon` operations.
//!
//! Calls `org.freedesktop.PolicyKit1.Authority.CheckAuthorization` directly
//! over `zbus` (avoiding duplicate `zbus` major versions from `zbus_polkit`).
//! Always **fails closed**: missing sender identity, Polkit timeouts, bus errors,
//! or dismissed challenges return [`IpcError::AuthorizationDenied`].

use std::collections::HashMap;
use std::time::Duration;

use onlyfox_ipc::IpcError;
use zbus::Variant;

/// Maximum time spent waiting for Polkit authorization response.
pub const DEFAULT_AUTH_TIMEOUT: Duration = Duration::from_secs(60);

/// Abstract authorization gate allowing deterministic unauthorized-access tests.
#[zbus::export::async_trait::async_trait]
pub trait AuthorizationGate: Send + Sync {
    /// Verify that `sender` (a D-Bus unique bus name) is authorized for `action_id`.
    async fn authorize(
        &self,
        sender: Option<&str>,
        action_id: &str,
        cancellation_id: &str,
    ) -> Result<(), IpcError>;
}

/// Production Polkit authorization gate backed by `org.freedesktop.PolicyKit1.Authority`.
pub struct PolkitAuthorizer {
    connection: zbus::Connection,
    timeout: Duration,
}

impl PolkitAuthorizer {
    /// Create a [`PolkitAuthorizer`] over the system D-Bus connection.
    pub fn new(connection: zbus::Connection) -> Self {
        Self {
            connection,
            timeout: DEFAULT_AUTH_TIMEOUT,
        }
    }
}

#[zbus::export::async_trait::async_trait]
impl AuthorizationGate for PolkitAuthorizer {
    async fn authorize(
        &self,
        sender: Option<&str>,
        action_id: &str,
        cancellation_id: &str,
    ) -> Result<(), IpcError> {
        let sender_name = sender.filter(|s| !s.is_empty()).ok_or_else(|| {
            IpcError::AuthorizationDenied(
                "missing D-Bus sender identity; refusing privileged action".to_owned(),
            )
        })?;

        // Polkit subject: (subject_kind: "system-bus-name", subject_details: {"name": sender})
        let mut subject_details: HashMap<&str, Variant<'_>> = HashMap::new();
        subject_details.insert("name", Variant::from(sender_name));
        let subject = ("system-bus-name", subject_details);

        let details: HashMap<&str, &str> = HashMap::new();
        // Flag 1 = AllowUserInteraction.
        let flags: u32 = 1;
        let args = (subject, action_id, details, flags, cancellation_id);

        let call_fut = self.connection.call_method(
            Some("org.freedesktop.PolicyKit1"),
            "/org/freedesktop/PolicyKit1/Authority",
            Some("org.freedesktop.PolicyKit1.Authority"),
            "CheckAuthorization",
            &args,
        );

        let reply = match tokio::time::timeout(self.timeout, call_fut).await {
            Ok(Ok(msg)) => msg,
            Ok(Err(err)) => {
                tracing::warn!(
                    action_id,
                    sender = sender_name,
                    error = %err,
                    "polkit CheckAuthorization call failed (denying)"
                );
                return Err(IpcError::AuthorizationDenied(format!(
                    "Polkit authorization check failed for '{action_id}': {err}"
                )));
            }
            Err(_) => {
                return Err(IpcError::OperationInterrupted(format!(
                    "Polkit authorization timed out for '{action_id}'"
                )));
            }
        };

        // AuthorizationResult signature: (is_authorized: b, is_challenge: b, details: a{ss})
        let (is_authorized, _is_challenge, _details): (bool, bool, HashMap<String, String>) =
            reply.body().deserialize().map_err(|err| {
                IpcError::AuthorizationDenied(format!(
                    "invalid Polkit response for '{action_id}': {err}"
                ))
            })?;

        if is_authorized {
            Ok(())
        } else {
            tracing::warn!(
                action_id,
                sender = sender_name,
                "polkit denied privileged action"
            );
            Err(IpcError::AuthorizationDenied(format!(
                "caller '{sender_name}' is not authorized for '{action_id}'"
            )))
        }
    }
}

/// Fail-closed authorizer that denies every privileged request (used in tests).
#[derive(Debug, Default, Clone, Copy)]
pub struct DenyAllAuthorizer;

#[zbus::export::async_trait::async_trait]
impl AuthorizationGate for DenyAllAuthorizer {
    async fn authorize(
        &self,
        sender: Option<&str>,
        action_id: &str,
        _cancellation_id: &str,
    ) -> Result<(), IpcError> {
        let who = sender.unwrap_or("<missing-sender>");
        Err(IpcError::AuthorizationDenied(format!(
            "caller '{who}' denied for '{action_id}'"
        )))
    }
}
