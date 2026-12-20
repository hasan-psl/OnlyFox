//! Capability-scoped D-Bus services exported at `/org/onlyfox/SystemService1`.
//!
//! Security rules enforced on every method:
//! - No generic command execution or caller-supplied paths/URLs/package names.
//! - Every mutating operation verifies caller identity + Polkit authorization
//!   BEFORE executing validation side effects or touching disk/APT.
//! - All mutating actions run under an explicit timeout.
//! - Structured audit logs record caller, action ID, and outcome.

use std::sync::Arc;
use std::time::Duration;

use onlyfox_core::FirefoxChannel;
use onlyfox_ipc::constants::{
    IPC_PROTOCOL_VERSION, POLKIT_MANAGE_FIREFOX_PACKAGES, POLKIT_MANAGE_MOZILLA_REPOSITORY,
    POLKIT_MANAGE_SOURCE_POLICY,
};
use onlyfox_ipc::{
    ChannelDto, IpcError, OpReportDto, OpStatusDto, RepositoryStatusDto, ServiceInfoDto,
    SourcePreferenceDto,
};
use onlyfox_pkg_apt::repository::{
    AptOpReport, AptPackageAction, AptRepositoryManager, AptSourcePreference,
};

use crate::auth::AuthorizationGate;

/// Maximum duration for file-based configuration mutations.
const CONFIG_OP_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum duration for allow-listed `apt-get` package operations.
const PACKAGE_OP_TIMEOUT: Duration = Duration::from_secs(300);

/// Validate caller-provided cancellation IDs strictly (prevent log/control injection).
pub fn validate_cancellation_id(id: &str) -> Result<(), IpcError> {
    if id.len() > 128 {
        return Err(IpcError::InvalidArgument(
            "cancellation_id exceeds 128 bytes".to_owned(),
        ));
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
    {
        return Err(IpcError::InvalidArgument(
            "cancellation_id contains invalid characters".to_owned(),
        ));
    }
    Ok(())
}

/// Core privileged service backend (separable from D-Bus transport for unit tests).
pub struct DaemonController {
    auth: Arc<dyn AuthorizationGate>,
    apt: Arc<AptRepositoryManager>,
    service_version: &'static str,
}

impl DaemonController {
    /// Create a [`DaemonController`] with injected authorization gate and APT manager.
    pub fn new(
        auth: Arc<dyn AuthorizationGate>,
        apt: Arc<AptRepositoryManager>,
        service_version: &'static str,
    ) -> Self {
        Self {
            auth,
            apt,
            service_version,
        }
    }

    /// Read-only service identity, protocol version, and capability list.
    pub fn service_info(&self) -> ServiceInfoDto {
        ServiceInfoDto {
            service_version: self.service_version.to_owned(),
            protocol_version: IPC_PROTOCOL_VERSION,
            capabilities: vec![
                "mozilla-apt-repository".to_owned(),
                "mozilla-apt-signing-key".to_owned(),
                "apt-source-preferences".to_owned(),
                "firefox-apt-packages".to_owned(),
            ],
            allowed_architectures: vec!["amd64".to_owned(), "arm64".to_owned(), "i386".to_owned()],
        }
    }

    /// Read-only verification of Mozilla APT repository, signing key fingerprint,
    /// pinning conflicts, and configuration diagnostics.
    pub fn verify_repository(&self) -> RepositoryStatusDto {
        let v = self.apt.verify_repository();
        let mut notes = v.notes;
        for conflict in v.conflicts {
            notes.push(format!("[{}] {}", conflict.code, conflict.message));
        }
        RepositoryStatusDto {
            repo_configured: v.repo_configured,
            source_file: v.source_file.unwrap_or_default(),
            signing_key_valid: v.signing_key_valid,
            signing_key_path: v.signing_key_path.unwrap_or_default(),
            preference_configured: v.preference_configured,
            preference_file: v.preference_file.unwrap_or_default(),
            notes,
        }
    }

    /// Add or update the approved Mozilla APT repository configuration.
    pub async fn add_mozilla_repository(
        &self,
        sender: Option<&str>,
        arch: &str,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        self.authorize_and_audit(sender, POLKIT_MANAGE_MOZILLA_REPOSITORY, cancellation_id)
            .await?;
        onlyfox_pkg_apt::validate_architecture(arch).map_err(IpcError::InvalidArgument)?;

        let apt = Arc::clone(&self.apt);
        let arch_owned = arch.to_owned();
        run_with_timeout(CONFIG_OP_TIMEOUT, "add_mozilla_repository", move || {
            apt.add_mozilla_repository(&arch_owned)
        })
        .await
    }

    /// Remove the OnlyFox-managed Mozilla APT repository configuration.
    pub async fn remove_mozilla_repository(
        &self,
        sender: Option<&str>,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        self.authorize_and_audit(sender, POLKIT_MANAGE_MOZILLA_REPOSITORY, cancellation_id)
            .await?;

        let apt = Arc::clone(&self.apt);
        run_with_timeout(CONFIG_OP_TIMEOUT, "remove_mozilla_repository", move || {
            apt.remove_mozilla_repository()
        })
        .await
    }

    /// Validate and install the approved Mozilla OpenPGP public signing key.
    pub async fn install_signing_key(
        &self,
        sender: Option<&str>,
        armored_key: Vec<u8>,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        self.authorize_and_audit(sender, POLKIT_MANAGE_MOZILLA_REPOSITORY, cancellation_id)
            .await?;
        onlyfox_pkg_apt::validate_armored_pgp_key(&armored_key)
            .map_err(IpcError::InvalidArgument)?;

        let apt = Arc::clone(&self.apt);
        run_with_timeout(CONFIG_OP_TIMEOUT, "install_signing_key", move || {
            apt.install_signing_key(&armored_key)
        })
        .await
    }

    /// Remove the Mozilla signing key file (with backup snapshot).
    pub async fn remove_signing_key(
        &self,
        sender: Option<&str>,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        self.authorize_and_audit(sender, POLKIT_MANAGE_MOZILLA_REPOSITORY, cancellation_id)
            .await?;

        let apt = Arc::clone(&self.apt);
        run_with_timeout(CONFIG_OP_TIMEOUT, "remove_signing_key", move || {
            apt.remove_signing_key()
        })
        .await
    }

    /// Apply or remove the OnlyFox-managed APT pinning preferences file.
    pub async fn apply_source_preference(
        &self,
        sender: Option<&str>,
        preference_raw: &str,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        self.authorize_and_audit(sender, POLKIT_MANAGE_SOURCE_POLICY, cancellation_id)
            .await?;
        let pref_dto = SourcePreferenceDto::parse(preference_raw).ok_or_else(|| {
            IpcError::InvalidArgument(format!("unsupported source preference '{preference_raw}'"))
        })?;
        let pref = match pref_dto {
            SourcePreferenceDto::PreferMozillaApt => AptSourcePreference::PreferMozillaApt,
            SourcePreferenceDto::PreferDistroDefault => AptSourcePreference::PreferDistroDefault,
            SourcePreferenceDto::NoPreference => AptSourcePreference::NoPreference,
        };

        let apt = Arc::clone(&self.apt);
        run_with_timeout(CONFIG_OP_TIMEOUT, "apply_source_preference", move || {
            apt.apply_preferences(pref)
        })
        .await
    }

    /// Run an allow-listed APT Firefox package operation (`install`/`update`/`remove`).
    pub async fn manage_firefox_package(
        &self,
        sender: Option<&str>,
        action: AptPackageAction,
        channel_raw: &str,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        self.authorize_and_audit(sender, POLKIT_MANAGE_FIREFOX_PACKAGES, cancellation_id)
            .await?;
        let channel_dto = ChannelDto::parse(channel_raw).ok_or_else(|| {
            IpcError::InvalidArgument(format!("unsupported Firefox channel '{channel_raw}'"))
        })?;
        let channel = match channel_dto {
            ChannelDto::Release => FirefoxChannel::Stable,
            ChannelDto::Esr => FirefoxChannel::Esr,
            ChannelDto::Beta => FirefoxChannel::Beta,
            ChannelDto::Nightly => FirefoxChannel::Nightly,
        };

        let apt = Arc::clone(&self.apt);
        run_with_timeout(PACKAGE_OP_TIMEOUT, "manage_firefox_package", move || {
            apt.run_package_action(action, channel)
        })
        .await
    }

    async fn authorize_and_audit(
        &self,
        sender: Option<&str>,
        action_id: &str,
        cancellation_id: &str,
    ) -> Result<(), IpcError> {
        validate_cancellation_id(cancellation_id)?;
        let caller = sender.unwrap_or("<missing-sender>");
        match self
            .auth
            .authorize(sender, action_id, cancellation_id)
            .await
        {
            Ok(()) => {
                tracing::info!(
                    action_id,
                    sender = caller,
                    cancellation_id,
                    "authorized privileged operation"
                );
                Ok(())
            }
            Err(err) => {
                tracing::warn!(
                    action_id,
                    sender = caller,
                    error = %err,
                    "rejected unauthorized privileged operation"
                );
                Err(err)
            }
        }
    }
}

async fn run_with_timeout<F>(
    timeout: Duration,
    op_name: &'static str,
    work: F,
) -> Result<OpReportDto, IpcError>
where
    F: FnOnce() -> Result<AptOpReport, String> + Send + 'static,
{
    let joined = tokio::time::timeout(timeout, tokio::task::spawn_blocking(work)).await;
    match joined {
        Ok(Ok(Ok(report))) => Ok(OpReportDto {
            operation: report.operation.to_owned(),
            status: if report.succeeded {
                OpStatusDto::Succeeded
            } else {
                OpStatusDto::Failed
            },
            summary: report.summary,
            touched_paths: report.touched_paths,
        }),
        Ok(Ok(Err(msg))) => Err(IpcError::OperationFailed(msg)),
        Ok(Err(join_err)) => Err(IpcError::OperationInterrupted(format!(
            "operation '{op_name}' was interrupted: {join_err}"
        ))),
        Err(_) => Err(IpcError::OperationInterrupted(format!(
            "operation '{op_name}' timed out after {}s",
            timeout.as_secs()
        ))),
    }
}

fn sender_from_header(header: &zbus::message::Header<'_>) -> Option<String> {
    header.sender().map(|s| s.as_str().to_owned())
}

/// D-Bus adapter for `org.onlyfox.ServiceInfo1`.
pub struct ServiceInfoInterface {
    controller: Arc<DaemonController>,
}

impl ServiceInfoInterface {
    /// Wrap a shared [`DaemonController`].
    pub fn new(controller: Arc<DaemonController>) -> Self {
        Self { controller }
    }
}

#[zbus::interface(name = "org.onlyfox.ServiceInfo1")]
impl ServiceInfoInterface {
    async fn get_service_info(&self) -> ServiceInfoDto {
        self.controller.service_info()
    }
}

/// D-Bus adapter for `org.onlyfox.MozillaRepository1`.
pub struct MozillaRepositoryInterface {
    controller: Arc<DaemonController>,
}

impl MozillaRepositoryInterface {
    /// Wrap a shared [`DaemonController`].
    pub fn new(controller: Arc<DaemonController>) -> Self {
        Self { controller }
    }
}

#[zbus::interface(name = "org.onlyfox.MozillaRepository1")]
impl MozillaRepositoryInterface {
    async fn verify_repository(&self) -> RepositoryStatusDto {
        self.controller.verify_repository()
    }

    async fn add_mozilla_repository(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        arch: &str,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        let sender = sender_from_header(&header);
        self.controller
            .add_mozilla_repository(sender.as_deref(), arch, cancellation_id)
            .await
    }

    async fn remove_mozilla_repository(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        let sender = sender_from_header(&header);
        self.controller
            .remove_mozilla_repository(sender.as_deref(), cancellation_id)
            .await
    }

    async fn install_signing_key(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        armored_key: Vec<u8>,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        let sender = sender_from_header(&header);
        self.controller
            .install_signing_key(sender.as_deref(), armored_key, cancellation_id)
            .await
    }

    async fn remove_signing_key(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        let sender = sender_from_header(&header);
        self.controller
            .remove_signing_key(sender.as_deref(), cancellation_id)
            .await
    }
}

/// D-Bus adapter for `org.onlyfox.SourcePolicy1`.
pub struct SourcePolicyInterface {
    controller: Arc<DaemonController>,
}

impl SourcePolicyInterface {
    /// Wrap a shared [`DaemonController`].
    pub fn new(controller: Arc<DaemonController>) -> Self {
        Self { controller }
    }
}

#[zbus::interface(name = "org.onlyfox.SourcePolicy1")]
impl SourcePolicyInterface {
    async fn apply_source_preference(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        preference: &str,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        let sender = sender_from_header(&header);
        self.controller
            .apply_source_preference(sender.as_deref(), preference, cancellation_id)
            .await
    }
}

/// D-Bus adapter for `org.onlyfox.PackageManager1`.
pub struct PackageManagerInterface {
    controller: Arc<DaemonController>,
}

impl PackageManagerInterface {
    /// Wrap a shared [`DaemonController`].
    pub fn new(controller: Arc<DaemonController>) -> Self {
        Self { controller }
    }
}

#[zbus::interface(name = "org.onlyfox.PackageManager1")]
impl PackageManagerInterface {
    async fn install_firefox(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        channel: &str,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        let sender = sender_from_header(&header);
        self.controller
            .manage_firefox_package(
                sender.as_deref(),
                AptPackageAction::Install,
                channel,
                cancellation_id,
            )
            .await
    }

    async fn update_firefox(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        channel: &str,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        let sender = sender_from_header(&header);
        self.controller
            .manage_firefox_package(
                sender.as_deref(),
                AptPackageAction::Update,
                channel,
                cancellation_id,
            )
            .await
    }

    async fn remove_firefox(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        channel: &str,
        cancellation_id: &str,
    ) -> Result<OpReportDto, IpcError> {
        let sender = sender_from_header(&header);
        self.controller
            .manage_firefox_package(
                sender.as_deref(),
                AptPackageAction::Remove,
                channel,
                cancellation_id,
            )
            .await
    }
}
