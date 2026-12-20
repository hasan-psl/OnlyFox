//! Integration tests verifying `onlyfox-ipc` naming and uniqueness invariants.

use std::collections::BTreeSet;

use onlyfox_ipc::constants::{
    DESKTOP_APP_ID, IFACE_MOZILLA_REPOSITORY, IFACE_PACKAGE_MANAGER, IFACE_SERVICE_INFO,
    IFACE_SOURCE_POLICY, POLKIT_MANAGE_FIREFOX_PACKAGES, POLKIT_MANAGE_MOZILLA_REPOSITORY,
    POLKIT_MANAGE_SOURCE_POLICY, SYSTEM_BUS_NAME, SYSTEM_OBJECT_PATH,
};

#[test]
fn dbus_and_polkit_identifiers_are_distinct_and_well_formed() {
    let interfaces = [
        IFACE_SERVICE_INFO,
        IFACE_MOZILLA_REPOSITORY,
        IFACE_SOURCE_POLICY,
        IFACE_PACKAGE_MANAGER,
    ];
    let unique_ifaces: BTreeSet<&str> = interfaces.into_iter().collect();
    assert_eq!(unique_ifaces.len(), interfaces.len());

    let actions = [
        POLKIT_MANAGE_MOZILLA_REPOSITORY,
        POLKIT_MANAGE_SOURCE_POLICY,
        POLKIT_MANAGE_FIREFOX_PACKAGES,
    ];
    let unique_actions: BTreeSet<&str> = actions.into_iter().collect();
    assert_eq!(unique_actions.len(), actions.len());

    for id in [DESKTOP_APP_ID, SYSTEM_BUS_NAME, SYSTEM_OBJECT_PATH] {
        assert!(!id.is_empty());
        assert!(!id.chars().any(char::is_whitespace));
    }
}
