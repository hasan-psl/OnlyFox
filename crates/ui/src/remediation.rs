//! Pure remediation planner mapping diagnostic codes to practical in-app quick
//! actions and copyable step-by-step terminal guides.
//!
//! Never executes shell commands automatically—commands are shown strictly for
//! user review and manual execution in accordance with OnlyFox's security model.

use crate::navigation::Destination;
use crate::snapshot::{AppSnapshot, DiagnosticRow};

/// Single copyable shell command snippet shown inside a floating guide dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommandStep {
    /// Short heading explaining what the command does.
    pub title: &'static str,
    /// Exact command string (never executed automatically by OnlyFox).
    pub command: String,
    /// Optional cautionary note or expected output hint.
    pub note: Option<&'static str>,
}

/// Safe, non-arbitrary in-app quick action paired with a diagnostic finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum QuickActionKind {
    /// Navigate directly to the relevant page.
    Navigate(Destination),
    /// Open the System Service management modal.
    OpenServiceManager,
    /// Dispatch the daemon-gated `AddMozillaRepository` command.
    AddMozillaRepo { arch: String },
    /// Re-run read-only discovery & diagnostic checks.
    RefreshDiagnostics,
}

/// Button label + action dispatched from a diagnostic row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QuickAction {
    /// Concise imperative label (`"Fix"`, `"Open Policies"`, `"Manage Service…"`).
    pub label: &'static str,
    /// Action executed on click.
    pub kind: QuickActionKind,
    /// Whether to style the button as a primary suggested action.
    pub suggested: bool,
}

/// Complete remediation plan attached to a [`DiagnosticRow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RemediationPlan {
    /// Optional simple, practical in-app action button.
    pub quick_action: Option<QuickAction>,
    /// Detailed floating guide with steps and copyable commands (for complex fixes).
    pub guide_steps: Vec<String>,
    /// Copyable terminal commands.
    pub commands: Vec<CommandStep>,
    /// Optional safety disclaimer displayed at the bottom of the modal.
    pub safety_note: Option<&'static str>,
}

/// Build an accurate, non-destructive [`RemediationPlan`] for `item`.
pub(crate) fn plan_for(item: &DiagnosticRow, snap: &AppSnapshot) -> RemediationPlan {
    let daemon_online = snap.service_status.is_connected();

    match item.code.as_str() {
        "apt.conflicting_pin_rules" => RemediationPlan {
            quick_action: Some(QuickAction {
                label: "Open Policies",
                kind: QuickActionKind::Navigate(Destination::Policies),
                suggested: false,
            }),
            guide_steps: vec![
                "List all APT preference files referencing Mozilla packages to see which ones overlap.".to_owned(),
                "Inspect each file and keep only the single pinning rule you intend to manage (OnlyFox uses /etc/apt/preferences.d/onlyfox-mozilla).".to_owned(),
                "Back up any duplicate file before removing it, then verify effective priorities with apt-cache policy.".to_owned(),
                "Return to Diagnostics and click Re-run Checks.".to_owned(),
            ],
            commands: vec![
                CommandStep {
                    title: "1. List and inspect Mozilla APT pin files",
                    command: "ls -la /etc/apt/preferences.d/\ngrep -rn 'packages.mozilla.org\\|firefox' /etc/apt/preferences.d/".to_owned(),
                    note: Some("Look for duplicate Pin-Priority entries targeting the same origin."),
                },
                CommandStep {
                    title: "2. Back up and remove an obsolete duplicate (edit filename first)",
                    command: "sudo cp /etc/apt/preferences.d/mozilla-firefox ~/mozilla-firefox.pin.bak\nsudo rm /etc/apt/preferences.d/mozilla-firefox".to_owned(),
                    note: Some("Replace the filename with whichever duplicate you want to retire."),
                },
                CommandStep {
                    title: "3. Verify effective Firefox package priority",
                    command: "apt-cache policy firefox".to_owned(),
                    note: Some("Confirm the highest priority matches your preferred source."),
                },
            ],
            safety_note: Some(
                "OnlyFox refuses to silently overwrite or delete APT preference files you created outside OnlyFox.",
            ),
        },
        "key.mozilla_missing" | "key.mozilla_unverified" => RemediationPlan {
            quick_action: Some(QuickAction {
                label: "Open Repositories",
                kind: QuickActionKind::Navigate(Destination::Repositories),
                suggested: false,
            }),
            guide_steps: vec![
                "Inspect the existing key file (if any) and verify its primary OpenPGP fingerprint.".to_owned(),
                "Only trust Mozilla's official fingerprint: 35BAA0B33E9EB396F59CA838C0BA5CE6DC6315A3.".to_owned(),
                "If missing or invalid, download the official key into /etc/apt/keyrings/packages.mozilla.org.asc and re-check the fingerprint before running apt update.".to_owned(),
            ],
            commands: vec![
                CommandStep {
                    title: "1. Inspect the current key fingerprint",
                    command: "gpg --show-keys --with-colons /etc/apt/keyrings/packages.mozilla.org.asc".to_owned(),
                    note: Some("Expected fpr: 35BAA0B33E9EB396F59CA838C0BA5CE6DC6315A3"),
                },
                CommandStep {
                    title: "2. Download and verify Mozilla's official key",
                    command: "sudo install -d -m 0755 /etc/apt/keyrings\ncurl -fsSL https://packages.mozilla.org/apt/repo-signing-key.gpg -o /tmp/mozilla-key.asc\ngpg --show-keys --with-fingerprint /tmp/mozilla-key.asc".to_owned(),
                    note: Some("Stop if the fingerprint does not match 35BA A0B3 3E9E B396 F59C A838 C0BA 5CE6 DC63 15A3."),
                },
                CommandStep {
                    title: "3. Install verified key and refresh APT metadata",
                    command: "sudo install -m 0644 /tmp/mozilla-key.asc /etc/apt/keyrings/packages.mozilla.org.asc\nrm -f /tmp/mozilla-key.asc\nsudo apt-get update".to_owned(),
                    note: None,
                },
            ],
            safety_note: Some(
                "Never trust a signing key solely because it was downloaded over HTTPS; always check the fingerprint.",
            ),
        },
        "repo.mozilla_apt_not_configured" => {
            let quick_action = if daemon_online && !snap.repository.has_external_mozilla_repo {
                Some(QuickAction {
                    label: "Fix",
                    kind: QuickActionKind::AddMozillaRepo {
                        arch: snap.repository.host_arch.clone(),
                    },
                    suggested: true,
                })
            } else {
                Some(QuickAction {
                    label: "Open Repositories",
                    kind: QuickActionKind::Navigate(Destination::Repositories),
                    suggested: false,
                })
            };
            RemediationPlan {
                quick_action,
                guide_steps: vec![
                    "Use the Repositories page with onlyfox-daemon running for automatic setup, or add the official deb822 source manually below.".to_owned(),
                    "Ensure the signing key matches Mozilla's trusted fingerprint before installing Firefox from APT.".to_owned(),
                ],
                commands: vec![
                    CommandStep {
                        title: "1. Add Mozilla's official APT signing key",
                        command: "sudo install -d -m 0755 /etc/apt/keyrings\ncurl -fsSL https://packages.mozilla.org/apt/repo-signing-key.gpg | sudo tee /etc/apt/keyrings/packages.mozilla.org.asc > /dev/null\ngpg --show-keys --with-fingerprint /etc/apt/keyrings/packages.mozilla.org.asc".to_owned(),
                        note: Some("Verify fingerprint: 35BAA0B33E9EB396F59CA838C0BA5CE6DC6315A3"),
                    },
                    CommandStep {
                        title: "2. Create the deb822 source file",
                        command: format!(
                            "printf 'Types: deb\\nURIs: https://packages.mozilla.org/apt\\nSuites: mozilla\\nComponents: main\\nArchitectures: {}\\nSigned-By: /etc/apt/keyrings/packages.mozilla.org.asc\\n' | sudo tee /etc/apt/sources.list.d/onlyfox-mozilla.sources > /dev/null\nsudo apt-get update",
                            snap.repository.host_arch
                        ),
                        note: None,
                    },
                ],
                safety_note: None,
            }
        }
        "install.ubuntu_snap_transition" => RemediationPlan {
            quick_action: Some(QuickAction {
                label: "Open Policies",
                kind: QuickActionKind::Navigate(Destination::Policies),
                suggested: false,
            }),
            guide_steps: vec![
                "Ubuntu's default `firefox` APT package is a transitional wrapper that installs the Snap build.".to_owned(),
                "If you prefer native Mozilla APT packages, configure the Mozilla APT repository first, then set 'Prefer Mozilla APT' in Policies.".to_owned(),
                "OnlyFox will never remove the Snap installation automatically.".to_owned(),
            ],
            commands: vec![
                CommandStep {
                    title: "Inspect current APT origin for firefox",
                    command: "apt-cache policy firefox".to_owned(),
                    note: Some("Ensure packages.mozilla.org has a higher priority than Ubuntu's archive."),
                },
            ],
            safety_note: None,
        },
        "install.broken" => RemediationPlan {
            quick_action: Some(QuickAction {
                label: "Open Installations",
                kind: QuickActionKind::Navigate(Destination::Installations),
                suggested: false,
            }),
            guide_steps: vec![
                "Run dpkg and apt repair commands to finish interrupted package configuration or fix missing dependencies.".to_owned(),
                "Afterward, return to Diagnostics and click Re-run Checks.".to_owned(),
            ],
            commands: vec![
                CommandStep {
                    title: "1. Finish pending package configuration & repair dependencies",
                    command: "sudo dpkg --configure -a\nsudo apt-get install -f".to_owned(),
                    note: None,
                },
                CommandStep {
                    title: "2. Check package status",
                    command: "dpkg -l 'firefox*'".to_owned(),
                    note: Some("Healthy packages show status 'ii'."),
                },
            ],
            safety_note: Some("Back up any important profiles before reinstalling Firefox."),
        },
        "install.none_detected" => RemediationPlan {
            quick_action: Some(QuickAction {
                label: "Open Installations",
                kind: QuickActionKind::Navigate(Destination::Installations),
                suggested: false,
            }),
            guide_steps: vec![
                "Install Firefox via Mozilla APT (recommended once the repository is configured), Snap, Flatpak, or AppImage.".to_owned(),
                "Click Re-run Checks after installing.".to_owned(),
            ],
            commands: vec![
                CommandStep {
                    title: "Install Firefox from APT (after configuring Mozilla repo)",
                    command: "sudo apt-get update && sudo apt-get install firefox".to_owned(),
                    note: None,
                },
            ],
            safety_note: None,
        },
        "install.multiple_coexisting" => RemediationPlan {
            quick_action: Some(QuickAction {
                label: "Review",
                kind: QuickActionKind::Navigate(Destination::Installations),
                suggested: false,
            }),
            guide_steps: vec![
                "Multiple Firefox installations can safely coexist on Linux.".to_owned(),
                "Check which binary `/usr/bin/firefox` resolves to so you know which build opens by default.".to_owned(),
            ],
            commands: vec![
                CommandStep {
                    title: "Check which firefox binary is first in PATH",
                    command: "which -a firefox\nreadlink -f \"$(which firefox)\"".to_owned(),
                    note: None,
                },
            ],
            safety_note: Some("OnlyFox never removes competing installations automatically."),
        },
        code if code.contains("external_symlinks") => RemediationPlan {
            quick_action: Some(QuickAction {
                label: "Open Profiles",
                kind: QuickActionKind::Navigate(Destination::Profiles),
                suggested: false,
            }),
            guide_steps: vec![
                "OnlyFox skips symlinks pointing outside a profile directory to protect external files during backup, copy, or migration.".to_owned(),
                "Note that Firefox itself creates a `lock` symlink (e.g. `127.0.1.1:+PID`) while running — that is normal and harmless.".to_owned(),
                "Inspect the symlinks inside your profiles below to confirm whether they are just active Firefox locks or intentional custom links.".to_owned(),
            ],
            commands: vec![
                CommandStep {
                    title: "List all symlinks inside Firefox profile folders",
                    command: "find ~/.mozilla/firefox ~/.config/mozilla/firefox -maxdepth 2 -type l -ls 2>/dev/null".to_owned(),
                    note: Some("A `lock -> 127.0.1.1:+PID` entry simply means that profile is currently open in Firefox."),
                },
            ],
            safety_note: Some(
                "Never delete a `lock` symlink while Firefox is running; doing so can risk profile corruption.",
            ),
        },
        code if code.contains("unregistered_directory") => RemediationPlan {
            quick_action: Some(QuickAction {
                label: "Open Profiles",
                kind: QuickActionKind::Navigate(Destination::Profiles),
                suggested: false,
            }),
            guide_steps: vec![
                "An unregistered directory exists inside a Firefox profiles folder without an entry in `profiles.ini` (common for old backups, manual copies, or secondary channels).".to_owned(),
                "Inspect its contents before deciding whether to keep, back up, or archive it.".to_owned(),
            ],
            commands: vec![
                CommandStep {
                    title: "Compare profile directories against profiles.ini",
                    command: "ls -la ~/.mozilla/firefox\ncat ~/.mozilla/firefox/profiles.ini".to_owned(),
                    note: None,
                },
            ],
            safety_note: Some("Do not remove unknown profile folders until you verify they hold no bookmarks or data you need."),
        },
        "service.daemon_offline" => RemediationPlan {
            quick_action: Some(QuickAction {
                label: "Manage Service…",
                kind: QuickActionKind::OpenServiceManager,
                suggested: false,
            }),
            guide_steps: vec![
                "Privileged operations (adding/removing the Mozilla APT repo, pinning, and installing/removing APT Firefox packages) run inside `onlyfox-daemon`.".to_owned(),
                "Read-only scanning, profile discovery, diagnostics, and themes work normally without the daemon.".to_owned(),
                "Open Manage Service… to inspect installation status and copy install, start, stop, or remove commands.".to_owned(),
            ],
            commands: vec![
                CommandStep {
                    title: "Check daemon status via systemd",
                    command: "systemctl status onlyfox-daemon.service".to_owned(),
                    note: None,
                },
                CommandStep {
                    title: "Start the daemon (if already installed)",
                    command: "sudo systemctl start onlyfox-daemon.service".to_owned(),
                    note: None,
                },
            ],
            safety_note: Some(
                "By design, the desktop app stays unprivileged and never executes root commands directly.",
            ),
        },
        code if code.contains("conflict") || code.contains("repo.") || code.starts_with("apt.") => {
            RemediationPlan {
                quick_action: Some(QuickAction {
                    label: "Open Repositories",
                    kind: QuickActionKind::Navigate(Destination::Repositories),
                    suggested: false,
                }),
                guide_steps: vec![
                    "Inspect all APT source files referencing Mozilla to spot duplicates or conflicting Signed-By paths.".to_owned(),
                    "Keep a single authoritative source entry and verify with `apt-get update`.".to_owned(),
                ],
                commands: vec![
                    CommandStep {
                        title: "Inspect Mozilla APT source definitions",
                        command: "grep -rn 'packages.mozilla.org' /etc/apt/sources.list /etc/apt/sources.list.d/ 2>/dev/null".to_owned(),
                        note: None,
                    },
                    CommandStep {
                        title: "Refresh APT cache after making edits",
                        command: "sudo apt-get update".to_owned(),
                        note: None,
                    },
                ],
                safety_note: Some(
                    "OnlyFox never overwrites external repository files created outside OnlyFox.",
                ),
            }
        }
        _ => RemediationPlan {
            quick_action: Some(QuickAction {
                label: "Re-check",
                kind: QuickActionKind::RefreshDiagnostics,
                suggested: false,
            }),
            guide_steps: item
                .remediation
                .as_ref()
                .map(|r| vec![r.clone()])
                .unwrap_or_else(|| vec!["Review the diagnostic details and re-run checks.".to_owned()]),
            commands: Vec::new(),
            safety_note: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ServiceStatus;
    use crate::snapshot::RowTone;

    fn sample_row(code: &str) -> DiagnosticRow {
        DiagnosticRow {
            code: code.to_owned(),
            severity_label: "Error".to_owned(),
            severity_tone: RowTone::Error,
            category_label: "Policy".to_owned(),
            title: code.to_owned(),
            summary: "sample".to_owned(),
            remediation: Some("review config".to_owned()),
        }
    }

    #[test]
    fn conflicting_pin_rules_provides_commands_and_policy_link() {
        let snap = AppSnapshot::initial(ServiceStatus::Unavailable {
            reason: "offline".to_owned(),
        });
        let plan = plan_for(&sample_row("apt.conflicting_pin_rules"), &snap);
        assert!(!plan.commands.is_empty());
        assert_eq!(
            plan.quick_action.map(|a| a.kind),
            Some(QuickActionKind::Navigate(Destination::Policies))
        );
    }

    #[test]
    fn missing_repo_uses_quick_fix_only_when_daemon_online_and_no_conflict() {
        let mut snap = AppSnapshot::initial(ServiceStatus::Connected {
            version: "0.1.0".to_owned(),
        });
        snap.repository.host_arch = "amd64".to_owned();
        let plan = plan_for(&sample_row("repo.mozilla_apt_not_configured"), &snap);
        assert_eq!(
            plan.quick_action.map(|a| a.kind),
            Some(QuickActionKind::AddMozillaRepo {
                arch: "amd64".to_owned()
            })
        );

        snap.repository.has_external_mozilla_repo = true;
        let blocked = plan_for(&sample_row("repo.mozilla_apt_not_configured"), &snap);
        assert_eq!(
            blocked.quick_action.map(|a| a.kind),
            Some(QuickActionKind::Navigate(Destination::Repositories))
        );
    }

    #[test]
    fn external_symlinks_guide_explains_firefox_lock_files() {
        let snap = AppSnapshot::initial(ServiceStatus::Unavailable {
            reason: "offline".to_owned(),
        });
        let plan = plan_for(&sample_row("profiles.external_symlinks_skipped"), &snap);
        assert!(!plan.commands.is_empty());
        assert!(plan.guide_steps.iter().any(|s| s.contains("lock")));
    }
}
