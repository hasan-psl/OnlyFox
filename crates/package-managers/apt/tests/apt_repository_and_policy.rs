//! Integration tests for APT candidate inspection, Mozilla repository discovery,
//! trusted OpenPGP fingerprint verification, conflict detection, and APT policies.

use std::fs;
use std::sync::Arc;

use onlyfox_core::{
    CommandOutput, CommandSpec, ExecError, FirefoxChannel, ProcessRunner, VersionInspector,
};
use onlyfox_pkg_apt::keyring::{
    MOZILLA_TRUSTED_FINGERPRINTS, discover_signing_keys, parse_gpg_colons,
    verify_key_bytes_with_runner,
};
use onlyfox_pkg_apt::policy::{
    AptPackageInspector, inspect_apt_preferences, parse_apt_cache_policy,
};
use onlyfox_pkg_apt::repository::{
    AptRepositoryManager, AptSourcePreference, EXISTING_MOZILLA_SOURCES_REL, MANAGED_SOURCES_REL,
    MOZILLA_KEYRING_REL, RepoSourceFormat, RepositoryAvailability, check_repository_availability,
    discover_mozilla_sources,
};

const VALID_ARMORED_KEY: &[u8] = b"\
-----BEGIN PGP PUBLIC KEY BLOCK-----\n\
mQINBGTestKeyDataPlaceholderForOnlyFoxUnitTests\n\
-----END PGP PUBLIC KEY BLOCK-----\n";

struct StubRunner {
    gpg_out: Result<CommandOutput, ExecError>,
    policy_out: Result<CommandOutput, ExecError>,
    curl_out: Result<CommandOutput, ExecError>,
}

impl StubRunner {
    fn clone_res(res: &Result<CommandOutput, ExecError>) -> Result<CommandOutput, ExecError> {
        match res {
            Ok(out) => Ok(out.clone()),
            Err(ExecError::NotFound { program }) => Err(ExecError::NotFound {
                program: program.clone(),
            }),
            Err(_) => Err(ExecError::NotFound {
                program: "stub".into(),
            }),
        }
    }
}

impl ProcessRunner for StubRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, ExecError> {
        let prog = spec.program.to_string_lossy();
        if prog == "gpg" {
            Self::clone_res(&self.gpg_out)
        } else if prog == "apt-cache" {
            Self::clone_res(&self.policy_out)
        } else if prog == "curl" {
            Self::clone_res(&self.curl_out)
        } else {
            Err(ExecError::NotFound {
                program: spec.program.clone(),
            })
        }
    }
}

fn gpg_colons(validity: &str, fpr: &str) -> CommandOutput {
    let text = format!(
        "pub:{validity}:2048:1:C0BA5CE6DC6315A3:1620162483:::-:::scSC::::::23::0:\n\
fpr:::::::::{fpr}:\n\
uid:-::::1620162483::HASH::Mozilla APT Signer:\n"
    );
    CommandOutput {
        status: Some(0),
        stdout: text.into_bytes(),
        stderr: Vec::new(),
    }
}

#[test]
fn parses_apt_cache_policy_versions_candidates_and_origins()
-> Result<(), Box<dyn std::error::Error>> {
    let stdout = "\
firefox:
  Installed: 161.0.1~build1
  Candidate: 162.0.1~build1
  Version table:
     1:1snap1-0ubuntu11 -1
        500 http://archive.ubuntu.com/ubuntu stonking/main amd64 Packages
     162.0.1~build1 1000
       1000 https://packages.mozilla.org/apt mozilla/main amd64 Packages
 *** 161.0.1~build1 1000
       1000 https://packages.mozilla.org/apt mozilla/main amd64 Packages
        100 /var/lib/dpkg/status
";

    let parsed = parse_apt_cache_policy(stdout);
    assert_eq!(parsed.len(), 1);
    let p = &parsed[0];
    assert_eq!(p.installed_version.as_deref(), Some("161.0.1~build1"));
    assert_eq!(p.candidate_version.as_deref(), Some("162.0.1~build1"));
    assert!(p.update_available());
    assert_eq!(
        p.installed_origin().as_deref(),
        Some("packages.mozilla.org")
    );
    assert!(p.origins().contains(&"ubuntu-archive".to_owned()));

    let inspector = AptPackageInspector::new(Arc::new(StubRunner {
        gpg_out: Ok(gpg_colons("-", MOZILLA_TRUSTED_FINGERPRINTS[0])),
        policy_out: Ok(CommandOutput {
            status: Some(0),
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
        }),
        curl_out: Ok(CommandOutput {
            status: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        }),
    }));
    let status = inspector.inspect_channel(FirefoxChannel::Stable)?;
    assert!(status.update_available());
    assert!(
        status
            .diagnostics
            .iter()
            .any(|d| d.code == "apt.update_available")
    );
    Ok(())
}

#[test]
fn keyring_verification_requires_trusted_unexpired_unrevoked_fingerprint() {
    let trusted_fpr = MOZILLA_TRUSTED_FINGERPRINTS[0];

    let parsed = parse_gpg_colons(&gpg_colons("-", trusted_fpr).stdout_lossy());
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].fingerprint, trusted_fpr);

    // 1. Trusted key passes.
    let ok_runner = StubRunner {
        gpg_out: Ok(gpg_colons("-", trusted_fpr)),
        policy_out: Err(ExecError::NotFound {
            program: "apt-cache".into(),
        }),
        curl_out: Err(ExecError::NotFound {
            program: "curl".into(),
        }),
    };
    assert!(
        verify_key_bytes_with_runner(&ok_runner, VALID_ARMORED_KEY, MOZILLA_TRUSTED_FINGERPRINTS)
            .is_ok()
    );

    // 2. Arbitrary HTTPS-downloaded key with wrong fingerprint MUST fail.
    let bad_fpr_runner = StubRunner {
        gpg_out: Ok(gpg_colons("-", "DEADBEEFDEADBEEFDEADBEEFDEADBEEFDEADBEEF")),
        policy_out: Err(ExecError::NotFound {
            program: "apt-cache".into(),
        }),
        curl_out: Err(ExecError::NotFound {
            program: "curl".into(),
        }),
    };
    let err = verify_key_bytes_with_runner(
        &bad_fpr_runner,
        VALID_ARMORED_KEY,
        MOZILLA_TRUSTED_FINGERPRINTS,
    );
    assert!(err.is_err());

    // 3. Expired key with matching fingerprint MUST fail.
    let expired_runner = StubRunner {
        gpg_out: Ok(gpg_colons("e", trusted_fpr)),
        policy_out: Err(ExecError::NotFound {
            program: "apt-cache".into(),
        }),
        curl_out: Err(ExecError::NotFound {
            program: "curl".into(),
        }),
    };
    assert!(
        verify_key_bytes_with_runner(
            &expired_runner,
            VALID_ARMORED_KEY,
            MOZILLA_TRUSTED_FINGERPRINTS
        )
        .is_err()
    );

    // 4. Revoked key with matching fingerprint MUST fail.
    let revoked_runner = StubRunner {
        gpg_out: Ok(gpg_colons("r", trusted_fpr)),
        policy_out: Err(ExecError::NotFound {
            program: "apt-cache".into(),
        }),
        curl_out: Err(ExecError::NotFound {
            program: "curl".into(),
        }),
    };
    assert!(
        verify_key_bytes_with_runner(
            &revoked_runner,
            VALID_ARMORED_KEY,
            MOZILLA_TRUSTED_FINGERPRINTS
        )
        .is_err()
    );

    // 5. Missing gpg MUST fail closed.
    let missing_gpg = StubRunner {
        gpg_out: Err(ExecError::NotFound {
            program: "gpg".into(),
        }),
        policy_out: Err(ExecError::NotFound {
            program: "apt-cache".into(),
        }),
        curl_out: Err(ExecError::NotFound {
            program: "curl".into(),
        }),
    };
    assert!(
        verify_key_bytes_with_runner(
            &missing_gpg,
            VALID_ARMORED_KEY,
            MOZILLA_TRUSTED_FINGERPRINTS
        )
        .is_err()
    );
}

#[test]
fn detects_repo_conflicts_and_refuses_to_overwrite_existing_config()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    fs::create_dir_all(tmp.path().join("etc/apt/sources.list.d"))?;
    fs::create_dir_all(tmp.path().join("etc/apt/preferences.d"))?;
    fs::create_dir_all(tmp.path().join("etc/apt/keyrings"))?;

    // Existing non-OnlyFox Mozilla deb822 config + duplicate legacy .list.
    fs::write(
        tmp.path().join(EXISTING_MOZILLA_SOURCES_REL),
        "Types: deb\nURIs: https://packages.mozilla.org/apt\nSuites: mozilla\nComponents: main\nSigned-By: /etc/apt/keyrings/other.asc\nEnabled: yes\n",
    )?;
    fs::write(
        tmp.path().join("etc/apt/sources.list.d/old-mozilla.list"),
        "deb [signed-by=/etc/apt/keyrings/packages.mozilla.org.asc] https://packages.mozilla.org/apt mozilla main\n",
    )?;
    // Conflicting APT preference files with different priorities.
    fs::write(
        tmp.path().join("etc/apt/preferences.d/mozilla-a"),
        "Package: *\nPin: origin packages.mozilla.org\nPin-Priority: 1000\n",
    )?;
    fs::write(
        tmp.path().join("etc/apt/preferences.d/mozilla-b"),
        "Package: firefox\nPin: origin packages.mozilla.org\nPin-Priority: 500\n",
    )?;
    fs::write(tmp.path().join(MOZILLA_KEYRING_REL), VALID_ARMORED_KEY)?;

    let sources = discover_mozilla_sources(tmp.path());
    assert_eq!(sources.len(), 2);
    assert!(sources.iter().any(|s| s.format == RepoSourceFormat::Deb822));
    assert!(
        sources
            .iter()
            .any(|s| s.format == RepoSourceFormat::LegacyList)
    );

    let keys = discover_signing_keys(tmp.path());
    assert_eq!(keys.len(), 1);
    assert!(keys[0].mozilla_related);

    let policy_status = inspect_apt_preferences(tmp.path());
    assert_eq!(policy_status.rules.len(), 2);
    assert!(policy_status.conflicts.len() >= 2);

    let runner = Arc::new(StubRunner {
        gpg_out: Ok(gpg_colons("-", MOZILLA_TRUSTED_FINGERPRINTS[0])),
        policy_out: Err(ExecError::NotFound {
            program: "apt-cache".into(),
        }),
        curl_out: Ok(CommandOutput {
            status: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        }),
    });
    let mgr = AptRepositoryManager::with_root(runner.clone(), tmp.path());

    let verification = mgr.verify_repository_with_availability(true);
    assert!(verification.repo_configured);
    assert!(verification.signing_key_valid);
    assert_eq!(verification.availability, RepositoryAvailability::Available);
    assert!(
        verification
            .conflicts
            .iter()
            .any(|c| c.code == "apt.duplicate_mozilla_sources")
    );
    assert!(
        verification
            .conflicts
            .iter()
            .any(|c| c.code == "apt.legacy_list_format")
    );
    assert!(
        verification
            .conflicts
            .iter()
            .any(|c| c.code == "apt.signing_key_path_mismatch")
    );
    assert!(
        verification
            .conflicts
            .iter()
            .any(|c| c.code == "apt.conflicting_pin_rules")
    );

    // MUST refuse to silently create/replace alongside existing external config!
    let add_res = mgr.add_mozilla_repository("amd64");
    assert!(add_res.is_err());
    assert!(!tmp.path().join(MANAGED_SOURCES_REL).exists());

    // Removing OnlyFox repo MUST NOT delete the user's existing mozilla.sources!
    let _ = mgr.remove_mozilla_repository()?;
    assert!(tmp.path().join(EXISTING_MOZILLA_SOURCES_REL).exists());

    // Unreachable HTTPS probe reported honestly.
    let down_runner = StubRunner {
        gpg_out: Err(ExecError::NotFound {
            program: "gpg".into(),
        }),
        policy_out: Err(ExecError::NotFound {
            program: "apt-cache".into(),
        }),
        curl_out: Ok(CommandOutput {
            status: Some(6),
            stdout: Vec::new(),
            stderr: b"Could not resolve host".to_vec(),
        }),
    };
    assert!(matches!(
        check_repository_availability(&down_runner),
        RepositoryAvailability::Unreachable(_)
    ));

    // Applying/removing OnlyFox preference file stays isolated.
    let _ = mgr.apply_preferences(AptSourcePreference::PreferMozillaApt)?;
    assert!(
        tmp.path()
            .join("etc/apt/preferences.d/onlyfox-mozilla")
            .is_file()
    );
    let _ = mgr.apply_preferences(AptSourcePreference::NoPreference)?;
    assert!(
        !tmp.path()
            .join("etc/apt/preferences.d/onlyfox-mozilla")
            .exists()
    );
    Ok(())
}
