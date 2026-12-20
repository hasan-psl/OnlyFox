//! Composition-root adapter implementing [`BackendPort`] for `onlyfox-desktop`.
//!
//! Bridges local read-only subsystems (`onlyfox-detection`, `onlyfox-profiles`,
//! `onlyfox-pkg-apt` read-only verification, `onlyfox-diagnostics`) and routes
//! all privileged mutations strictly through `onlyfox-ipc::SystemServiceClient`
//! to `onlyfox-daemon`. Never executes privileged commands directly and never
//! fabricates successful results on failure.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use onlyfox_core::{
    DetectionConfidence, DiagnosticSeverity, FirefoxChannel, InstallSource, Installation,
    InstallationHealth, PackageOwnership, ProcessRunner, SourcePolicySupport, StdProcessRunner,
    UpdateMechanism,
};
use onlyfox_detection::DetectionEngine;
use onlyfox_diagnostics::{DiagnosticsInput, evaluate_diagnostics};
use onlyfox_ipc::{
    ChannelDto, ServiceCallOutcome, SourcePreferenceDto, with_system_client_blocking,
};
use onlyfox_pkg_apt::repository::{AptRepositoryManager, RepoSourceFormat, RepositoryAvailability};
use onlyfox_profiles::{ProfileDiscoverer, ProfileLockState, ProfileRootKind};
use onlyfox_ui::{
    AppSnapshot, AptPreferenceChoice, BackendPort, CommandResult, CommandStatus, DiagnosticRow,
    FirefoxChannelChoice, InstallationRow, PolicyCardView, ProfileRow, RepoSourceEntryRow,
    RepositoryView, RowTone, ServiceInstallInfo, ServiceStatus, SourceSummaryRow, UpdateCheckState,
    UserCommand, format_bytes,
};

use crate::process_control::{find_running_pids, force_stop_installation};
use crate::service_client::probe_service_status;
use crate::update_check::{UpdateCheckCache, check_installation_update};

/// Desktop composition-root backend executed off the GTK main thread.
pub(crate) struct DesktopBackend {
    runner: Arc<dyn ProcessRunner>,
    update_cache: Mutex<UpdateCheckCache>,
}

impl DesktopBackend {
    pub(crate) fn new(cache_dir: &Path) -> Self {
        Self {
            runner: Arc::new(StdProcessRunner),
            update_cache: Mutex::new(UpdateCheckCache::load(cache_dir)),
        }
    }

    fn build_snapshot(&self, check_remote: bool) -> AppSnapshot {
        let mut subsystem_errors = Vec::new();
        let service_status = probe_service_status();

        // 1. Read-only multi-source Firefox installation detection.
        let detect_report = DetectionEngine::default_linux().scan();
        let sources: Vec<SourceSummaryRow> = detect_report
            .sources
            .iter()
            .map(|s| SourceSummaryRow {
                source_label: source_label(s.source).to_owned(),
                available: s.available,
                count: s.count,
            })
            .collect();
        let installations: Vec<InstallationRow> = {
            let cache_guard = self.update_cache.lock().ok();
            detect_report
                .installations
                .iter()
                .map(|inst| {
                    let update_status = cache_guard
                        .as_ref()
                        .map(|c| c.get(&inst.id.0))
                        .unwrap_or(UpdateCheckState::NotChecked);
                    let running_pids = find_running_pids(inst);
                    map_installation(inst, update_status, running_pids)
                })
                .collect()
        };

        // 2. Read-only unprivileged user profile discovery.
        let profile_report = ProfileDiscoverer::default_user().discover();
        let mut profile_diags_for_engine = Vec::new();
        for d in &profile_report.diagnostics {
            if d.severity != DiagnosticSeverity::Info {
                subsystem_errors.push(format!("Profiles: {}", d.message));
            }
            profile_diags_for_engine.push((d.severity, d.code.to_owned(), d.message.clone()));
        }
        let mut profiles = Vec::with_capacity(profile_report.profiles.len());
        for p in &profile_report.profiles {
            for d in &p.diagnostics {
                profile_diags_for_engine.push((
                    d.severity,
                    d.code.to_owned(),
                    format!("{}: {}", p.name, d.message),
                ));
            }
            profiles.push(map_profile(p));
        }

        // 3. Read-only APT repository, signing-key fingerprint, and policy inspection.
        let apt_mgr = AptRepositoryManager::new(Arc::clone(&self.runner));
        let repo_ver = apt_mgr.verify_repository_with_availability(check_remote);

        let discovered_sources: Vec<RepoSourceEntryRow> = repo_ver
            .discovered_sources
            .iter()
            .map(|s| RepoSourceEntryRow {
                path: s.display_path.clone(),
                format_label: match s.format {
                    RepoSourceFormat::Deb822 => "deb822 .sources".to_owned(),
                    RepoSourceFormat::LegacyList => "legacy .list".to_owned(),
                },
                managed_by_onlyfox: s.managed_by_onlyfox,
                enabled: s.enabled,
                signed_by: s.signed_by.clone(),
            })
            .collect();

        let has_onlyfox_managed_repo = repo_ver
            .discovered_sources
            .iter()
            .any(|s| s.managed_by_onlyfox);
        let has_external_mozilla_repo = repo_ver
            .discovered_sources
            .iter()
            .any(|s| !s.managed_by_onlyfox);

        let (availability_label, availability_tone) = match &repo_ver.availability {
            RepositoryAvailability::Available => ("Reachable".to_owned(), RowTone::Success),
            RepositoryAvailability::Unreachable(err) => {
                subsystem_errors.push(format!("Repository check: {err}"));
                ("Unreachable".to_owned(), RowTone::Warning)
            }
            RepositoryAvailability::Unknown(_) => ("Not checked".to_owned(), RowTone::Neutral),
        };

        let key_fingerprints = repo_ver
            .key_verification
            .as_ref()
            .map(|k| k.fingerprints.clone())
            .unwrap_or_default();

        let repo_conflicts: Vec<String> = repo_ver
            .conflicts
            .iter()
            .map(|c| format!("[{}] {}", c.code, c.message))
            .collect();

        let repository = RepositoryView {
            repo_configured: repo_ver.repo_configured,
            source_file: repo_ver.source_file.clone(),
            discovered_sources,
            signing_key_valid: repo_ver.signing_key_valid,
            signing_key_path: repo_ver.signing_key_path.clone(),
            key_fingerprints,
            conflicts: repo_conflicts,
            availability_label,
            availability_tone,
            notes: repo_ver.notes.clone(),
            has_onlyfox_managed_repo,
            has_external_mozilla_repo,
            host_arch: detect_host_deb_arch().to_owned(),
        };

        // 4. Independent per-source policy cards (APT never controls Snap/Flatpak/AppImage).
        let apt_rules: Vec<String> = repo_ver
            .policy_status
            .rules
            .iter()
            .map(|r| {
                format!(
                    "{} — {} | {} (priority {})",
                    r.file, r.package, r.pin, r.priority
                )
            })
            .collect();

        let policies = vec![
            PolicyCardView {
                source_label: "APT".to_owned(),
                support_label: "Supported".to_owned(),
                support_tone: RowTone::Success,
                scope_note: "APT pinning controls APT packages only; it never controls Snap or Flatpak updates.".to_owned(),
                rules: apt_rules,
                conflicts: repo_ver.policy_status.conflicts.clone(),
                is_apt_editable: true,
            },
            PolicyCardView {
                source_label: "Snap".to_owned(),
                support_label: support_label(SourcePolicySupport::ReadOnly).to_owned(),
                support_tone: RowTone::Neutral,
                scope_note: "Controlled by snapd channel tracking and refresh holds, not APT preferences.".to_owned(),
                rules: Vec::new(),
                conflicts: Vec::new(),
                is_apt_editable: false,
            },
            PolicyCardView {
                source_label: "Flatpak".to_owned(),
                support_label: support_label(SourcePolicySupport::ReadOnly).to_owned(),
                support_tone: RowTone::Neutral,
                scope_note: "Controlled by Flatpak remotes, branches, and masks, not APT preferences.".to_owned(),
                rules: Vec::new(),
                conflicts: Vec::new(),
                is_apt_editable: false,
            },
            PolicyCardView {
                source_label: "AppImage".to_owned(),
                support_label: support_label(SourcePolicySupport::Unsupported).to_owned(),
                support_tone: RowTone::Neutral,
                scope_note: "Standalone user-managed AppImages do not use system package-manager pinning.".to_owned(),
                rules: Vec::new(),
                conflicts: Vec::new(),
                is_apt_editable: false,
            },
        ];

        // 5. Pure stateless diagnostics engine.
        let service_reason = match &service_status {
            ServiceStatus::Connected { .. } => None,
            ServiceStatus::Unavailable { reason } => Some(reason.clone()),
        };
        let diag_report = evaluate_diagnostics(&DiagnosticsInput {
            installations: detect_report.installations,
            detection_diagnostics: detect_report.diagnostics,
            repo_configured: repo_ver.repo_configured,
            signing_key_valid: repo_ver.signing_key_valid,
            signing_key_present: repo_ver.signing_key_path.is_some(),
            repo_conflicts: repo_ver
                .conflicts
                .iter()
                .map(|c| (c.code.to_owned(), c.message.clone()))
                .collect(),
            repo_notes: repo_ver.notes,
            profile_diagnostics: profile_diags_for_engine,
            service_connected: service_status.is_connected(),
            service_reason,
        });

        let diagnostics: Vec<DiagnosticRow> = diag_report
            .findings
            .into_iter()
            .map(|f| {
                let (severity_label, severity_tone) = match f.severity {
                    DiagnosticSeverity::Error => ("Error", RowTone::Error),
                    DiagnosticSeverity::Warning => ("Warning", RowTone::Warning),
                    DiagnosticSeverity::Info => ("Info", RowTone::Neutral),
                };
                DiagnosticRow {
                    code: f.code,
                    severity_label: severity_label.to_owned(),
                    severity_tone,
                    category_label: f.category.label().to_owned(),
                    title: f.title,
                    summary: f.summary,
                    remediation: f.remediation,
                }
            })
            .collect();

        AppSnapshot {
            service_status,
            service_install: inspect_service_install(),
            last_scan_label: format_utc_timestamp(),
            sources,
            installations,
            profiles,
            repository,
            policies,
            diagnostics,
            error_count: diag_report.error_count,
            warning_count: diag_report.warning_count,
            subsystem_errors,
        }
    }

    fn execute_daemon_call(
        &self,
        op: impl FnOnce(
            onlyfox_ipc::SystemServiceClient,
            String,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = ServiceCallOutcome<onlyfox_ipc::OpReportDto>>>,
        >,
    ) -> CommandResult {
        let cancel_id = format!("onlyfox-ui-{}", unique_id());
        let outcome = with_system_client_blocking(|client| op(client, cancel_id));

        match outcome {
            ServiceCallOutcome::Succeeded(report) => {
                // Always refresh live state after a genuine daemon success.
                let snapshot = self.build_snapshot(false);
                CommandResult {
                    status: CommandStatus::Succeeded,
                    message: report.summary,
                    snapshot: Some(snapshot),
                }
            }
            ServiceCallOutcome::ServiceUnavailable(msg) => CommandResult {
                status: CommandStatus::ServiceUnavailable,
                message: msg,
                snapshot: Some(self.build_snapshot(false)),
            },
            ServiceCallOutcome::AuthorizationDenied(msg) => CommandResult {
                status: CommandStatus::AuthorizationDenied,
                message: msg,
                snapshot: None,
            },
            ServiceCallOutcome::Interrupted(msg) => CommandResult {
                status: CommandStatus::Interrupted,
                message: msg,
                snapshot: None,
            },
            ServiceCallOutcome::Unsupported(msg) => CommandResult {
                status: CommandStatus::Unsupported,
                message: msg,
                snapshot: None,
            },
            ServiceCallOutcome::Failed(msg) => CommandResult {
                status: CommandStatus::Failed,
                message: msg,
                snapshot: None,
            },
        }
    }
}

impl BackendPort for DesktopBackend {
    fn execute(&self, command: UserCommand) -> CommandResult {
        match command {
            UserCommand::RefreshAll => CommandResult {
                status: CommandStatus::Succeeded,
                message: "Scan complete.".to_owned(),
                snapshot: Some(self.build_snapshot(false)),
            },
            UserCommand::CheckRepoAvailability => {
                let snap = self.build_snapshot(true);
                let msg = format!(
                    "Repository availability: {}",
                    snap.repository.availability_label
                );
                let status = if snap.repository.availability_label == "Reachable" {
                    CommandStatus::Succeeded
                } else {
                    CommandStatus::Failed
                };
                CommandResult {
                    status,
                    message: msg,
                    snapshot: Some(snap),
                }
            }
            UserCommand::AddMozillaRepository { arch } => {
                self.execute_daemon_call(|client, cid| {
                    Box::pin(async move { client.add_mozilla_repository(&arch, &cid).await })
                })
            }
            UserCommand::RemoveMozillaRepository => self.execute_daemon_call(|client, cid| {
                Box::pin(async move { client.remove_mozilla_repository(&cid).await })
            }),
            UserCommand::ApplyAptPreference { preference } => {
                let dto = match preference {
                    AptPreferenceChoice::PreferMozillaApt => SourcePreferenceDto::PreferMozillaApt,
                    AptPreferenceChoice::PreferDistroDefault => {
                        SourcePreferenceDto::PreferDistroDefault
                    }
                    AptPreferenceChoice::NoPreference => SourcePreferenceDto::NoPreference,
                };
                self.execute_daemon_call(|client, cid| {
                    Box::pin(async move { client.apply_source_preference(dto, &cid).await })
                })
            }
            UserCommand::InstallFirefoxApt { channel } => {
                let dto = map_channel_dto(channel);
                self.execute_daemon_call(|client, cid| {
                    Box::pin(async move { client.install_firefox(dto, &cid).await })
                })
            }
            UserCommand::UpdateFirefoxApt { channel } => {
                let dto = map_channel_dto(channel);
                let result = self.execute_daemon_call(|client, cid| {
                    Box::pin(async move { client.update_firefox(dto, &cid).await })
                });
                if result.status == CommandStatus::Succeeded {
                    // Refresh cached update status for matching APT installation(s).
                    let report = DetectionEngine::default_linux().scan();
                    for inst in &report.installations {
                        if inst.source == InstallSource::Apt
                            && map_apt_channel(inst.channel) == Some(channel)
                        {
                            let fresh = check_installation_update(inst, &self.runner);
                            if let Ok(mut cache) = self.update_cache.lock() {
                                cache.set(inst.id.0.clone(), fresh);
                            }
                        }
                    }
                    return CommandResult {
                        status: result.status,
                        message: result.message,
                        snapshot: Some(self.build_snapshot(false)),
                    };
                }
                result
            }
            UserCommand::RemoveFirefoxApt { channel } => {
                let dto = map_channel_dto(channel);
                self.execute_daemon_call(|client, cid| {
                    Box::pin(async move { client.remove_firefox(dto, &cid).await })
                })
            }
            UserCommand::CheckInstallationUpdate { installation_id } => {
                let report = DetectionEngine::default_linux().scan();
                let Some(inst) = report
                    .installations
                    .iter()
                    .find(|i| i.id.0 == installation_id)
                else {
                    return CommandResult {
                        status: CommandStatus::Failed,
                        message: format!("Installation '{installation_id}' is no longer present."),
                        snapshot: Some(self.build_snapshot(false)),
                    };
                };

                let state = check_installation_update(inst, &self.runner);
                let (status, message) = match &state {
                    UpdateCheckState::UpdateAvailable { latest_version, .. } => (
                        CommandStatus::Succeeded,
                        format!("Update available: {latest_version}"),
                    ),
                    UpdateCheckState::UpToDate { latest_version, .. } => (
                        CommandStatus::Succeeded,
                        format!("Up to date ({latest_version})"),
                    ),
                    UpdateCheckState::Unavailable { reason, .. } => {
                        (CommandStatus::Unsupported, reason.clone())
                    }
                    UpdateCheckState::NotChecked => (
                        CommandStatus::Failed,
                        "Update check returned no result.".to_owned(),
                    ),
                };
                if let Ok(mut cache) = self.update_cache.lock() {
                    cache.set(installation_id, state);
                }
                CommandResult {
                    status,
                    message,
                    snapshot: Some(self.build_snapshot(false)),
                }
            }
            UserCommand::ForceStopInstallation { installation_id } => {
                let report = DetectionEngine::default_linux().scan();
                let Some(inst) = report
                    .installations
                    .iter()
                    .find(|i| i.id.0 == installation_id)
                else {
                    return CommandResult {
                        status: CommandStatus::Failed,
                        message: format!("Installation '{installation_id}' is no longer present."),
                        snapshot: Some(self.build_snapshot(false)),
                    };
                };

                match force_stop_installation(inst) {
                    Ok(0) => CommandResult {
                        status: CommandStatus::Succeeded,
                        message: "No running instance found.".to_owned(),
                        snapshot: Some(self.build_snapshot(false)),
                    },
                    Ok(count) => CommandResult {
                        status: CommandStatus::Succeeded,
                        message: format!("Force stopped {count} running Firefox process(es)."),
                        snapshot: Some(self.build_snapshot(false)),
                    },
                    Err(err) => CommandResult {
                        status: CommandStatus::Failed,
                        message: err,
                        snapshot: Some(self.build_snapshot(false)),
                    },
                }
            }
        }
    }
}

fn map_channel_dto(channel: FirefoxChannelChoice) -> ChannelDto {
    match channel {
        FirefoxChannelChoice::Stable => ChannelDto::Release,
        FirefoxChannelChoice::Esr => ChannelDto::Esr,
        FirefoxChannelChoice::Beta => ChannelDto::Beta,
        FirefoxChannelChoice::Nightly => ChannelDto::Nightly,
    }
}

fn map_apt_channel(channel: FirefoxChannel) -> Option<FirefoxChannelChoice> {
    match channel {
        FirefoxChannel::Stable => Some(FirefoxChannelChoice::Stable),
        FirefoxChannel::Esr => Some(FirefoxChannelChoice::Esr),
        FirefoxChannel::Beta => Some(FirefoxChannelChoice::Beta),
        FirefoxChannel::Nightly => Some(FirefoxChannelChoice::Nightly),
        FirefoxChannel::Unknown => None,
    }
}

fn map_installation(
    inst: &Installation,
    update_status: UpdateCheckState,
    running_pids: Vec<u32>,
) -> InstallationRow {
    let channel_label = match inst.channel {
        FirefoxChannel::Stable => "Stable",
        FirefoxChannel::Esr => "ESR",
        FirefoxChannel::Beta => "Beta",
        FirefoxChannel::Nightly => "Nightly",
        FirefoxChannel::Unknown => "Unknown",
    };
    let src_label = source_label(inst.source);

    let (health_label, health_tone) = match inst.health {
        InstallationHealth::Healthy => ("Healthy", RowTone::Success),
        InstallationHealth::Warning => ("Warning", RowTone::Warning),
        InstallationHealth::Broken => ("Broken", RowTone::Error),
        InstallationHealth::Unknown => ("Unknown", RowTone::Neutral),
    };

    let ownership_label = match &inst.ownership {
        PackageOwnership::PackageManager {
            manager,
            origin,
            scope,
            transitional_to,
        } => {
            let mut parts = vec![manager.clone()];
            if let Some(o) = origin {
                parts.push(o.clone());
            }
            if let Some(s) = scope {
                parts.push(s.clone());
            }
            if let Some(t) = transitional_to {
                parts.push(format!("transitional → {}", source_label(*t)));
            }
            parts.join(" • ")
        }
        PackageOwnership::UserManaged => "User-managed".to_owned(),
        PackageOwnership::Unknown => "Unknown".to_owned(),
    };

    let update_mechanism_label = match inst.update_mechanism {
        UpdateMechanism::Apt => "APT",
        UpdateMechanism::Snapd => "snapd automatic",
        UpdateMechanism::Flatpak => "Flatpak",
        UpdateMechanism::ManualOrAppImageUpdater => "Manual / AppImage updater",
        UpdateMechanism::Unknown => "Unknown",
    };

    let confidence_label = match inst.confidence {
        DetectionConfidence::High => "High",
        DetectionConfidence::Medium => "Medium",
        DetectionConfidence::Low => "Low",
    };

    let apt_channel = if inst.source == InstallSource::Apt {
        map_apt_channel(inst.channel)
    } else {
        None
    };

    InstallationRow {
        id: inst.id.0.clone(),
        title: format!("Firefox {channel_label}"),
        version: inst.version.clone().unwrap_or_else(|| "unknown".to_owned()),
        channel_label: channel_label.to_owned(),
        source_label: src_label.to_owned(),
        package_id: inst.package_id.clone(),
        architecture: inst.architecture.clone(),
        ownership_label,
        update_mechanism_label: update_mechanism_label.to_owned(),
        health_label: health_label.to_owned(),
        health_tone,
        confidence_label: confidence_label.to_owned(),
        executable_path: inst
            .executable_path
            .as_ref()
            .map(|p| p.display().to_string()),
        install_location: inst
            .install_location
            .as_ref()
            .map(|p| p.display().to_string()),
        is_default_command: inst.is_default_command,
        apt_channel,
        update_status,
        running_pids,
        diagnostics: inst
            .diagnostics
            .iter()
            .map(|d| format!("[{}] {}", d.code, d.message))
            .collect(),
    }
}

fn map_profile(p: &onlyfox_profiles::ProfileMetadata) -> ProfileRow {
    let root_label = match p.root_kind {
        ProfileRootKind::NativeMozilla => "Native (~/.mozilla)",
        ProfileRootKind::NativeXdg => "Native (~/.config/mozilla)",
        ProfileRootKind::Snap => "Snap",
        ProfileRootKind::FlatpakMozilla => "Flatpak (~/.mozilla)",
        ProfileRootKind::FlatpakXdg => "Flatpak (XDG)",
        ProfileRootKind::Custom => "Custom",
    };

    let (lock_label, lock_tone) = match &p.lock.state {
        ProfileLockState::NotLocked => ("Not locked".to_owned(), RowTone::Success),
        ProfileLockState::Active { pid: Some(pid), .. } => {
            (format!("In use (PID {pid})"), RowTone::Warning)
        }
        ProfileLockState::Active { pid: None, .. } => ("In use".to_owned(), RowTone::Warning),
        ProfileLockState::Stale { .. } => ("Stale lock".to_owned(), RowTone::Neutral),
        ProfileLockState::Unknown { .. } => ("Unknown lock".to_owned(), RowTone::Warning),
    };

    let (storage_label, storage_partial) = match &p.storage {
        Some(s) => (format_bytes(s.total_bytes), s.partial),
        None => ("Unavailable".to_owned(), true),
    };

    let associations_label = (!p.associations.is_empty()).then(|| {
        p.associations
            .iter()
            .map(|a| match (&a.install_hash, &a.last_platform_dir) {
                (Some(h), _) => format!("Install {h}{}", if a.locked { " (locked)" } else { "" }),
                (None, Some(dir)) => format!("Last used by {}", dir.display()),
                (None, None) => "Associated install".to_owned(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    });

    ProfileRow {
        id: p.id.0.clone(),
        name: p.name.clone(),
        root_label: root_label.to_owned(),
        path: p.path.display().to_string(),
        registered_in_ini: p.registered_in_ini,
        is_default: p.is_default,
        storage_label,
        storage_partial,
        lock_label,
        lock_tone,
        last_version: p
            .compatibility
            .as_ref()
            .and_then(|c| c.last_version.clone()),
        associations_label,
        diagnostics: p
            .diagnostics
            .iter()
            .map(|d| format!("[{}] {}", d.code, d.message))
            .collect(),
    }
}

fn source_label(source: InstallSource) -> &'static str {
    match source {
        InstallSource::Apt => "APT",
        InstallSource::Snap => "Snap",
        InstallSource::Flatpak => "Flatpak",
        InstallSource::AppImage => "AppImage",
    }
}

fn support_label(support: SourcePolicySupport) -> &'static str {
    match support {
        SourcePolicySupport::Supported => "Supported",
        SourcePolicySupport::ReadOnly => "Read-only",
        SourcePolicySupport::Unsupported => "Unsupported",
    }
}

fn inspect_service_install() -> ServiceInstallInfo {
    use std::path::Path;

    ServiceInstallInfo {
        binary_present: Path::new("/usr/libexec/onlyfox-daemon").is_file(),
        systemd_unit_present: Path::new("/usr/lib/systemd/system/onlyfox-daemon.service").is_file(),
        dbus_conf_present: Path::new("/usr/share/dbus-1/system.d/org.onlyfox.SystemService1.conf")
            .is_file(),
        dbus_service_present: Path::new(
            "/usr/share/dbus-1/system-services/org.onlyfox.SystemService1.service",
        )
        .is_file(),
        polkit_policy_present: Path::new("/usr/share/polkit-1/actions/org.onlyfox.policy")
            .is_file(),
    }
}

fn detect_host_deb_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "i386",
        _ => "amd64",
    }
}

fn unique_id() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn format_utc_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("Unix {secs}")
}
