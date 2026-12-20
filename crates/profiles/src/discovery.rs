//! Read-only Firefox profile discovery across native, Snap, and Flatpak locations.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::ini::{
    IniInstallEntry, IniProfileEntry, parse_compatibility_ini, parse_installs_ini,
    parse_profiles_ini,
};
use crate::inspect::{
    DEFAULT_MAX_STORAGE_DEPTH, calculate_storage_usage, inspect_lock, inspect_permissions,
};
use crate::model::{
    AssociationSource, CompatibilityMetadata, InstallationAssociation, LockInfo, ProfileDiagnostic,
    ProfileDiscoveryReport, ProfileId, ProfileLockState, ProfileMetadata, ProfileRoot,
    ProfileRootKind, RootScanStatus,
};
use crate::safety::resolve_profile_path;

/// Known non-profile directories inside `~/.mozilla/firefox`.
const IGNORED_SUBDIRS: &[&str] = &[
    "Crash Reports",
    "Pending Pings",
    "Profile Groups",
    "firefox-themes",
];

/// Marker files indicating an unregistered directory is likely a Firefox profile.
const PROFILE_MARKERS: &[&str] = &[
    "compatibility.ini",
    "prefs.js",
    "times.json",
    "cookies.sqlite",
    "places.sqlite",
];

/// Discovers and inspects Firefox profiles using strictly read-only permissions.
pub struct ProfileDiscoverer {
    roots: Vec<ProfileRoot>,
    proc_root: PathBuf,
    max_storage_depth: usize,
    compute_storage: bool,
}

impl ProfileDiscoverer {
    /// Create a [`ProfileDiscoverer`] for the given roots.
    pub fn new(roots: Vec<ProfileRoot>) -> Self {
        Self {
            roots,
            proc_root: PathBuf::from("/proc"),
            max_storage_depth: DEFAULT_MAX_STORAGE_DEPTH,
            compute_storage: true,
        }
    }

    /// Override the `/proc` root path (for deterministic lock tests).
    pub fn with_proc_root(mut self, proc_root: impl Into<PathBuf>) -> Self {
        self.proc_root = proc_root.into();
        self
    }

    /// Configure whether to sum profile storage usage during discovery.
    pub fn with_storage_calculation(mut self, enabled: bool) -> Self {
        self.compute_storage = enabled;
        self
    }

    /// Standard Linux Firefox profile roots for a given `$HOME` directory.
    pub fn default_roots(home: Option<&Path>) -> Vec<ProfileRoot> {
        let Some(h) = home else {
            return Vec::new();
        };
        vec![
            ProfileRoot {
                kind: ProfileRootKind::NativeMozilla,
                path: h.join(".mozilla/firefox"),
            },
            ProfileRoot {
                kind: ProfileRootKind::NativeXdg,
                path: h.join(".config/mozilla/firefox"),
            },
            ProfileRoot {
                kind: ProfileRootKind::Snap,
                path: h.join("snap/firefox/common/.mozilla/firefox"),
            },
            ProfileRoot {
                kind: ProfileRootKind::FlatpakMozilla,
                path: h.join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
            },
            ProfileRoot {
                kind: ProfileRootKind::FlatpakXdg,
                path: h.join(".var/app/org.mozilla.firefox/config/mozilla/firefox"),
            },
        ]
    }

    /// Build a discoverer for the current user's `$HOME` environment.
    pub fn default_user() -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        Self::new(Self::default_roots(home.as_deref()))
    }

    /// Scan all configured roots and return a read-only [`ProfileDiscoveryReport`].
    pub fn discover(&self) -> ProfileDiscoveryReport {
        let mut report = ProfileDiscoveryReport::default();

        for root in &self.roots {
            if !root.path.exists() {
                report.roots_scanned.push(RootScanStatus {
                    kind: root.kind,
                    path: root.path.clone(),
                    exists: false,
                    has_profiles_ini: false,
                    profile_count: 0,
                });
                continue;
            }

            let count_before = report.profiles.len();
            let has_profiles_ini = self.scan_root(root, &mut report);

            report.roots_scanned.push(RootScanStatus {
                kind: root.kind,
                path: root.path.clone(),
                exists: true,
                has_profiles_ini,
                profile_count: report.profiles.len() - count_before,
            });
        }

        report.profiles.sort_by(|a, b| a.id.cmp(&b.id));
        report
    }

    fn scan_root(&self, root: &ProfileRoot, report: &mut ProfileDiscoveryReport) -> bool {
        let profiles_ini_path = root.path.join("profiles.ini");
        let installs_ini_path = root.path.join("installs.ini");

        let mut registered_entries: Vec<IniProfileEntry> = Vec::new();
        let mut install_entries: Vec<(IniInstallEntry, AssociationSource)> = Vec::new();
        let mut has_profiles_ini = false;

        if profiles_ini_path.is_file() {
            has_profiles_ini = true;
            match fs::read_to_string(&profiles_ini_path) {
                Ok(content) => match parse_profiles_ini(&profiles_ini_path, &content) {
                    Ok(parsed) => {
                        registered_entries = parsed.profiles;
                        for entry in parsed.installs {
                            install_entries
                                .push((entry, AssociationSource::ProfilesIniInstallSection));
                        }
                    }
                    Err(err) => report.diagnostics.push(ProfileDiagnostic::error(
                        "profiles.ini_parse_error",
                        err.to_string(),
                    )),
                },
                Err(err) => report.diagnostics.push(ProfileDiagnostic::warning(
                    "profiles.ini_unreadable",
                    format!("Could not read '{}': {err}", profiles_ini_path.display()),
                )),
            }
        }

        if installs_ini_path.is_file() {
            match fs::read_to_string(&installs_ini_path) {
                Ok(content) => match parse_installs_ini(&installs_ini_path, &content) {
                    Ok(entries) => {
                        for entry in entries {
                            install_entries.push((entry, AssociationSource::InstallsIni));
                        }
                    }
                    Err(err) => report.diagnostics.push(ProfileDiagnostic::warning(
                        "installs.ini_parse_error",
                        err.to_string(),
                    )),
                },
                Err(err) => report.diagnostics.push(ProfileDiagnostic::warning(
                    "installs.ini_unreadable",
                    format!("Could not read '{}': {err}", installs_ini_path.display()),
                )),
            }
        }

        let mut seen_paths: BTreeSet<PathBuf> = BTreeSet::new();

        for entry in registered_entries {
            match resolve_profile_path(&root.path, &entry.path, entry.is_relative) {
                Ok(resolved) => {
                    let key = canonical_or_raw(&resolved);
                    if !seen_paths.insert(key) {
                        report.diagnostics.push(ProfileDiagnostic::warning(
                            "profiles.duplicate_entry",
                            format!(
                                "Duplicate profiles.ini entry '{}' pointing to '{}'.",
                                entry.name,
                                resolved.display()
                            ),
                        ));
                        continue;
                    }
                    let meta = self.inspect_entry(
                        root,
                        entry.name,
                        resolved,
                        true,
                        entry.is_legacy_default,
                        entry.store_id,
                        entry.show_selector,
                        &entry.path,
                        &install_entries,
                    );
                    report.profiles.push(meta);
                }
                Err(err) => report.diagnostics.push(ProfileDiagnostic::warning(
                    "profiles.unsafe_path",
                    format!("Skipped profile '{}': {err}", entry.name),
                )),
            }
        }

        // Discover unregistered profile directories (e.g., created by Profile Groups
        // or retained after removing an entry from profiles.ini).
        if let Ok(entries) = fs::read_dir(&root.path) {
            for entry_res in entries.flatten() {
                let path = entry_res.path();
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                // Never treat a top-level symlink alias as a standalone unregistered profile.
                if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                    continue;
                }
                let Some(dir_name) = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(ToOwned::to_owned)
                else {
                    continue;
                };
                if IGNORED_SUBDIRS.contains(&dir_name.as_str()) {
                    continue;
                }
                let key = canonical_or_raw(&path);
                if seen_paths.contains(&key) {
                    continue;
                }
                if !looks_like_profile_dir(&path) {
                    continue;
                }
                seen_paths.insert(key);
                let mut meta = self.inspect_entry(
                    root,
                    dir_name.clone(),
                    path,
                    false,
                    false,
                    None,
                    None,
                    &dir_name,
                    &install_entries,
                );
                meta.diagnostics.push(ProfileDiagnostic::info(
                    "profiles.unregistered_directory",
                    "Profile directory exists on disk but is not listed in profiles.ini.",
                ));
                report.profiles.push(meta);
            }
        } else {
            report.diagnostics.push(ProfileDiagnostic::warning(
                "profiles.root_unreadable",
                format!(
                    "Could not list profile root directory '{}'.",
                    root.path.display()
                ),
            ));
        }

        has_profiles_ini
    }

    #[allow(clippy::too_many_arguments)]
    fn inspect_entry(
        &self,
        root: &ProfileRoot,
        name: String,
        path: PathBuf,
        registered_in_ini: bool,
        is_legacy_default: bool,
        store_id: Option<String>,
        show_selector: Option<bool>,
        raw_ini_path: &str,
        install_entries: &[(IniInstallEntry, AssociationSource)],
    ) -> ProfileMetadata {
        let mut diagnostics = Vec::new();
        let exists = path.exists();
        let accessible = exists && fs::read_dir(&path).is_ok();
        let permissions_mode = exists.then(|| inspect_permissions(&path)).flatten();

        if !exists {
            diagnostics.push(ProfileDiagnostic::warning(
                "profiles.directory_missing",
                format!("Profile directory '{}' does not exist.", path.display()),
            ));
        } else if !accessible {
            diagnostics.push(ProfileDiagnostic::warning(
                "profiles.directory_inaccessible",
                format!(
                    "Profile directory '{}' is not readable by the current user.",
                    path.display()
                ),
            ));
        }

        let lock = if accessible {
            inspect_lock(&path, &self.proc_root)
        } else {
            LockInfo {
                state: ProfileLockState::Unknown {
                    reason: "profile directory is missing or inaccessible".to_owned(),
                },
                lock_symlink_target: None,
                parentlock_present: false,
            }
        };

        let compatibility = if accessible {
            read_compatibility(&path, &mut diagnostics)
        } else {
            None
        };

        let mut associations = Vec::new();
        let mut seen_assoc = BTreeSet::new();
        let mut is_install_default_any = false;

        for (inst, source) in install_entries {
            if inst.default_path == raw_ini_path || Path::new(&inst.default_path) == path.as_path()
            {
                let dedup_key = (inst.install_hash.clone(), *source as u8);
                if seen_assoc.insert(dedup_key) {
                    is_install_default_any = true;
                    associations.push(InstallationAssociation {
                        install_hash: Some(inst.install_hash.clone()),
                        is_install_default: true,
                        locked: inst.locked,
                        last_platform_dir: compatibility
                            .as_ref()
                            .and_then(|c| c.last_platform_dir.clone()),
                        source: *source,
                    });
                }
            }
        }

        if let Some(compat) = &compatibility
            && compat.last_platform_dir.is_some()
        {
            associations.push(InstallationAssociation {
                install_hash: None,
                is_install_default: false,
                locked: false,
                last_platform_dir: compat.last_platform_dir.clone(),
                source: AssociationSource::CompatibilityIni,
            });
        }

        let storage = if accessible && self.compute_storage {
            let s = calculate_storage_usage(&path, self.max_storage_depth);
            if s.skipped_external_symlinks > 0 {
                diagnostics.push(ProfileDiagnostic::warning(
                    "profiles.external_symlinks_skipped",
                    format!(
                        "Skipped {} symbolic link(s) pointing outside the profile directory.",
                        s.skipped_external_symlinks
                    ),
                ));
            }
            if s.inaccessible_entries > 0 {
                diagnostics.push(ProfileDiagnostic::warning(
                    "profiles.inaccessible_entries",
                    format!(
                        "{} file(s) or directories could not be read while calculating storage usage.",
                        s.inaccessible_entries
                    ),
                ));
            }
            Some(s)
        } else {
            None
        };

        let id = ProfileId(format!("{}:{}", root.kind.as_str(), stable_hash(&path)));

        ProfileMetadata {
            id,
            name,
            path,
            root_kind: root.kind,
            registered_in_ini,
            is_legacy_default,
            is_default: is_legacy_default || is_install_default_any,
            store_id,
            show_selector,
            exists,
            accessible,
            permissions_mode,
            lock,
            compatibility,
            associations,
            storage,
            diagnostics,
        }
    }
}

fn read_compatibility(
    profile_dir: &Path,
    diagnostics: &mut Vec<ProfileDiagnostic>,
) -> Option<CompatibilityMetadata> {
    let compat_path = profile_dir.join("compatibility.ini");
    if !compat_path.is_file() {
        return None;
    }
    match fs::read_to_string(&compat_path) {
        Ok(content) => match parse_compatibility_ini(&compat_path, &content) {
            Ok(meta) => Some(meta),
            Err(err) => {
                diagnostics.push(ProfileDiagnostic::warning(
                    "profiles.compatibility_ini_invalid",
                    err.to_string(),
                ));
                None
            }
        },
        Err(err) => {
            diagnostics.push(ProfileDiagnostic::warning(
                "profiles.compatibility_ini_unreadable",
                format!("Could not read '{}': {err}", compat_path.display()),
            ));
            None
        }
    }
}

fn looks_like_profile_dir(dir: &Path) -> bool {
    PROFILE_MARKERS
        .iter()
        .any(|marker| dir.join(marker).exists())
}

fn canonical_or_raw(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn stable_hash(path: &Path) -> String {
    let bytes = path.to_string_lossy();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}
