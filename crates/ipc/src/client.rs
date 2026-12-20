//! Minimal typed system D-Bus client for unprivileged callers (`onlyfox-desktop`).

use crate::constants::{
    IFACE_MOZILLA_REPOSITORY, IFACE_PACKAGE_MANAGER, IFACE_SERVICE_INFO, IFACE_SOURCE_POLICY,
    SYSTEM_BUS_NAME, SYSTEM_OBJECT_PATH,
};
use crate::error::{ServiceCallOutcome, classify_zbus_error};
use crate::types::{
    ChannelDto, OpReportDto, RepositoryStatusDto, ServiceInfoDto, SourcePreferenceDto,
};

/// Narrow, typed D-Bus client communicating exclusively with `org.onlyfox.SystemService1`.
pub struct SystemServiceClient {
    connection: zbus::Connection,
}

impl SystemServiceClient {
    /// Connect to the system D-Bus.
    pub async fn connect_system() -> ServiceCallOutcome<Self> {
        match zbus::Connection::system().await {
            Ok(connection) => ServiceCallOutcome::Succeeded(Self { connection }),
            Err(err) => ServiceCallOutcome::ServiceUnavailable(err.to_string()),
        }
    }

    /// Wrap an existing [`zbus::Connection`] (useful for session-bus/peer tests).
    pub fn from_connection(connection: zbus::Connection) -> Self {
        Self { connection }
    }

    /// Call `org.onlyfox.ServiceInfo1.GetServiceInfo`.
    pub async fn get_service_info(&self) -> ServiceCallOutcome<ServiceInfoDto> {
        self.call_typed(IFACE_SERVICE_INFO, "GetServiceInfo", &())
            .await
    }

    /// Call `org.onlyfox.MozillaRepository1.VerifyRepository`.
    pub async fn verify_repository(&self) -> ServiceCallOutcome<RepositoryStatusDto> {
        self.call_typed(IFACE_MOZILLA_REPOSITORY, "VerifyRepository", &())
            .await
    }

    /// Call `org.onlyfox.MozillaRepository1.AddMozillaRepository`.
    pub async fn add_mozilla_repository(
        &self,
        arch: &str,
        cancellation_id: &str,
    ) -> ServiceCallOutcome<OpReportDto> {
        self.call_typed(
            IFACE_MOZILLA_REPOSITORY,
            "AddMozillaRepository",
            &(arch, cancellation_id),
        )
        .await
    }

    /// Call `org.onlyfox.MozillaRepository1.RemoveMozillaRepository`.
    pub async fn remove_mozilla_repository(
        &self,
        cancellation_id: &str,
    ) -> ServiceCallOutcome<OpReportDto> {
        self.call_typed(
            IFACE_MOZILLA_REPOSITORY,
            "RemoveMozillaRepository",
            &(cancellation_id,),
        )
        .await
    }

    /// Call `org.onlyfox.SourcePolicy1.ApplySourcePreference`.
    pub async fn apply_source_preference(
        &self,
        preference: SourcePreferenceDto,
        cancellation_id: &str,
    ) -> ServiceCallOutcome<OpReportDto> {
        self.call_typed(
            IFACE_SOURCE_POLICY,
            "ApplySourcePreference",
            &(preference.as_str(), cancellation_id),
        )
        .await
    }

    /// Call `org.onlyfox.PackageManager1.InstallFirefox`.
    pub async fn install_firefox(
        &self,
        channel: ChannelDto,
        cancellation_id: &str,
    ) -> ServiceCallOutcome<OpReportDto> {
        self.call_typed(
            IFACE_PACKAGE_MANAGER,
            "InstallFirefox",
            &(channel.as_str(), cancellation_id),
        )
        .await
    }

    /// Call `org.onlyfox.PackageManager1.UpdateFirefox`.
    pub async fn update_firefox(
        &self,
        channel: ChannelDto,
        cancellation_id: &str,
    ) -> ServiceCallOutcome<OpReportDto> {
        self.call_typed(
            IFACE_PACKAGE_MANAGER,
            "UpdateFirefox",
            &(channel.as_str(), cancellation_id),
        )
        .await
    }

    /// Call `org.onlyfox.PackageManager1.RemoveFirefox`.
    pub async fn remove_firefox(
        &self,
        channel: ChannelDto,
        cancellation_id: &str,
    ) -> ServiceCallOutcome<OpReportDto> {
        self.call_typed(
            IFACE_PACKAGE_MANAGER,
            "RemoveFirefox",
            &(channel.as_str(), cancellation_id),
        )
        .await
    }

    async fn call_typed<B, R>(&self, iface: &str, method: &str, body: &B) -> ServiceCallOutcome<R>
    where
        B: serde::Serialize + zbus::zvariant::Type,
        R: for<'de> serde::Deserialize<'de> + zbus::zvariant::Type,
    {
        let reply = match self
            .connection
            .call_method(
                Some(SYSTEM_BUS_NAME),
                SYSTEM_OBJECT_PATH,
                Some(iface),
                method,
                body,
            )
            .await
        {
            Ok(msg) => msg,
            Err(err) => return classify_zbus_error(&err),
        };

        match reply.body().deserialize::<R>() {
            Ok(value) => ServiceCallOutcome::Succeeded(value),
            Err(err) => ServiceCallOutcome::Failed(format!(
                "failed to decode reply from {iface}.{method}: {err}"
            )),
        }
    }
}

/// Synchronously probe `org.onlyfox.SystemService1` using `zbus`'s built-in
/// lightweight executor (no Tokio runtime required in `onlyfox-desktop`).
pub fn probe_service_info_blocking() -> ServiceCallOutcome<ServiceInfoDto> {
    with_system_client_blocking(|client| async move { client.get_service_info().await })
}

/// Execute an arbitrary typed `SystemServiceClient` operation synchronously.
pub fn with_system_client_blocking<T, F, Fut>(op: F) -> ServiceCallOutcome<T>
where
    F: FnOnce(SystemServiceClient) -> Fut,
    Fut: std::future::Future<Output = ServiceCallOutcome<T>>,
{
    zbus::block_on(async {
        let client = match SystemServiceClient::connect_system().await {
            ServiceCallOutcome::Succeeded(c) => c,
            ServiceCallOutcome::ServiceUnavailable(msg) => {
                return ServiceCallOutcome::ServiceUnavailable(msg);
            }
            ServiceCallOutcome::AuthorizationDenied(msg) => {
                return ServiceCallOutcome::AuthorizationDenied(msg);
            }
            ServiceCallOutcome::Interrupted(msg) => return ServiceCallOutcome::Interrupted(msg),
            ServiceCallOutcome::Unsupported(msg) => return ServiceCallOutcome::Unsupported(msg),
            ServiceCallOutcome::Failed(msg) => return ServiceCallOutcome::Failed(msg),
        };
        op(client).await
    })
}
