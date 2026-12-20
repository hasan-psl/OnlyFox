//! Read-only profile inspection: lock state, permissions, and safe storage usage.

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::model::{LockInfo, ProfileLockState, StorageUsage};
use crate::safety::{SymlinkClassification, classify_symlink};

/// Maximum directory nesting depth traversed while summing storage usage.
pub const DEFAULT_MAX_STORAGE_DEPTH: usize = 64;

/// Inspect Firefox lock artifacts inside `profile_dir` without following symlinks.
///
/// Uses `proc_root` (`/proc` in production; a temp directory in unit tests) to
/// distinguish live PIDs from stale lock symlinks.
pub fn inspect_lock(profile_dir: &Path, proc_root: &Path) -> LockInfo {
    let lock_path = profile_dir.join("lock");
    let parentlock_path = profile_dir.join(".parentlock");
    let parentlock_present = fs::symlink_metadata(&parentlock_path).is_ok();

    let lock_meta = match fs::symlink_metadata(&lock_path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return LockInfo {
                state: ProfileLockState::NotLocked,
                lock_symlink_target: None,
                parentlock_present,
            };
        }
        Err(err) => {
            return LockInfo {
                state: ProfileLockState::Unknown {
                    reason: format!("cannot inspect lock file: {err}"),
                },
                lock_symlink_target: None,
                parentlock_present,
            };
        }
    };

    if !lock_meta.file_type().is_symlink() {
        return LockInfo {
            state: ProfileLockState::Unknown {
                reason: "lock entry exists but is not a symlink".to_owned(),
            },
            lock_symlink_target: None,
            parentlock_present,
        };
    }

    let target_os = match fs::read_link(&lock_path) {
        Ok(t) => t,
        Err(err) => {
            return LockInfo {
                state: ProfileLockState::Unknown {
                    reason: format!("cannot read lock symlink: {err}"),
                },
                lock_symlink_target: None,
                parentlock_present,
            };
        }
    };

    let target = target_os.to_string_lossy().into_owned();
    let pid = parse_lock_pid(&target);

    let state = match pid {
        Some(p) => {
            let pid_dir = proc_root.join(p.to_string());
            if pid_dir.exists() {
                ProfileLockState::Active {
                    pid: Some(p),
                    lock_target: target.clone(),
                }
            } else {
                ProfileLockState::Stale {
                    pid: Some(p),
                    lock_target: target.clone(),
                }
            }
        }
        None => ProfileLockState::Active {
            pid: None,
            lock_target: target.clone(),
        },
    };

    LockInfo {
        state,
        lock_symlink_target: Some(target),
        parentlock_present,
    }
}

/// Extract a PID from a Firefox Linux lock target (e.g., `"127.0.1.1:+37007"`).
pub fn parse_lock_pid(target: &str) -> Option<u32> {
    let (_, after_plus) = target.rsplit_once(":+")?;
    let digits_end = after_plus
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(after_plus.len());
    (digits_end > 0)
        .then(|| after_plus[..digits_end].parse::<u32>().ok())
        .flatten()
}

/// Read Unix permission mode bits (e.g., `0o700`) for `path`.
#[cfg(unix)]
pub fn inspect_permissions(path: &Path) -> Option<u32> {
    fs::metadata(path)
        .ok()
        .map(|m| m.permissions().mode() & 0o7777)
}

/// Non-Unix placeholder returning `None`.
#[cfg(not(unix))]
pub fn inspect_permissions(_path: &Path) -> Option<u32> {
    None
}

/// Compute profile storage usage iteratively without following symbolic links.
///
/// External symlinks are counted in `skipped_external_symlinks` and never
/// traversed. Inaccessible entries increment `inaccessible_entries` and set
/// `partial = true` instead of aborting inspection.
pub fn calculate_storage_usage(profile_dir: &Path, max_depth: usize) -> StorageUsage {
    let mut usage = StorageUsage::default();
    let mut stack: Vec<(PathBuf, usize)> = vec![(profile_dir.to_path_buf(), 0)];

    while let Some((dir, depth)) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(iter) => iter,
            Err(_) => {
                usage.inaccessible_entries += 1;
                usage.partial = true;
                continue;
            }
        };

        for entry_res in entries {
            let entry = match entry_res {
                Ok(e) => e,
                Err(_) => {
                    usage.inaccessible_entries += 1;
                    usage.partial = true;
                    continue;
                }
            };

            let path = entry.path();
            let meta = match fs::symlink_metadata(&path) {
                Ok(m) => m,
                Err(_) => {
                    usage.inaccessible_entries += 1;
                    usage.partial = true;
                    continue;
                }
            };

            let ft = meta.file_type();
            if ft.is_symlink() {
                usage.symlink_count += 1;
                if matches!(
                    classify_symlink(&path, profile_dir),
                    SymlinkClassification::EscapesRoot(_)
                ) {
                    usage.skipped_external_symlinks += 1;
                }
                continue;
            }

            if ft.is_file() {
                usage.file_count += 1;
                usage.total_bytes = usage.total_bytes.saturating_add(meta.len());
                continue;
            }

            if ft.is_dir() {
                usage.dir_count += 1;
                if depth < max_depth {
                    stack.push((path, depth + 1));
                } else {
                    usage.partial = true;
                }
            }
        }
    }

    usage
}
