//! APT package version/candidate inspection (`apt-cache policy`) and
//! APT pinning/preferences analysis (`/etc/apt/preferences.d/*`).
//!
//! Strictly APT-specific: Snap refresh holds and Flatpak remotes are never
//! modeled here or assumed to be governed by APT preferences.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use onlyfox_core::{
    BackendError, ChannelVersionStatus, CommandSpec, DetectionDiagnostic, ExecError,
    FirefoxChannel, InstallSource, ProcessRunner, SourcePolicyCapability, SourcePolicySupport,
    VersionInspector,
};

use crate::repository::allowlisted_package_for_channel;

/// Single version entry from `apt-cache policy`'s `Version table:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AptVersionEntry {
    /// Package version string.
    pub version: String,
    /// Effective APT pin priority (e.g., `1000`, `500`, `-1`).
    pub priority: i32,
    /// Whether this entry is the currently installed version (`***`).
    pub installed: bool,
    /// Repository/archive origins serving this version.
    pub origins: Vec<String>,
}

/// Full parsed `apt-cache policy <package>` output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AptPackagePolicy {
    /// Debian package name.
    pub package: String,
    /// Currently installed version (`None` when `(none)`).
    pub installed_version: Option<String>,
    /// Candidate version selected by APT (`None` when `(none)`).
    pub candidate_version: Option<String>,
    /// All entries from the version table.
    pub versions: Vec<AptVersionEntry>,
}

impl AptPackagePolicy {
    /// Whether a newer/different candidate version exists compared to installed.
    pub fn update_available(&self) -> bool {
        match (&self.installed_version, &self.candidate_version) {
            (Some(inst), Some(cand)) => inst != cand,
            _ => false,
        }
    }

    /// Distinct repository origin labels serving the candidate or installed version.
    pub fn origins(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        for entry in &self.versions {
            for origin in &entry.origins {
                set.insert(normalize_origin(origin));
            }
        }
        set.into_iter().collect()
    }

    /// Origin label for the currently installed version, preferring remote archives
    /// over `/var/lib/dpkg/status`.
    pub fn installed_origin(&self) -> Option<String> {
        let entry = self.versions.iter().find(|v| v.installed)?;
        entry
            .origins
            .iter()
            .find(|o| *o != "/var/lib/dpkg/status")
            .or_else(|| entry.origins.first())
            .map(|o| normalize_origin(o))
    }
}

/// Normalize a raw APT archive line to a concise origin label.
fn normalize_origin(line: &str) -> String {
    if line.contains("packages.mozilla.org") {
        "packages.mozilla.org".to_owned()
    } else if line.contains("archive.ubuntu.com") || line.contains("ubuntu.com") {
        "ubuntu-archive".to_owned()
    } else if line.contains("launchpadcontent.net") || line.contains("launchpad.net") {
        "launchpad-ppa".to_owned()
    } else {
        line.to_owned()
    }
}

/// Parse locale-independent `apt-cache policy <package>` output (run with `LC_ALL=C.UTF-8`).
pub fn parse_apt_cache_policy(stdout: &str) -> Vec<AptPackagePolicy> {
    let mut results = Vec::new();
    let mut current: Option<AptPackagePolicy> = None;
    let mut in_table = false;

    for raw in stdout.lines() {
        if raw.trim().is_empty() {
            continue;
        }
        let is_indented = raw.starts_with(' ') || raw.starts_with('\t');
        let trimmed = raw.trim();

        if !is_indented && trimmed.ends_with(':') {
            if let Some(prev) = current.take() {
                results.push(prev);
            }
            let pkg = trimmed.trim_end_matches(':').trim().to_owned();
            current = Some(AptPackagePolicy {
                package: pkg,
                installed_version: None,
                candidate_version: None,
                versions: Vec::new(),
            });
            in_table = false;
            continue;
        }

        let Some(policy) = current.as_mut() else {
            continue;
        };

        if let Some(rest) = trimmed.strip_prefix("Installed:") {
            let val = rest.trim();
            if val != "(none)" && !val.is_empty() {
                policy.installed_version = Some(val.to_owned());
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Candidate:") {
            let val = rest.trim();
            if val != "(none)" && !val.is_empty() {
                policy.candidate_version = Some(val.to_owned());
            }
            continue;
        }
        if trimmed == "Version table:" {
            in_table = true;
            continue;
        }

        if in_table {
            if let Some(rest) = trimmed.strip_prefix("***") {
                if let Some((ver, prio)) = parse_version_header(rest.trim()) {
                    policy.versions.push(AptVersionEntry {
                        version: ver,
                        priority: prio,
                        installed: true,
                        origins: Vec::new(),
                    });
                }
            } else if is_origin_line(raw, trimmed) {
                // Origin line beneath a version header (7 or 8 leading spaces in apt-cache).
                if let Some(entry) = policy.versions.last_mut() {
                    let origin = trimmed
                        .split_once(' ')
                        .map(|(_, rest)| rest.trim())
                        .unwrap_or(trimmed);
                    entry.origins.push(origin.to_owned());
                }
            } else if let Some((ver, prio)) = parse_version_header(trimmed) {
                policy.versions.push(AptVersionEntry {
                    version: ver,
                    priority: prio,
                    installed: false,
                    origins: Vec::new(),
                });
            }
        }
    }

    if let Some(last) = current {
        results.push(last);
    }

    results
}

fn is_origin_line(raw: &str, trimmed: &str) -> bool {
    if !raw.starts_with("      ") {
        return false;
    }
    let Some((first, rest)) = trimmed.split_once(' ') else {
        return false;
    };
    first.parse::<i32>().is_ok() && (rest.contains("://") || rest.starts_with('/'))
}

fn parse_version_header(text: &str) -> Option<(String, i32)> {
    let mut parts = text.split_whitespace();
    let version = parts.next()?.to_owned();
    let priority = parts.next()?.parse::<i32>().ok()?;
    Some((version, priority))
}

/// Single APT pinning rule parsed from `/etc/apt/preferences.d/*`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AptPinRule {
    /// File path (relative to `/`) declaring this rule.
    pub file: String,
    /// `Package:` selector value.
    pub package: String,
    /// `Pin:` expression value.
    pub pin: String,
    /// `Pin-Priority:` numeric value.
    pub priority: i32,
}

impl AptPinRule {
    /// Whether this rule applies to Firefox packages (or wildcard `*`).
    pub fn affects_firefox(&self) -> bool {
        self.package
            .split_whitespace()
            .any(|p| p == "*" || p == "firefox" || p.starts_with("firefox-"))
    }
}

/// Summary of Firefox-affecting APT preferences and detected conflicts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AptPolicyStatus {
    /// All Firefox-affecting pin rules discovered in `etc/apt/preferences.d/`.
    pub rules: Vec<AptPinRule>,
    /// Human-readable conflict or duplication diagnostics.
    pub conflicts: Vec<String>,
}

/// Parse APT preference stanzas from a single file's content.
pub fn parse_apt_preferences(display_file: &str, content: &str) -> Vec<AptPinRule> {
    let mut rules = Vec::new();
    let mut pkg: Option<String> = None;
    let mut pin: Option<String> = None;
    let mut prio: Option<i32> = None;

    let flush = |rules: &mut Vec<AptPinRule>,
                 pkg: &mut Option<String>,
                 pin: &mut Option<String>,
                 prio: &mut Option<i32>| {
        if let (Some(p), Some(pi), Some(pr)) = (pkg.take(), pin.take(), prio.take()) {
            rules.push(AptPinRule {
                file: display_file.to_owned(),
                package: p,
                pin: pi,
                priority: pr,
            });
        } else {
            *pkg = None;
            *pin = None;
            *prio = None;
        }
    };

    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() {
            flush(&mut rules, &mut pkg, &mut pin, &mut prio);
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "package" => pkg = Some(v.trim().to_owned()),
                "pin" => pin = Some(v.trim().to_owned()),
                "pin-priority" => prio = v.trim().parse::<i32>().ok(),
                _ => {}
            }
        }
    }
    flush(&mut rules, &mut pkg, &mut pin, &mut prio);

    rules
}

/// Inspect all files in `etc/apt/preferences.d/` for Firefox-affecting pins and conflicts.
pub fn inspect_apt_preferences(fs_root: &Path) -> AptPolicyStatus {
    let mut status = AptPolicyStatus::default();
    let dir = fs_root.join("etc/apt/preferences.d");
    let Ok(entries) = fs::read_dir(&dir) else {
        return status;
    };

    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            files.push(path);
        }
    }
    files.sort();

    for path in files {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let display = format!("/etc/apt/preferences.d/{name}");
        for rule in parse_apt_preferences(&display, &content) {
            if rule.affects_firefox() {
                status.rules.push(rule);
            }
        }
    }

    // Detect duplicate or conflicting rules targeting Mozilla origin across multiple files.
    let mut mozilla_files = BTreeSet::new();
    let mut mozilla_priorities = BTreeSet::new();
    for rule in &status.rules {
        if rule.pin.contains("packages.mozilla.org") {
            mozilla_files.insert(rule.file.as_str());
            mozilla_priorities.insert(rule.priority);
        }
    }
    if mozilla_files.len() > 1 {
        let list: Vec<&str> = mozilla_files.into_iter().collect();
        status.conflicts.push(format!(
            "Multiple APT preference files pin packages.mozilla.org: {}",
            list.join(", ")
        ));
    }
    if mozilla_priorities.len() > 1 {
        status.conflicts.push(format!(
            "Conflicting Pin-Priority values for packages.mozilla.org: {:?}",
            mozilla_priorities
        ));
    }

    status
}

/// Read-only APT package version/candidate/origin inspector implementing [`VersionInspector`].
pub struct AptPackageInspector {
    runner: Arc<dyn ProcessRunner>,
}

impl AptPackageInspector {
    /// Create a new [`AptPackageInspector`].
    pub fn new(runner: Arc<dyn ProcessRunner>) -> Self {
        Self { runner }
    }

    /// Describe APT's independent policy scope.
    pub fn policy_capability(&self) -> SourcePolicyCapability {
        SourcePolicyCapability {
            source: InstallSource::Apt,
            support: SourcePolicySupport::Supported,
            scope_note: "APT pinning controls APT packages only; it never controls Snap or Flatpak updates.",
        }
    }

    /// Inspect full `apt-cache policy` metadata for an allow-listed channel.
    pub fn inspect_policy(
        &self,
        channel: FirefoxChannel,
    ) -> Result<AptPackagePolicy, BackendError> {
        let pkg = allowlisted_package_for_channel(channel).ok_or_else(|| BackendError::Parse {
            backend: "apt",
            context: "channel",
            message: "unknown Firefox channel has no APT package mapping".to_owned(),
        })?;

        let spec = CommandSpec::new("apt-cache", ["policy", pkg]);
        let out = match self.runner.run(&spec) {
            Ok(o) => o,
            Err(ExecError::NotFound { .. }) => {
                return Err(BackendError::Unavailable {
                    backend: "apt",
                    reason: "apt-cache is not available on this host".to_owned(),
                });
            }
            Err(source) => {
                return Err(BackendError::Exec {
                    backend: "apt",
                    source,
                });
            }
        };

        if !out.success() {
            return Err(BackendError::Parse {
                backend: "apt",
                context: "apt-cache policy",
                message: format!(
                    "exited with {:?}: {}",
                    out.status,
                    out.stderr_lossy().trim()
                ),
            });
        }

        parse_apt_cache_policy(&out.stdout_lossy())
            .into_iter()
            .find(|p| p.package == pkg)
            .ok_or_else(|| BackendError::Parse {
                backend: "apt",
                context: "apt-cache policy",
                message: format!("no policy section returned for package '{pkg}'"),
            })
    }
}

impl VersionInspector for AptPackageInspector {
    fn source_kind(&self) -> InstallSource {
        InstallSource::Apt
    }

    fn inspect_channel(
        &self,
        channel: FirefoxChannel,
    ) -> Result<ChannelVersionStatus, BackendError> {
        let policy = self.inspect_policy(channel)?;
        let mut diagnostics = Vec::new();
        if policy.update_available() {
            diagnostics.push(DetectionDiagnostic::info(
                "apt.update_available",
                format!(
                    "Update available for '{}': {:?} -> {:?}",
                    policy.package, policy.installed_version, policy.candidate_version
                ),
            ));
        }

        Ok(ChannelVersionStatus {
            source: InstallSource::Apt,
            channel,
            installed_version: policy.installed_version.clone(),
            candidate_version: policy.candidate_version.clone(),
            origin: policy
                .installed_origin()
                .or_else(|| policy.origins().into_iter().next()),
            diagnostics,
        })
    }
}
