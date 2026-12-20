//! Integration tests for `onlyfox-profiles` covering discovery, INI edge cases,
//! lock detection, symlink safety, inaccessible files, deletion boundaries, and
//! safe operation preconditions.

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use onlyfox_profiles::{
    AssociationSource, BackupReceipt, ConfirmationToken, DeleteRequest, ProfileDiscoverer,
    ProfileError, ProfileLockState, ProfileOperations, ProfileRoot, ProfileRootKind,
    ReadOnlyProfileOperations, SymlinkClassification, VersionCompatibilityWarning,
    assert_safe_deletion_target, calculate_storage_usage, check_version_compatibility,
    classify_symlink, inspect_lock, parse_lock_pid, resolve_profile_path,
    validate_delete_preconditions, validate_migration_preconditions,
};

#[test]
fn discovers_registered_shared_and_unregistered_profiles() -> Result<(), Box<dyn std::error::Error>>
{
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join(".mozilla/firefox");
    let proc_dir = tmp.path().join("proc");
    fs::create_dir_all(&root)?;
    fs::create_dir_all(proc_dir.join("4242"))?;

    // Profile 1: legacy default, active lock, associated with TWO install hashes (non-exclusive!).
    let p_main = root.join("abc123.default-release");
    fs::create_dir_all(&p_main)?;
    fs::write(p_main.join("prefs.js"), b"user_pref(\"test\", true);\n")?;
    fs::write(
        p_main.join("compatibility.ini"),
        "[Compatibility]\nLastVersion=162.0.1_20261214154921/20261214154921\nLastOSABI=Linux_x86_64-gcc3\nLastPlatformDir=/usr/lib/firefox\nLastAppDir=/usr/lib/firefox/browser\n",
    )?;
    fs::write(p_main.join(".parentlock"), b"")?;
    #[cfg(unix)]
    symlink("127.0.1.1:+4242", p_main.join("lock"))?;

    // Profile 2: directory name containing spaces, unregistered in profiles.ini.
    let p_space = root.join("xyz789.Profile 1");
    fs::create_dir_all(&p_space)?;
    fs::write(p_space.join("times.json"), b"{\"created\":1700000000000}")?;

    // Ignored non-profile directory.
    fs::create_dir_all(root.join("Crash Reports"))?;
    fs::write(root.join("Crash Reports/prefs.js"), b"ignored")?;

    // Profiles.ini with non-exclusive install associations + one unsafe traversal entry.
    let profiles_ini = "\
[General]
StartWithLastProfile=1
Version=2

[Profile0]
Name=Main
IsRelative=1
Path=abc123.default-release
Default=1
StoreID=00112233
ShowSelector=1

[Profile1]
Name=Escape
IsRelative=1
Path=../../etc

[InstallAAAA1111]
Default=abc123.default-release
Locked=1

[InstallBBBB2222]
Default=abc123.default-release
Locked=0
";
    fs::write(root.join("profiles.ini"), profiles_ini)?;
    fs::write(
        root.join("installs.ini"),
        "[AAAA1111]\nDefault=abc123.default-release\nLocked=1\n",
    )?;

    let discoverer = ProfileDiscoverer::new(vec![ProfileRoot {
        kind: ProfileRootKind::NativeMozilla,
        path: root,
    }])
    .with_proc_root(&proc_dir);

    let report = discoverer.discover();
    assert_eq!(report.profiles.len(), 2);
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "profiles.unsafe_path")
    );

    let main_profile = report
        .profiles
        .iter()
        .find(|p| p.name == "Main")
        .ok_or("missing Main profile")?;
    assert!(main_profile.registered_in_ini);
    assert!(main_profile.is_default);
    assert!(main_profile.is_legacy_default);
    assert_eq!(main_profile.store_id.as_deref(), Some("00112233"));
    assert_eq!(main_profile.show_selector, Some(true));
    assert!(main_profile.lock.parentlock_present);
    #[cfg(unix)]
    assert!(matches!(
        main_profile.lock.state,
        ProfileLockState::Active {
            pid: Some(4242),
            ..
        }
    ));

    // Must record all non-exclusive associations (2 from profiles.ini + 1 installs.ini + 1 compatibility.ini).
    let install_hash_count = main_profile
        .associations
        .iter()
        .filter(|a| a.source == AssociationSource::ProfilesIniInstallSection)
        .count();
    assert_eq!(install_hash_count, 2);
    assert!(
        main_profile
            .associations
            .iter()
            .any(|a| a.source == AssociationSource::InstallsIni)
    );
    assert!(
        main_profile
            .associations
            .iter()
            .any(|a| a.source == AssociationSource::CompatibilityIni)
    );
    assert_eq!(
        main_profile
            .compatibility
            .as_ref()
            .and_then(|c| c.last_version.as_deref()),
        Some("162.0.1")
    );

    let space_profile = report
        .profiles
        .iter()
        .find(|p| p.name == "xyz789.Profile 1")
        .ok_or("missing unregistered spaced profile")?;
    assert!(!space_profile.registered_in_ini);
    assert!(!space_profile.is_default);
    assert!(
        space_profile
            .diagnostics
            .iter()
            .any(|d| d.code == "profiles.unregistered_directory")
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn storage_usage_skips_external_symlinks_and_does_not_follow_cycles()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let external_dir = tmp.path().join("external");
    fs::create_dir_all(&external_dir)?;
    fs::write(external_dir.join("huge.bin"), vec![0u8; 4096])?;

    let profile_dir = tmp.path().join("profile");
    fs::create_dir_all(profile_dir.join("sub"))?;
    fs::write(profile_dir.join("prefs.js"), vec![b'a'; 100])?;
    fs::write(profile_dir.join("sub/data.bin"), vec![b'b'; 50])?;

    // External symlink pointing outside profile root (must NOT be counted or followed).
    symlink(
        external_dir.join("huge.bin"),
        profile_dir.join("escape.bin"),
    )?;
    // Directory cycle symlink back to profile root (must NOT loop infinitely).
    symlink(&profile_dir, profile_dir.join("loop"))?;
    // Internal symlink inside profile root.
    symlink(
        profile_dir.join("sub/data.bin"),
        profile_dir.join("internal_link"),
    )?;

    assert!(matches!(
        classify_symlink(&profile_dir.join("escape.bin"), &profile_dir),
        SymlinkClassification::EscapesRoot(_)
    ));
    assert!(matches!(
        classify_symlink(&profile_dir.join("internal_link"), &profile_dir),
        SymlinkClassification::Internal(_)
    ));

    let usage = calculate_storage_usage(&profile_dir, 16);
    assert_eq!(usage.total_bytes, 150);
    assert_eq!(usage.file_count, 2);
    assert_eq!(usage.dir_count, 1);
    assert_eq!(usage.symlink_count, 3);
    assert_eq!(usage.skipped_external_symlinks, 1);
    Ok(())
}

#[cfg(unix)]
#[test]
fn lock_inspection_distinguishes_active_stale_parentlock_and_non_symlink()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let proc_dir = tmp.path().join("proc");
    fs::create_dir_all(proc_dir.join("555"))?;

    assert_eq!(parse_lock_pid("127.0.1.1:+555"), Some(555));
    assert_eq!(parse_lock_pid("malformed"), None);

    // 1. Only .parentlock present -> NotLocked (Firefox leaves it behind after exit).
    let p_clean = tmp.path().join("clean");
    fs::create_dir_all(&p_clean)?;
    fs::write(p_clean.join(".parentlock"), b"")?;
    let info = inspect_lock(&p_clean, &proc_dir);
    assert_eq!(info.state, ProfileLockState::NotLocked);
    assert!(info.parentlock_present);
    assert!(!info.state.blocks_mutation());

    // 2. Stale lock symlink pointing to missing PID.
    let p_stale = tmp.path().join("stale");
    fs::create_dir_all(&p_stale)?;
    symlink("127.0.1.1:+99999", p_stale.join("lock"))?;
    let stale_info = inspect_lock(&p_stale, &proc_dir);
    assert!(matches!(
        stale_info.state,
        ProfileLockState::Stale {
            pid: Some(99999),
            ..
        }
    ));

    // 3. Regular file named "lock" -> Unknown (blocks mutation conservatively).
    let p_weird = tmp.path().join("weird");
    fs::create_dir_all(&p_weird)?;
    fs::write(p_weird.join("lock"), b"not a symlink")?;
    let weird_info = inspect_lock(&p_weird, &proc_dir);
    assert!(matches!(weird_info.state, ProfileLockState::Unknown { .. }));
    assert!(weird_info.state.blocks_mutation());
    Ok(())
}

#[cfg(unix)]
#[test]
fn resolve_profile_path_rejects_traversal_and_symlink_escapes()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("root");
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&root)?;
    fs::create_dir_all(&outside)?;
    symlink(&outside, root.join("sneaky"))?;

    assert!(resolve_profile_path(&root, "../outside", true).is_err());
    assert!(resolve_profile_path(&root, "/etc/passwd", true).is_err());
    assert!(resolve_profile_path(&root, "relative/path", false).is_err());
    assert!(resolve_profile_path(&root, "sneaky", true).is_err());
    assert!(resolve_profile_path(&root, "valid.default", true).is_ok());
    Ok(())
}

#[cfg(unix)]
#[test]
fn deletion_guard_and_preconditions_enforce_safety() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("profiles");
    let prof_dir = root.join("alice.default");
    let other_dir = tmp.path().join("important");
    fs::create_dir_all(&prof_dir)?;
    fs::create_dir_all(&other_dir)?;
    symlink(&prof_dir, root.join("link-to-prof"))?;

    let roots = vec![root.clone()];
    assert!(assert_safe_deletion_target(&PathBuf::from("/"), &roots).is_err());
    assert!(assert_safe_deletion_target(&root, &roots).is_err());
    assert!(assert_safe_deletion_target(&other_dir, &roots).is_err());
    assert!(assert_safe_deletion_target(&root.join("link-to-prof"), &roots).is_err());
    assert!(assert_safe_deletion_target(&prof_dir, &roots).is_ok());

    // Build profile metadata via discoverer.
    fs::write(prof_dir.join("prefs.js"), b"")?;
    fs::write(
        prof_dir.join("compatibility.ini"),
        "[Compatibility]\nLastVersion=162.0.1_20261214/20261214\n",
    )?;
    let report = ProfileDiscoverer::new(vec![ProfileRoot {
        kind: ProfileRootKind::Custom,
        path: root.clone(),
    }])
    .discover();
    let profile = &report.profiles[0];

    // Unverified backup rejected for migration.
    let unverified = BackupReceipt {
        profile_id: profile.id.clone(),
        archive_path: tmp.path().join("b.tar.zst"),
        sha256_hex: "00".to_owned(),
        verified: false,
        metadata_preserved: true,
    };
    assert!(matches!(
        validate_migration_preconditions(profile, &unverified, Some("160.0")),
        Err(ProfileError::BackupRequired { .. })
    ));

    // Verified backup allows migration precondition check and flags downgrade warning.
    let verified = BackupReceipt {
        verified: true,
        ..unverified
    };
    let pre = validate_migration_preconditions(profile, &verified, Some("140.2.0esr"))?;
    assert!(
        pre.compatibility_warnings
            .iter()
            .any(|w| matches!(w, VersionCompatibilityWarning::Downgrade { .. }))
    );

    // Mismatched confirmation token rejected for delete.
    let bad_confirm = DeleteRequest {
        profile_id: profile.id.clone(),
        confirmation: ConfirmationToken {
            profile_id: profile.id.clone(),
            profile_path: other_dir,
        },
        backup: verified.clone(),
        allowed_roots: roots.clone(),
    };
    assert!(matches!(
        validate_delete_preconditions(profile, &bad_confirm),
        Err(ProfileError::ConfirmationRequired { .. })
    ));

    // Exact confirmation + verified backup + safe boundary passes.
    let good_confirm = DeleteRequest {
        confirmation: ConfirmationToken {
            profile_id: profile.id.clone(),
            profile_path: profile.path.clone(),
        },
        ..bad_confirm
    };
    assert!(validate_delete_preconditions(profile, &good_confirm).is_ok());

    // Read-only guard refuses mutation explicitly.
    let ops = ReadOnlyProfileOperations;
    assert!(matches!(
        ops.delete(&good_confirm),
        Err(ProfileError::NotImplemented("delete"))
    ));

    // Major upgrade warning check.
    let up = check_version_compatibility(Some("160.0"), Some("162.0.1"));
    assert!(
        up.iter()
            .any(|w| matches!(w, VersionCompatibilityWarning::MajorUpgrade { .. }))
    );
    Ok(())
}

#[test]
fn handles_missing_and_malformed_roots_gracefully() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let bad_root = tmp.path().join("bad");
    fs::create_dir_all(&bad_root)?;
    fs::write(bad_root.join("profiles.ini"), "[BrokenSection\nno_equals")?;

    let discoverer = ProfileDiscoverer::new(vec![
        ProfileRoot {
            kind: ProfileRootKind::NativeMozilla,
            path: tmp.path().join("does-not-exist"),
        },
        ProfileRoot {
            kind: ProfileRootKind::Custom,
            path: bad_root,
        },
    ]);

    let report = discoverer.discover();
    assert_eq!(report.roots_scanned.len(), 2);
    assert!(!report.roots_scanned[0].exists);
    assert!(report.roots_scanned[1].has_profiles_ini);
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "profiles.ini_parse_error")
    );
    Ok(())
}

#[test]
fn live_user_profile_discovery_is_read_only_and_succeeds() {
    let report = ProfileDiscoverer::default_user()
        .with_storage_calculation(false)
        .discover();
    assert_eq!(report.roots_scanned.len(), 5);
}

#[cfg(unix)]
#[test]
fn storage_usage_marks_partial_on_inaccessible_subdir() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir()?;
    let profile_dir = tmp.path().join("profile");
    let locked_sub = profile_dir.join("locked_sub");
    fs::create_dir_all(&locked_sub)?;
    fs::write(profile_dir.join("ok.txt"), b"hello")?;
    fs::write(locked_sub.join("secret.txt"), b"secret")?;

    // Skip assertion when running as root (uid 0 bypasses mode 0o000).
    let uid_out = std::process::Command::new("id").arg("-u").output()?;
    let is_root = String::from_utf8_lossy(&uid_out.stdout).trim() == "0";
    if is_root {
        return Ok(());
    }

    fs::set_permissions(&locked_sub, fs::Permissions::from_mode(0o000))?;
    let usage = calculate_storage_usage(&profile_dir, 16);
    // Restore permissions so tempfile cleanup succeeds cleanly.
    fs::set_permissions(&locked_sub, fs::Permissions::from_mode(0o700))?;

    assert_eq!(usage.total_bytes, 5);
    assert_eq!(usage.file_count, 1);
    assert!(usage.partial);
    assert!(usage.inaccessible_entries >= 1);
    Ok(())
}
