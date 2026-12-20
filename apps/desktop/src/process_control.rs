//! Unprivileged running-instance detection and force-stop control for
//! detected Firefox installations.
//!
//! Safety boundaries:
//! - Inspects only `/proc` entries owned by the current effective UID.
//! - Uses structured `Command::new("kill")` arguments (no shell, no `unsafe`).
//! - Re-verifies every PID against UID and target installation right before signaling.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use onlyfox_core::{InstallSource, Installation};

/// Find all PIDs owned by the current user that belong to `inst`.
pub(crate) fn find_running_pids(inst: &Installation) -> Vec<u32> {
    let Some(my_uid) = current_uid() else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };

    let mut pids = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let Ok(pid) = name_str.parse::<u32>() else {
            continue;
        };
        if pid_matches_installation(pid, my_uid, inst) {
            pids.push(pid);
        }
    }
    pids.sort_unstable();
    pids
}

/// Gracefully terminate (`SIGTERM`), wait briefly, then escalate survivors to `SIGKILL`.
///
/// Re-verifies ownership and executable identity for every PID immediately prior to signaling.
pub(crate) fn force_stop_installation(inst: &Installation) -> Result<usize, String> {
    let Some(my_uid) = current_uid() else {
        return Err("Could not determine current user ID from /proc/self/status.".to_owned());
    };
    let initial = find_running_pids(inst);
    if initial.is_empty() {
        return Ok(0);
    }

    let mut signaled = Vec::new();
    for pid in initial {
        if pid_matches_installation(pid, my_uid, inst) && send_signal("-TERM", pid) {
            signaled.push(pid);
        }
    }

    // Give Firefox a brief chance to exit cleanly before escalating to SIGKILL.
    let deadline = Instant::now() + Duration::from_millis(600);
    while Instant::now() < deadline {
        if signaled.iter().all(|pid| !pid_alive(*pid)) {
            break;
        }
        thread::sleep(Duration::from_millis(60));
    }

    for pid in &signaled {
        if pid_alive(*pid) && pid_matches_installation(*pid, my_uid, inst) {
            let _ = send_signal("-KILL", *pid);
        }
    }

    // Short settle wait so the immediate snapshot refresh sees exited PIDs.
    let kill_deadline = Instant::now() + Duration::from_millis(250);
    while Instant::now() < kill_deadline {
        if signaled.iter().all(|pid| !pid_alive(*pid)) {
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }

    Ok(signaled.len())
}

fn send_signal(flag: &str, pid: u32) -> bool {
    let pid_arg = pid.to_string();
    Command::new("kill")
        .args([flag, &pid_arg])
        .status()
        .is_ok_and(|s| s.success())
}

fn pid_alive(pid: u32) -> bool {
    Path::new("/proc").join(pid.to_string()).exists()
}

fn current_uid() -> Option<u32> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    parse_real_uid(&status)
}

fn process_uid(pid: u32) -> Option<u32> {
    let path = format!("/proc/{pid}/status");
    let status = fs::read_to_string(path).ok()?;
    parse_real_uid(&status)
}

fn parse_real_uid(status_text: &str) -> Option<u32> {
    for line in status_text.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            return rest.split_whitespace().next()?.parse::<u32>().ok();
        }
    }
    None
}

fn pid_matches_installation(pid: u32, my_uid: u32, inst: &Installation) -> bool {
    if pid == std::process::id() {
        return false;
    }
    if process_uid(pid) != Some(my_uid) {
        return false;
    }

    let exe_path = read_proc_exe(pid);
    if let Some(exe) = exe_path.as_deref()
        && exe_matches_installation(exe, inst)
    {
        return true;
    }

    // Fallback for Flatpak / AppImage wrappers whose `/proc/<pid>/exe` points to
    // bwrap/flatpak or a mounted `/tmp/.mount_*` path.
    match inst.source {
        InstallSource::Flatpak => {
            if let Some(app_id) = inst.package_id.as_deref()
                && let Some(cmdline) = read_proc_cmdline(pid)
                && cmdline_matches_flatpak(&cmdline, app_id)
            {
                return true;
            }
        }
        InstallSource::AppImage => {
            if let Some(target) = inst
                .executable_path
                .as_deref()
                .or(inst.install_location.as_deref())
                && let Some(environ) = read_proc_environ(pid)
                && environ_matches_appimage(&environ, target)
            {
                return true;
            }
        }
        _ => {}
    }

    false
}

fn read_proc_exe(pid: u32) -> Option<PathBuf> {
    let link = fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    let raw = link.to_string_lossy();
    let cleaned = raw.strip_suffix(" (deleted)").unwrap_or(&raw);
    Some(PathBuf::from(cleaned))
}

fn read_proc_cmdline(pid: u32) -> Option<String> {
    let bytes = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_proc_environ(pid: u32) -> Option<String> {
    let bytes = fs::read(format!("/proc/{pid}/environ")).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn exe_matches_installation(exe: &Path, inst: &Installation) -> bool {
    if let Some(exec) = inst.executable_path.as_deref()
        && exe == exec
    {
        return true;
    }

    if let Some(loc) = inst.install_location.as_deref()
        && exe.starts_with(loc)
    {
        return true;
    }

    // Snap resolves `/snap/firefox/current` to `/snap/firefox/<rev>` in `/proc/<pid>/exe`.
    if inst.source == InstallSource::Snap {
        let pkg = inst.package_id.as_deref().unwrap_or("firefox");
        let prefix = format!("/snap/{pkg}/");
        if exe.to_string_lossy().starts_with(&prefix) {
            return true;
        }
    }

    false
}

fn cmdline_matches_flatpak(cmdline_nul: &str, app_id: &str) -> bool {
    let needle = format!("/app/{app_id}");
    cmdline_nul.contains(app_id)
        && (cmdline_nul.contains("flatpak")
            || cmdline_nul.contains("bwrap")
            || cmdline_nul.contains(&needle))
}

fn environ_matches_appimage(environ_nul: &str, appimage_path: &Path) -> bool {
    let expected = format!("APPIMAGE={}", appimage_path.display());
    environ_nul.split('\0').any(|entry| entry == expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use onlyfox_core::{
        DetectionConfidence, FirefoxChannel, InstallationHealth, InstallationId, PackageOwnership,
        UpdateMechanism,
    };

    fn sample_install(
        source: InstallSource,
        exec: Option<&str>,
        loc: Option<&str>,
    ) -> Installation {
        Installation {
            id: InstallationId("test:firefox".to_owned()),
            version: Some("162.0.1".to_owned()),
            channel: FirefoxChannel::Stable,
            source,
            package_id: Some("firefox".to_owned()),
            executable_path: exec.map(PathBuf::from),
            install_location: loc.map(PathBuf::from),
            ownership: PackageOwnership::Unknown,
            architecture: Some("amd64".to_owned()),
            update_mechanism: UpdateMechanism::Apt,
            health: InstallationHealth::Healthy,
            confidence: DetectionConfidence::High,
            is_default_command: true,
            diagnostics: Vec::new(),
        }
    }

    #[test]
    fn parses_real_uid_from_proc_status() {
        let txt = "Name:\tfirefox-bin\nState:\tS (sleeping)\nUid:\t1000\t1000\t1000\t1000\n";
        assert_eq!(parse_real_uid(txt), Some(1000));
    }

    #[test]
    fn matches_apt_and_snap_exe_paths() {
        let apt = sample_install(
            InstallSource::Apt,
            Some("/usr/lib/firefox/firefox"),
            Some("/usr/lib/firefox"),
        );
        assert!(exe_matches_installation(
            Path::new("/usr/lib/firefox/firefox-bin"),
            &apt
        ));
        assert!(exe_matches_installation(
            Path::new("/usr/lib/firefox/crashhelper"),
            &apt
        ));
        assert!(!exe_matches_installation(
            Path::new("/usr/lib/firefox-beta/firefox-bin"),
            &apt
        ));

        let snap = sample_install(
            InstallSource::Snap,
            Some("/snap/bin/firefox"),
            Some("/snap/firefox/current"),
        );
        assert!(exe_matches_installation(
            Path::new("/snap/firefox/5432/usr/lib/firefox/firefox-bin"),
            &snap
        ));
        assert!(!exe_matches_installation(
            Path::new("/usr/lib/firefox/firefox-bin"),
            &snap
        ));
    }
}
