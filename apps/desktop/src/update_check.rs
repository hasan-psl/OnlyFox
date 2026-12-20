//! Source-sensitive, read-only update checks and local timestamp cache.
//!
//! Never runs privileged commands or modifies system state:
//! - APT: inspects `apt-cache policy <pkg>` and compares versions via `dpkg --compare-versions`.
//! - Snap: inspects `snap refresh --list` (read-only store query).
//! - Flatpak: inspects `flatpak remote-ls --updates --columns=...`.
//! - AppImage: honestly reports that standalone AppImages lack a unified index.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use onlyfox_core::{CommandSpec, ExecError, InstallSource, Installation, ProcessRunner};
use onlyfox_pkg_apt::AptPackageInspector;
use onlyfox_ui::UpdateCheckState;

const CACHE_FILENAME: &str = "update-checks.tsv";

/// Query available updates for a single `inst` using its owning source backend.
pub(crate) fn check_installation_update(
    inst: &Installation,
    runner: &Arc<dyn ProcessRunner>,
) -> UpdateCheckState {
    let checked_at = now_epoch_secs();
    match inst.source {
        InstallSource::Apt => check_apt(inst, runner, checked_at),
        InstallSource::Snap => check_snap(inst, runner, checked_at),
        InstallSource::Flatpak => check_flatpak(inst, runner, checked_at),
        InstallSource::AppImage => UpdateCheckState::Unavailable {
            reason: "Standalone AppImage files do not expose a unified update index.".to_owned(),
            checked_at_epoch: checked_at,
        },
    }
}

fn check_apt(
    inst: &Installation,
    runner: &Arc<dyn ProcessRunner>,
    checked_at: u64,
) -> UpdateCheckState {
    let inspector = AptPackageInspector::new(Arc::clone(runner));
    let policy = match inspector.inspect_policy(inst.channel) {
        Ok(p) => p,
        Err(err) => {
            return UpdateCheckState::Unavailable {
                reason: format!("APT update check failed: {err}"),
                checked_at_epoch: checked_at,
            };
        }
    };

    let installed = policy
        .installed_version
        .clone()
        .or_else(|| inst.version.clone())
        .unwrap_or_else(|| "unknown".to_owned());
    let Some(candidate) = policy.candidate_version.clone() else {
        return UpdateCheckState::Unavailable {
            reason: "No candidate version found in local APT cache.".to_owned(),
            checked_at_epoch: checked_at,
        };
    };

    let is_newer = compare_dpkg_version_gt(runner, &candidate, &installed);
    let note = Some("Checked local APT package cache.".to_owned());
    if is_newer {
        UpdateCheckState::UpdateAvailable {
            installed_version: installed,
            latest_version: candidate,
            checked_at_epoch: checked_at,
            note,
        }
    } else {
        UpdateCheckState::UpToDate {
            installed_version: installed,
            latest_version: candidate,
            checked_at_epoch: checked_at,
            note,
        }
    }
}

fn compare_dpkg_version_gt(
    runner: &Arc<dyn ProcessRunner>,
    candidate: &str,
    installed: &str,
) -> bool {
    if candidate == installed {
        return false;
    }
    let spec = CommandSpec::new("dpkg", ["--compare-versions", candidate, "gt", installed]);
    match runner.run(&spec) {
        Ok(out) => out.success(),
        Err(_) => candidate != installed,
    }
}

fn check_snap(
    inst: &Installation,
    runner: &Arc<dyn ProcessRunner>,
    checked_at: u64,
) -> UpdateCheckState {
    let pkg = inst.package_id.as_deref().unwrap_or("firefox");
    let installed = inst.version.clone().unwrap_or_else(|| "unknown".to_owned());

    let spec = CommandSpec::new("snap", ["refresh", "--list"]);
    let out = match runner.run(&spec) {
        Ok(o) => o,
        Err(ExecError::NotFound { .. }) => {
            return UpdateCheckState::Unavailable {
                reason: "snap command is not available on this host.".to_owned(),
                checked_at_epoch: checked_at,
            };
        }
        Err(err) => {
            return UpdateCheckState::Unavailable {
                reason: format!("Snap update check failed: {err}"),
                checked_at_epoch: checked_at,
            };
        }
    };

    let stdout = out.stdout_lossy();
    let stderr = out.stderr_lossy();
    if !out.success() && !stderr.to_ascii_lowercase().contains("up to date") {
        let detail = stderr.trim();
        return UpdateCheckState::Unavailable {
            reason: if detail.is_empty() {
                "snap refresh --list returned an error.".to_owned()
            } else {
                detail.to_owned()
            },
            checked_at_epoch: checked_at,
        };
    }

    if let Some(latest) = parse_snap_refresh_list(&stdout, pkg) {
        UpdateCheckState::UpdateAvailable {
            installed_version: installed,
            latest_version: latest,
            checked_at_epoch: checked_at,
            note: Some("Checked Snap Store refresh list.".to_owned()),
        }
    } else {
        UpdateCheckState::UpToDate {
            installed_version: installed.clone(),
            latest_version: installed,
            checked_at_epoch: checked_at,
            note: Some("No pending refresh reported by snapd.".to_owned()),
        }
    }
}

fn parse_snap_refresh_list(stdout: &str, pkg: &str) -> Option<String> {
    for raw in stdout.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("Name ") || line.starts_with("Name\t") {
            continue;
        }
        let mut cols = line.split_whitespace();
        let name = cols.next()?;
        let version = cols.next()?;
        if name == pkg {
            return Some(version.to_owned());
        }
    }
    None
}

fn check_flatpak(
    inst: &Installation,
    runner: &Arc<dyn ProcessRunner>,
    checked_at: u64,
) -> UpdateCheckState {
    let app_id = inst.package_id.as_deref().unwrap_or("org.mozilla.firefox");
    let installed = inst.version.clone().unwrap_or_else(|| "unknown".to_owned());

    let spec = CommandSpec::new(
        "flatpak",
        [
            "remote-ls",
            "--updates",
            "--columns=application:f,version:f,branch:f,arch:f",
        ],
    );
    let out = match runner.run(&spec) {
        Ok(o) => o,
        Err(ExecError::NotFound { .. }) => {
            return UpdateCheckState::Unavailable {
                reason: "flatpak command is not available on this host.".to_owned(),
                checked_at_epoch: checked_at,
            };
        }
        Err(err) => {
            return UpdateCheckState::Unavailable {
                reason: format!("Flatpak update check failed: {err}"),
                checked_at_epoch: checked_at,
            };
        }
    };

    if !out.success() {
        let detail = out.stderr_lossy();
        let trimmed = detail.trim();
        return UpdateCheckState::Unavailable {
            reason: if trimmed.is_empty() {
                "flatpak remote-ls --updates failed.".to_owned()
            } else {
                trimmed.to_owned()
            },
            checked_at_epoch: checked_at,
        };
    }

    let branch_hint = inst.id.0.rsplit(':').next();
    if let Some(latest) = parse_flatpak_updates(&out.stdout_lossy(), app_id, branch_hint) {
        UpdateCheckState::UpdateAvailable {
            installed_version: installed,
            latest_version: latest,
            checked_at_epoch: checked_at,
            note: Some("Checked Flatpak remote updates.".to_owned()),
        }
    } else {
        UpdateCheckState::UpToDate {
            installed_version: installed.clone(),
            latest_version: installed,
            checked_at_epoch: checked_at,
            note: Some("No pending Flatpak updates reported.".to_owned()),
        }
    }
}

fn parse_flatpak_updates(stdout: &str, app_id: &str, branch_hint: Option<&str>) -> Option<String> {
    for raw in stdout.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 3 {
            continue;
        }
        let app = cols[0].trim();
        let ver = cols[1].trim();
        let branch = cols[2].trim();
        if app == app_id && branch_hint.is_none_or(|b| b == branch) && !ver.is_empty() {
            return Some(ver.to_owned());
        }
    }
    None
}

/// Lightweight tab-separated persistence for per-installation update check state.
pub(crate) struct UpdateCheckCache {
    path: PathBuf,
    entries: BTreeMap<String, UpdateCheckState>,
}

impl UpdateCheckCache {
    pub(crate) fn load(cache_dir: &Path) -> Self {
        let path = cache_dir.join(CACHE_FILENAME);
        let mut entries = BTreeMap::new();
        if let Ok(content) = fs::read_to_string(&path) {
            for line in content.lines() {
                if let Some((id, state)) = decode_row(line) {
                    entries.insert(id, state);
                }
            }
        }
        Self { path, entries }
    }

    pub(crate) fn get(&self, id: &str) -> UpdateCheckState {
        self.entries
            .get(id)
            .cloned()
            .unwrap_or(UpdateCheckState::NotChecked)
    }

    pub(crate) fn set(&mut self, id: String, state: UpdateCheckState) {
        self.entries.insert(id, state);
        if let Err(err) = self.save() {
            tracing::warn!(error = %err, path = %self.path.display(), "failed to persist update check cache");
        }
    }

    fn save(&self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut buf = String::new();
        for (id, state) in &self.entries {
            if let Some(line) = encode_row(id, state) {
                buf.push_str(&line);
                buf.push('\n');
            }
        }
        let tmp = self.path.with_extension("tsv.tmp");
        fs::write(&tmp, buf)?;
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

fn sanitize_field(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

fn encode_row(id: &str, state: &UpdateCheckState) -> Option<String> {
    let id = sanitize_field(id);
    match state {
        UpdateCheckState::NotChecked => None,
        UpdateCheckState::UpToDate {
            installed_version,
            latest_version,
            checked_at_epoch,
            note,
        } => Some(format!(
            "{id}\tup_to_date\t{checked_at_epoch}\t{}\t{}\t{}",
            sanitize_field(installed_version),
            sanitize_field(latest_version),
            sanitize_field(note.as_deref().unwrap_or(""))
        )),
        UpdateCheckState::UpdateAvailable {
            installed_version,
            latest_version,
            checked_at_epoch,
            note,
        } => Some(format!(
            "{id}\tupdate_available\t{checked_at_epoch}\t{}\t{}\t{}",
            sanitize_field(installed_version),
            sanitize_field(latest_version),
            sanitize_field(note.as_deref().unwrap_or(""))
        )),
        UpdateCheckState::Unavailable {
            reason,
            checked_at_epoch,
        } => Some(format!(
            "{id}\tunavailable\t{checked_at_epoch}\t{}",
            sanitize_field(reason)
        )),
    }
}

fn decode_row(line: &str) -> Option<(String, UpdateCheckState)> {
    let mut parts = line.split('\t');
    let id = parts.next()?.to_owned();
    let kind = parts.next()?;
    let checked_at_epoch = parts.next()?.parse::<u64>().ok()?;
    match kind {
        "up_to_date" => {
            let installed_version = parts.next()?.to_owned();
            let latest_version = parts.next()?.to_owned();
            let note = parts
                .next()
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            Some((
                id,
                UpdateCheckState::UpToDate {
                    installed_version,
                    latest_version,
                    checked_at_epoch,
                    note,
                },
            ))
        }
        "update_available" => {
            let installed_version = parts.next()?.to_owned();
            let latest_version = parts.next()?.to_owned();
            let note = parts
                .next()
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            Some((
                id,
                UpdateCheckState::UpdateAvailable {
                    installed_version,
                    latest_version,
                    checked_at_epoch,
                    note,
                },
            ))
        }
        "unavailable" => {
            let reason = parts.next()?.to_owned();
            Some((
                id,
                UpdateCheckState::Unavailable {
                    reason,
                    checked_at_epoch,
                },
            ))
        }
        _ => None,
    }
}

pub(crate) fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_snap_refresh_list_entry() {
        let stdout = "Name     Version   Rev   Size   Publisher  Notes\nfirefox  163.0-1   5500  260MB  mozilla✓   -\n";
        assert_eq!(
            parse_snap_refresh_list(stdout, "firefox"),
            Some("163.0-1".to_owned())
        );
        assert_eq!(parse_snap_refresh_list(stdout, "thunderbird"), None);
    }

    #[test]
    fn parses_flatpak_updates_matching_branch() {
        let stdout = "org.mozilla.firefox\t163.0.1\tstable\tx86_64\norg.mozilla.firefox\t164.0b1\tbeta\tx86_64\n";
        assert_eq!(
            parse_flatpak_updates(stdout, "org.mozilla.firefox", Some("stable")),
            Some("163.0.1".to_owned())
        );
        assert_eq!(
            parse_flatpak_updates(stdout, "org.mozilla.firefox", Some("esr")),
            None
        );
    }

    #[test]
    fn cache_round_trips_states() {
        let state = UpdateCheckState::UpdateAvailable {
            installed_version: "162.0.1".to_owned(),
            latest_version: "163.0.0".to_owned(),
            checked_at_epoch: 1_797_700_000,
            note: Some("Checked local APT package cache.".to_owned()),
        };
        let encoded = encode_row("apt:firefox", &state);
        assert!(encoded.is_some());
        let decoded = encoded.as_deref().and_then(decode_row);
        assert_eq!(decoded, Some(("apt:firefox".to_owned(), state)));
    }
}
