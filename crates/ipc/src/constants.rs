//! Canonical D-Bus and Polkit identifiers for OnlyFox IPC.
//!
//! Interfaces are split by capability so each privileged mutation maps to an
//! explicit, auditable Polkit action ID.

/// Desktop application ID (reverse-DNS).
pub const DESKTOP_APP_ID: &str = "org.onlyfox.Desktop";

/// Versioned D-Bus IPC protocol number.
pub const IPC_PROTOCOL_VERSION: u32 = 1;

/// System D-Bus well-known bus name for `onlyfox-daemon`.
pub const SYSTEM_BUS_NAME: &str = "org.onlyfox.SystemService1";

/// System D-Bus object path exported by `onlyfox-daemon`.
pub const SYSTEM_OBJECT_PATH: &str = "/org/onlyfox/SystemService1";

/// Read-only service metadata interface.
pub const IFACE_SERVICE_INFO: &str = "org.onlyfox.ServiceInfo1";

/// Mozilla APT repository inspection, setup, and signing-key management interface.
pub const IFACE_MOZILLA_REPOSITORY: &str = "org.onlyfox.MozillaRepository1";

/// Package-source preference and pinning policy interface.
pub const IFACE_SOURCE_POLICY: &str = "org.onlyfox.SourcePolicy1";

/// Firefox package install, update, and removal interface.
pub const IFACE_PACKAGE_MANAGER: &str = "org.onlyfox.PackageManager1";

/// Polkit action required to configure or refresh the Mozilla APT repository and signing key.
pub const POLKIT_MANAGE_MOZILLA_REPOSITORY: &str = "org.onlyfox.system.manage-mozilla-repository";

/// Polkit action required to modify package-source preferences or APT pinning rules.
pub const POLKIT_MANAGE_SOURCE_POLICY: &str = "org.onlyfox.system.manage-source-policy";

/// Polkit action required to install, update, or remove Firefox system packages.
pub const POLKIT_MANAGE_FIREFOX_PACKAGES: &str = "org.onlyfox.system.manage-firefox-packages";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_use_onlyfox_namespace() {
        assert!(DESKTOP_APP_ID.starts_with("org.onlyfox."));
        assert!(SYSTEM_BUS_NAME.starts_with("org.onlyfox."));
        assert!(SYSTEM_OBJECT_PATH.starts_with("/org/onlyfox/"));
        for iface in [
            IFACE_SERVICE_INFO,
            IFACE_MOZILLA_REPOSITORY,
            IFACE_SOURCE_POLICY,
            IFACE_PACKAGE_MANAGER,
        ] {
            assert!(iface.starts_with("org.onlyfox."));
        }
        for action in [
            POLKIT_MANAGE_MOZILLA_REPOSITORY,
            POLKIT_MANAGE_SOURCE_POLICY,
            POLKIT_MANAGE_FIREFOX_PACKAGES,
        ] {
            assert!(action.starts_with("org.onlyfox.system."));
        }
    }
}
