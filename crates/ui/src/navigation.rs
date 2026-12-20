//! Extensible navigation destination registry for the primary sidebar.
//!
//! Adding a new top-level view requires adding a [`Destination`] variant,
//! appending a [`DestinationSpec`] entry to [`DESTINATIONS`], and wiring a
//! page builder in `crate::pages`.

/// Top-level sidebar navigation destinations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Destination {
    /// Summary dashboard and quick navigation.
    Overview,
    /// Detected Firefox installations and package sources.
    Installations,
    /// User Firefox profiles, backup, and migration.
    Profiles,
    /// Mozilla APT repository configuration and signing keys.
    Repositories,
    /// Package-source preferences and pinning rules.
    Policies,
    /// Health checks and troubleshooting findings.
    Diagnostics,
    /// Application appearance, paths, and preferences shortcut.
    Settings,
    /// Project identity, author, repository, and runtime information.
    About,
}

/// Metadata describing a single sidebar destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DestinationSpec {
    /// Strongly typed destination identifier.
    pub id: Destination,
    /// Stable stack child name.
    pub stack_name: &'static str,
    /// Human-readable title shown in the sidebar and header bar.
    pub title: &'static str,
    /// Short description used for tooltips and accessibility context.
    pub description: &'static str,
    /// Standard freedesktop symbolic icon name.
    pub icon_name: &'static str,
    /// Whether this destination appears after the visual separator.
    pub secondary: bool,
}

/// Ordered registry of all primary and secondary navigation destinations.
pub const DESTINATIONS: &[DestinationSpec] = &[
    DestinationSpec {
        id: Destination::Overview,
        stack_name: "overview",
        title: "Overview",
        description: "Summary of OnlyFox status and quick navigation",
        icon_name: "view-grid-symbolic",
        secondary: false,
    },
    DestinationSpec {
        id: Destination::Installations,
        stack_name: "installations",
        title: "Installations",
        description: "Detected Firefox installations across APT, Snap, Flatpak, and AppImages",
        icon_name: "application-x-executable-symbolic",
        secondary: false,
    },
    DestinationSpec {
        id: Destination::Profiles,
        stack_name: "profiles",
        title: "Profiles",
        description: "Firefox profile discovery, inspection, backup, and migration",
        icon_name: "system-users-symbolic",
        secondary: false,
    },
    DestinationSpec {
        id: Destination::Repositories,
        stack_name: "repositories",
        title: "Repositories",
        description: "Mozilla APT repository configuration and signing key status",
        icon_name: "network-server-symbolic",
        secondary: false,
    },
    DestinationSpec {
        id: Destination::Policies,
        stack_name: "policies",
        title: "Policies",
        description: "Package-source preferences and installation policies",
        icon_name: "preferences-other-symbolic",
        secondary: false,
    },
    DestinationSpec {
        id: Destination::Diagnostics,
        stack_name: "diagnostics",
        title: "Diagnostics",
        description: "Installation, repository, and profile health checks",
        icon_name: "dialog-information-symbolic",
        secondary: false,
    },
    DestinationSpec {
        id: Destination::Settings,
        stack_name: "settings",
        title: "Settings",
        description: "Application appearance, directories, and service status",
        icon_name: "preferences-system-symbolic",
        secondary: true,
    },
    DestinationSpec {
        id: Destination::About,
        stack_name: "about",
        title: "About",
        description: "OnlyFox branding, author, repository, license, and runtime details",
        icon_name: "help-about-symbolic",
        secondary: true,
    },
];

/// Look up the [`DestinationSpec`] for a given [`Destination`].
pub(crate) fn spec_for(destination: Destination) -> &'static DestinationSpec {
    for spec in DESTINATIONS {
        if spec.id == destination {
            return spec;
        }
    }
    // `DESTINATIONS` is statically populated and covers every variant.
    &DESTINATIONS[0]
}

/// Look up a [`DestinationSpec`] by its stack child name.
pub(crate) fn spec_by_name(name: &str) -> Option<&'static DestinationSpec> {
    DESTINATIONS.iter().find(|spec| spec.stack_name == name)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn destinations_have_unique_stack_names_and_titles() {
        let mut names = BTreeSet::new();
        let mut titles = BTreeSet::new();
        for spec in DESTINATIONS {
            assert!(names.insert(spec.stack_name));
            assert!(titles.insert(spec.title));
            assert!(!spec.icon_name.is_empty());
            assert!(!spec.description.is_empty());
        }
        assert_eq!(DESTINATIONS.len(), 8);
    }

    #[test]
    fn spec_lookup_round_trips() {
        for spec in DESTINATIONS {
            assert_eq!(spec_for(spec.id).stack_name, spec.stack_name);
            assert_eq!(spec_by_name(spec.stack_name).map(|s| s.id), Some(spec.id));
        }
        assert!(spec_by_name("nonexistent").is_none());
    }
}
