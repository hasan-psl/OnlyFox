//! Pure, stateless diagnostic rule engine evaluating installation, repository,
//! policy, profile, and system-service snapshots into structured findings.
//!
//! Zero dependencies on GTK, D-Bus, or subprocesses.

use onlyfox_core::{
    DetectionDiagnostic, DiagnosticSeverity, InstallSource, Installation, InstallationHealth,
    PackageOwnership,
};

/// Domain area owning a diagnostic finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DiagnosticCategory {
    /// Firefox installation presence, health, or shadowing.
    Installation,
    /// Mozilla APT repository configuration and conflicts.
    Repository,
    /// OpenPGP signing-key validity and fingerprint trust.
    SigningKey,
    /// Package-source preferences and pinning rules.
    Policy,
    /// User Firefox profiles, locks, or inaccessible entries.
    Profile,
    /// Privileged system daemon connectivity.
    Service,
}

impl DiagnosticCategory {
    /// Short display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Installation => "Installation",
            Self::Repository => "Repository",
            Self::SigningKey => "Signing Key",
            Self::Policy => "Policy",
            Self::Profile => "Profile",
            Self::Service => "Service",
        }
    }
}

/// Single structured finding produced by [`evaluate_diagnostics`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticFinding {
    /// Stable machine-readable code.
    pub code: String,
    /// Severity level.
    pub severity: DiagnosticSeverity,
    /// Category owning this finding.
    pub category: DiagnosticCategory,
    /// Concise heading.
    pub title: String,
    /// Detailed explanation.
    pub summary: String,
    /// Suggested non-destructive remediation step, if available.
    pub remediation: Option<String>,
}

/// Read-only snapshot input passed into [`evaluate_diagnostics`].
#[derive(Debug, Clone, Default)]
pub struct DiagnosticsInput {
    /// Discovered Firefox installations.
    pub installations: Vec<Installation>,
    /// Diagnostics reported during installation detection.
    pub detection_diagnostics: Vec<DetectionDiagnostic>,
    /// Whether an approved Mozilla APT source is configured and enabled.
    pub repo_configured: bool,
    /// Whether the Mozilla APT signing key passed trusted fingerprint verification.
    pub signing_key_valid: bool,
    /// Whether a signing key file is present on disk.
    pub signing_key_present: bool,
    /// Structured repository/pinning conflicts `(code, message)`.
    pub repo_conflicts: Vec<(String, String)>,
    /// Extra repository verification notes.
    pub repo_notes: Vec<String>,
    /// Profile warnings `(code, message)`.
    pub profile_diagnostics: Vec<(DiagnosticSeverity, String, String)>,
    /// Whether `onlyfox-daemon` is currently connected.
    pub service_connected: bool,
    /// Optional reason why the daemon is unavailable.
    pub service_reason: Option<String>,
}

/// Aggregated output produced by [`evaluate_diagnostics`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiagnosticsReport {
    /// Findings sorted by severity (Error -> Warning -> Info), then category.
    pub findings: Vec<DiagnosticFinding>,
    /// Total error-severity findings.
    pub error_count: usize,
    /// Total warning-severity findings.
    pub warning_count: usize,
    /// Total info-severity findings.
    pub info_count: usize,
}

/// Evaluate all pure diagnostic rules over `input`.
pub fn evaluate_diagnostics(input: &DiagnosticsInput) -> DiagnosticsReport {
    let mut findings = Vec::new();

    // 1. Installation checks
    if input.installations.is_empty() {
        findings.push(DiagnosticFinding {
            code: "install.none_detected".to_owned(),
            severity: DiagnosticSeverity::Info,
            category: DiagnosticCategory::Installation,
            title: "No Firefox installations detected".to_owned(),
            summary: "None of the configured package sources (APT, Snap, Flatpak, AppImage) reported an installed Firefox.".to_owned(),
            remediation: Some("Configure the Mozilla APT repository or install Firefox from a supported source.".to_owned()),
        });
    } else if input.installations.len() > 1 {
        let sources: Vec<&str> = input
            .installations
            .iter()
            .map(|i| i.source.as_str())
            .collect();
        findings.push(DiagnosticFinding {
            code: "install.multiple_coexisting".to_owned(),
            severity: DiagnosticSeverity::Info,
            category: DiagnosticCategory::Installation,
            title: format!(
                "{} Firefox installations coexist",
                input.installations.len()
            ),
            summary: format!(
                "Detected installations across sources: {}. OnlyFox never removes competing installations automatically.",
                sources.join(", ")
            ),
            remediation: Some("Review which installation owns the default `firefox` command on the Installations page.".to_owned()),
        });
    }

    for inst in &input.installations {
        if inst.health == InstallationHealth::Broken {
            findings.push(DiagnosticFinding {
                code: "install.broken".to_owned(),
                severity: DiagnosticSeverity::Error,
                category: DiagnosticCategory::Installation,
                title: format!("Broken installation: {}", inst.id),
                summary: format!(
                    "Firefox ({}, {}) reported a broken package state or missing executable.",
                    inst.channel.as_str(),
                    inst.source.as_str()
                ),
                remediation: Some(
                    "Reinstall or repair this package using its owning package manager.".to_owned(),
                ),
            });
        }
        if matches!(
            inst.ownership,
            PackageOwnership::PackageManager {
                transitional_to: Some(InstallSource::Snap),
                ..
            }
        ) {
            findings.push(DiagnosticFinding {
                code: "install.ubuntu_snap_transition".to_owned(),
                severity: DiagnosticSeverity::Warning,
                category: DiagnosticCategory::Installation,
                title: "Ubuntu transitional Snap wrapper detected".to_owned(),
                summary: format!(
                    "APT package '{}' is a transitional wrapper pointing to Snap.",
                    inst.package_id.as_deref().unwrap_or("firefox")
                ),
                remediation: Some("If you prefer native Mozilla APT builds, enable the Mozilla APT repository and apply the Mozilla APT priority policy.".to_owned()),
            });
        }
    }

    for d in &input.detection_diagnostics {
        if d.severity == DiagnosticSeverity::Info && d.code == "detection.multiple_installations" {
            continue;
        }
        findings.push(DiagnosticFinding {
            code: d.code.to_owned(),
            severity: d.severity,
            category: DiagnosticCategory::Installation,
            title: d.code.to_owned(),
            summary: d.message.clone(),
            remediation: None,
        });
    }

    // 2. Repository & signing key checks
    if !input.repo_configured {
        findings.push(DiagnosticFinding {
            code: "repo.mozilla_apt_not_configured".to_owned(),
            severity: DiagnosticSeverity::Info,
            category: DiagnosticCategory::Repository,
            title: "Mozilla APT repository not configured".to_owned(),
            summary: "No enabled APT source referencing https://packages.mozilla.org/apt was found.".to_owned(),
            remediation: Some("Add the approved Mozilla APT repository from the Repositories page (requires system daemon & Polkit).".to_owned()),
        });
    }

    if input.repo_configured && !input.signing_key_present {
        findings.push(DiagnosticFinding {
            code: "key.mozilla_missing".to_owned(),
            severity: DiagnosticSeverity::Error,
            category: DiagnosticCategory::SigningKey,
            title: "Mozilla APT signing key is missing".to_owned(),
            summary:
                "Expected signing key /etc/apt/keyrings/packages.mozilla.org.asc was not found."
                    .to_owned(),
            remediation: Some(
                "Install the verified Mozilla OpenPGP signing key through the system service."
                    .to_owned(),
            ),
        });
    } else if input.signing_key_present && !input.signing_key_valid {
        findings.push(DiagnosticFinding {
            code: "key.mozilla_unverified".to_owned(),
            severity: DiagnosticSeverity::Error,
            category: DiagnosticCategory::SigningKey,
            title: "Mozilla APT signing key failed verification".to_owned(),
            summary: input.repo_notes.join(" "),
            remediation: Some("Inspect the key fingerprint with `gpg --show-keys` and replace only with Mozilla's trusted key.".to_owned()),
        });
    }

    for (code, msg) in &input.repo_conflicts {
        let category = if code.contains("pin") {
            DiagnosticCategory::Policy
        } else if code.contains("key") {
            DiagnosticCategory::SigningKey
        } else {
            DiagnosticCategory::Repository
        };
        let severity = if code.contains("conflict") || code.contains("mismatch") {
            DiagnosticSeverity::Error
        } else {
            DiagnosticSeverity::Warning
        };
        findings.push(DiagnosticFinding {
            code: code.clone(),
            severity,
            category,
            title: code.clone(),
            summary: msg.clone(),
            remediation: Some(
                "Review APT configuration files before making automated changes.".to_owned(),
            ),
        });
    }

    // 3. Profile diagnostics
    for (sev, code, msg) in &input.profile_diagnostics {
        findings.push(DiagnosticFinding {
            code: code.clone(),
            severity: *sev,
            category: DiagnosticCategory::Profile,
            title: code.clone(),
            summary: msg.clone(),
            remediation: if code.contains("external_symlinks") {
                Some("Verify symbolic links inside the profile directory before backing up or migrating.".to_owned())
            } else {
                None
            },
        });
    }

    // 4. System daemon connectivity
    if !input.service_connected {
        findings.push(DiagnosticFinding {
            code: "service.daemon_offline".to_owned(),
            severity: DiagnosticSeverity::Info,
            category: DiagnosticCategory::Service,
            title: "System service is offline".to_owned(),
            summary: input
                .service_reason
                .clone()
                .unwrap_or_else(|| "Privileged operations require onlyfox-daemon over system D-Bus.".to_owned()),
            remediation: Some("Read-only inspection and profile discovery remain available. Start or install onlyfox-daemon for APT/repository changes.".to_owned()),
        });
    }

    findings.sort_by(|a, b| {
        severity_rank(a.severity)
            .cmp(&severity_rank(b.severity))
            .then_with(|| a.category.cmp(&b.category))
            .then_with(|| a.code.cmp(&b.code))
    });

    let error_count = findings
        .iter()
        .filter(|f| f.severity == DiagnosticSeverity::Error)
        .count();
    let warning_count = findings
        .iter()
        .filter(|f| f.severity == DiagnosticSeverity::Warning)
        .count();
    let info_count = findings
        .iter()
        .filter(|f| f.severity == DiagnosticSeverity::Info)
        .count();

    DiagnosticsReport {
        findings,
        error_count,
        warning_count,
        info_count,
    }
}

fn severity_rank(s: DiagnosticSeverity) -> u8 {
    match s {
        DiagnosticSeverity::Error => 0,
        DiagnosticSeverity::Warning => 1,
        DiagnosticSeverity::Info => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use onlyfox_core::{DetectionConfidence, FirefoxChannel, InstallationId, UpdateMechanism};

    #[test]
    fn evaluates_conflicts_broken_installs_and_sorting() {
        let broken = Installation {
            id: InstallationId("apt:firefox-beta".to_owned()),
            version: Some("163.0b1".to_owned()),
            channel: FirefoxChannel::Beta,
            source: InstallSource::Apt,
            package_id: Some("firefox-beta".to_owned()),
            executable_path: None,
            install_location: None,
            ownership: PackageOwnership::PackageManager {
                manager: "dpkg/apt".to_owned(),
                origin: Some("packages.mozilla.org".to_owned()),
                scope: Some("system".to_owned()),
                transitional_to: None,
            },
            architecture: Some("amd64".to_owned()),
            update_mechanism: UpdateMechanism::Apt,
            health: InstallationHealth::Broken,
            confidence: DetectionConfidence::Medium,
            is_default_command: false,
            diagnostics: Vec::new(),
        };

        let wrapper = Installation {
            id: InstallationId("apt:firefox".to_owned()),
            health: InstallationHealth::Warning,
            ownership: PackageOwnership::PackageManager {
                manager: "dpkg/apt".to_owned(),
                origin: Some("ubuntu-archive".to_owned()),
                scope: Some("system".to_owned()),
                transitional_to: Some(InstallSource::Snap),
            },
            ..broken.clone()
        };

        let input = DiagnosticsInput {
            installations: vec![broken, wrapper],
            detection_diagnostics: Vec::new(),
            repo_configured: true,
            signing_key_valid: false,
            signing_key_present: true,
            repo_conflicts: vec![(
                "apt.conflicting_pin_rules".to_owned(),
                "Multiple priority values found".to_owned(),
            )],
            repo_notes: vec!["fingerprint mismatch".to_owned()],
            profile_diagnostics: vec![(
                DiagnosticSeverity::Warning,
                "profiles.external_symlinks_skipped".to_owned(),
                "Skipped 1 symlink".to_owned(),
            )],
            service_connected: false,
            service_reason: Some("not running".to_owned()),
        };

        let report = evaluate_diagnostics(&input);
        assert!(report.error_count >= 3);
        assert!(report.warning_count >= 2);
        assert!(report.info_count >= 2);
        // Errors must appear before warnings and info.
        assert_eq!(report.findings[0].severity, DiagnosticSeverity::Error);
    }
}
