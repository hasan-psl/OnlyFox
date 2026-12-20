//! Trusted OpenPGP signing-key discovery and fingerprint verification for
//! Mozilla's official APT repository.
//!
//! # Security invariant
//! Never trust an arbitrary key merely because it was downloaded over HTTPS.
//! Every signing key must match an explicitly trusted full 40-hex-char OpenPGP
//! fingerprint, must not be expired or revoked, and verification **fails closed**
//! if `gpg` is unavailable or returns malformed output.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use onlyfox_core::{CommandSpec, ExecError, ProcessRunner};

/// Official Mozilla APT signing-key primary fingerprints (uppercase hex).
///
/// Verified against `https://packages.mozilla.org/apt/repo-signing-key.gpg`
/// and Ubuntu 26.10 host keyring (`/etc/apt/keyrings/packages.mozilla.org.asc`).
pub const MOZILLA_TRUSTED_FINGERPRINTS: &[&str] = &["35BAA0B33E9EB396F59CA838C0BA5CE6DC6315A3"];

/// Maximum allowed size of an armored Mozilla OpenPGP public key (64 KiB).
pub const MAX_SIGNING_KEY_BYTES: usize = 64 * 1024;

/// Discovered OpenPGP key file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredKeyFile {
    /// Display path relative to `/` (e.g., `"/etc/apt/keyrings/packages.mozilla.org.asc"`).
    pub display_path: String,
    /// Full path on disk.
    pub full_path: PathBuf,
    /// Size in bytes.
    pub size_bytes: u64,
    /// Whether this filename/location looks Mozilla-related.
    pub mozilla_related: bool,
}

/// Primary key record parsed from `gpg --with-colons --show-keys`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpgKeyRecord {
    /// Validity/status character from column 2 (`e` = expired, `r` = revoked).
    pub validity: String,
    /// Full uppercase hexadecimal fingerprint from following `fpr:` record.
    pub fingerprint: String,
    /// Optional user ID from following `uid:` record.
    pub user_id: Option<String>,
}

/// Structured outcome of verifying an OpenPGP signing key against trusted fingerprints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyVerificationResult {
    /// Display path if verified from disk.
    pub path: Option<String>,
    /// All primary key fingerprints discovered inside the key material.
    pub fingerprints: Vec<String>,
    /// Whether every discovered primary key fingerprint is trusted and valid.
    pub trusted: bool,
    /// Whether any discovered primary key is expired.
    pub expired: bool,
    /// Whether any discovered primary key is revoked.
    pub revoked: bool,
    /// Concise operational diagnostics explaining failures or warnings.
    pub diagnostics: Vec<String>,
}

/// Validate that `key_bytes` looks like a bounded ASCII-armored OpenPGP public key.
pub fn validate_armored_pgp_key(key_bytes: &[u8]) -> Result<(), String> {
    if key_bytes.is_empty() {
        return Err("signing key is empty".to_owned());
    }
    if key_bytes.len() > MAX_SIGNING_KEY_BYTES {
        return Err(format!(
            "signing key exceeds maximum allowed size of {MAX_SIGNING_KEY_BYTES} bytes"
        ));
    }
    if key_bytes.contains(&0) {
        return Err("signing key must not contain null bytes".to_owned());
    }
    let text = std::str::from_utf8(key_bytes)
        .map_err(|_| "signing key must be valid ASCII/UTF-8 armored OpenPGP data".to_owned())?;
    if !text.contains("-----BEGIN PGP PUBLIC KEY BLOCK-----")
        || !text.contains("-----END PGP PUBLIC KEY BLOCK-----")
    {
        return Err(
            "signing key must contain BEGIN and END PGP PUBLIC KEY BLOCK markers".to_owned(),
        );
    }
    if text.contains("PRIVATE KEY BLOCK") {
        return Err("private keys are strictly rejected".to_owned());
    }
    Ok(())
}

/// Parse machine-readable `gpg --with-colons --show-keys` output into primary key records.
pub fn parse_gpg_colons(stdout: &str) -> Vec<GpgKeyRecord> {
    let mut records = Vec::new();
    let mut current: Option<GpgKeyRecord> = None;
    let mut expecting_primary_fpr = false;

    for line in stdout.lines() {
        let cols: Vec<&str> = line.split(':').collect();
        if cols.is_empty() {
            continue;
        }
        match cols[0] {
            "pub" => {
                if let Some(prev) = current.take()
                    && !prev.fingerprint.is_empty()
                {
                    records.push(prev);
                }
                let validity = cols.get(1).copied().unwrap_or("").to_owned();
                current = Some(GpgKeyRecord {
                    validity,
                    fingerprint: String::new(),
                    user_id: None,
                });
                expecting_primary_fpr = true;
            }
            "sub" => {
                expecting_primary_fpr = false;
            }
            "fpr" if expecting_primary_fpr => {
                if let (Some(rec), Some(fpr)) = (current.as_mut(), cols.get(9))
                    && !fpr.trim().is_empty()
                {
                    rec.fingerprint = fpr.trim().to_ascii_uppercase();
                }
                expecting_primary_fpr = false;
            }
            "uid" => {
                if let (Some(rec), Some(uid)) = (current.as_mut(), cols.get(9))
                    && rec.user_id.is_none()
                    && !uid.trim().is_empty()
                {
                    rec.user_id = Some(uid.trim().to_owned());
                }
            }
            _ => {}
        }
    }

    if let Some(last) = current
        && !last.fingerprint.is_empty()
    {
        records.push(last);
    }

    records
}

/// Discover signing-key files under `etc/apt/keyrings/` and `etc/apt/trusted.gpg.d/`.
pub fn discover_signing_keys(fs_root: &Path) -> Vec<DiscoveredKeyFile> {
    let mut keys = Vec::new();
    for rel_dir in ["etc/apt/keyrings", "etc/apt/trusted.gpg.d"] {
        let dir = fs_root.join(rel_dir);
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry_res in entries.flatten() {
            let path = entry_res.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            if !(lower.ends_with(".asc") || lower.ends_with(".gpg") || lower.ends_with(".key")) {
                continue;
            }
            let size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let mozilla_related = lower.contains("mozilla") || lower.contains("firefox");
            keys.push(DiscoveredKeyFile {
                display_path: format!("/{rel_dir}/{name}"),
                full_path: path,
                size_bytes,
                mozilla_related,
            });
        }
    }
    keys.sort_by(|a, b| a.display_path.cmp(&b.display_path));
    keys
}

/// Verify an existing key file on disk against `trusted_fingerprints` using `gpg`.
pub fn verify_key_file_with_runner(
    runner: &dyn ProcessRunner,
    key_path: &Path,
    display_path: &str,
    trusted_fingerprints: &[&str],
) -> KeyVerificationResult {
    let bytes = match fs::read(key_path) {
        Ok(b) => b,
        Err(err) => {
            return KeyVerificationResult {
                path: Some(display_path.to_owned()),
                fingerprints: Vec::new(),
                trusted: false,
                expired: false,
                revoked: false,
                diagnostics: vec![format!(
                    "Failed to read signing key '{display_path}': {err}"
                )],
            };
        }
    };

    if let Err(err) = validate_armored_pgp_key(&bytes) {
        return KeyVerificationResult {
            path: Some(display_path.to_owned()),
            fingerprints: Vec::new(),
            trusted: false,
            expired: false,
            revoked: false,
            diagnostics: vec![format!(
                "Signing key '{display_path}' failed format validation: {err}"
            )],
        };
    }

    let mut result = invoke_gpg_verify(runner, key_path, trusted_fingerprints);
    result.path = Some(display_path.to_owned());
    result
}

/// Verify raw armored key bytes against `trusted_fingerprints` via a temporary file.
///
/// Always fails closed if `gpg` is unavailable, parsing produces no keys, any
/// key is expired/revoked, or any fingerprint is not explicitly trusted.
pub fn verify_key_bytes_with_runner(
    runner: &dyn ProcessRunner,
    key_bytes: &[u8],
    trusted_fingerprints: &[&str],
) -> Result<KeyVerificationResult, String> {
    validate_armored_pgp_key(key_bytes)?;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = std::env::temp_dir().join(format!(
        "onlyfox-keyverify-{}-{nanos}.asc",
        std::process::id()
    ));

    let write_res = File::create(&tmp_path).and_then(|mut f| {
        f.write_all(key_bytes)?;
        f.sync_all()
    });
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("failed to stage key for verification: {err}"));
    }

    let result = invoke_gpg_verify(runner, &tmp_path, trusted_fingerprints);
    let _ = fs::remove_file(&tmp_path);

    if result.trusted {
        Ok(result)
    } else {
        Err(result.diagnostics.join("; "))
    }
}

fn invoke_gpg_verify(
    runner: &dyn ProcessRunner,
    key_path: &Path,
    trusted_fingerprints: &[&str],
) -> KeyVerificationResult {
    let spec = CommandSpec::new(
        "gpg",
        [
            "--batch",
            "--no-tty",
            "--with-colons",
            "--show-keys",
            key_path.to_string_lossy().as_ref(),
        ],
    );

    let output = match runner.run(&spec) {
        Ok(out) => out,
        Err(ExecError::NotFound { .. }) => {
            return KeyVerificationResult {
                path: None,
                fingerprints: Vec::new(),
                trusted: false,
                expired: false,
                revoked: false,
                diagnostics: vec![
                    "gpg is not installed; refusing to trust signing key without fingerprint verification"
                        .to_owned(),
                ],
            };
        }
        Err(err) => {
            return KeyVerificationResult {
                path: None,
                fingerprints: Vec::new(),
                trusted: false,
                expired: false,
                revoked: false,
                diagnostics: vec![format!("gpg execution failed: {err}")],
            };
        }
    };

    if !output.success() {
        return KeyVerificationResult {
            path: None,
            fingerprints: Vec::new(),
            trusted: false,
            expired: false,
            revoked: false,
            diagnostics: vec![format!(
                "gpg rejected signing key (exit {:?}): {}",
                output.status,
                output.stderr_lossy().trim()
            )],
        };
    }

    let records = parse_gpg_colons(&output.stdout_lossy());
    if records.is_empty() {
        return KeyVerificationResult {
            path: None,
            fingerprints: Vec::new(),
            trusted: false,
            expired: false,
            revoked: false,
            diagnostics: vec!["no primary OpenPGP key records found in signing key".to_owned()],
        };
    }

    let normalized_trusted: Vec<String> = trusted_fingerprints
        .iter()
        .map(|f| f.trim().replace(' ', "").to_ascii_uppercase())
        .collect();

    let mut fingerprints = Vec::new();
    let mut expired = false;
    let mut revoked = false;
    let mut all_trusted = true;
    let mut diagnostics = Vec::new();

    for rec in records {
        fingerprints.push(rec.fingerprint.clone());
        if rec.validity.contains('e') {
            expired = true;
            all_trusted = false;
            diagnostics.push(format!("key '{}' is expired", rec.fingerprint));
        }
        if rec.validity.contains('r') {
            revoked = true;
            all_trusted = false;
            diagnostics.push(format!("key '{}' is revoked", rec.fingerprint));
        }
        if !normalized_trusted.iter().any(|t| t == &rec.fingerprint) {
            all_trusted = false;
            diagnostics.push(format!(
                "key fingerprint '{}' is not in the trusted Mozilla fingerprint list",
                rec.fingerprint
            ));
        }
    }

    KeyVerificationResult {
        path: None,
        fingerprints,
        trusted: all_trusted,
        expired,
        revoked,
        diagnostics,
    }
}
