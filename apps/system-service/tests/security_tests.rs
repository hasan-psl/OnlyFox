//! Security and unauthorized-access tests for `onlyfox-daemon` and `onlyfox-ipc`.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use onlyfox_core::{CommandOutput, CommandSpec, ExecError, ProcessRunner};
use onlyfox_daemon::auth::{AuthorizationGate, DenyAllAuthorizer};
use onlyfox_daemon::service::DaemonController;
use onlyfox_ipc::{IpcError, OpStatusDto, ServiceCallOutcome, classify_error_message};
use onlyfox_pkg_apt::keyring::{MAX_SIGNING_KEY_BYTES, MOZILLA_TRUSTED_FINGERPRINTS};
use onlyfox_pkg_apt::repository::{
    AptPackageAction, AptRepositoryManager, EXISTING_MOZILLA_SOURCES_REL, MANAGED_PREFERENCES_REL,
    MANAGED_SOURCES_REL, MOZILLA_KEYRING_REL,
};

const VALID_TEST_KEY: &[u8] = b"\
-----BEGIN PGP PUBLIC KEY BLOCK-----\n\
mQINBGTestKeyDataPlaceholderForOnlyFoxUnitTests\n\
-----END PGP PUBLIC KEY BLOCK-----\n";

struct RecordingRunner {
    calls: AtomicUsize,
}

impl RecordingRunner {
    fn new() -> Self {
        Self {
            calls: AtomicUsize::new(0),
        }
    }

    fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl ProcessRunner for RecordingRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, ExecError> {
        let prog = spec.program.to_string_lossy();
        if prog == "gpg" {
            let fpr = MOZILLA_TRUSTED_FINGERPRINTS[0];
            let text = format!(
                "pub:-:2048:1:C0BA5CE6DC6315A3:1620162483:::-:::scSC::::::23::0:\n\
fpr:::::::::{fpr}:\n\
uid:-::::1620162483::HASH::Mozilla APT Signer:\n"
            );
            return Ok(CommandOutput {
                status: Some(0),
                stdout: text.into_bytes(),
                stderr: Vec::new(),
            });
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        assert_eq!(prog, "/usr/bin/apt-get");
        // Verify structured args never invoke a shell.
        assert!(!spec.args.iter().any(|a| a == "-c" || a == "/bin/sh"));
        Ok(CommandOutput {
            status: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }
}

struct AllowSenderRequiredAuthorizer;

#[zbus::export::async_trait::async_trait]
impl AuthorizationGate for AllowSenderRequiredAuthorizer {
    async fn authorize(
        &self,
        sender: Option<&str>,
        _action_id: &str,
        _cancellation_id: &str,
    ) -> Result<(), IpcError> {
        if sender.is_none_or(str::is_empty) {
            return Err(IpcError::AuthorizationDenied("missing sender".to_owned()));
        }
        Ok(())
    }
}

#[tokio::test]
async fn unauthorized_calls_never_touch_disk_or_invoke_apt()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let runner = Arc::new(RecordingRunner::new());
    let apt = Arc::new(AptRepositoryManager::with_root(runner.clone(), tmp.path()));
    let ctrl = DaemonController::new(Arc::new(DenyAllAuthorizer), apt, "0.1.0");

    assert!(matches!(
        ctrl.add_mozilla_repository(Some(":1.42"), "amd64", "c1")
            .await,
        Err(IpcError::AuthorizationDenied(_))
    ));
    assert!(matches!(
        ctrl.remove_mozilla_repository(Some(":1.42"), "c2").await,
        Err(IpcError::AuthorizationDenied(_))
    ));
    assert!(matches!(
        ctrl.install_signing_key(Some(":1.42"), VALID_TEST_KEY.to_vec(), "c3")
            .await,
        Err(IpcError::AuthorizationDenied(_))
    ));
    assert!(matches!(
        ctrl.remove_signing_key(Some(":1.42"), "c4").await,
        Err(IpcError::AuthorizationDenied(_))
    ));
    assert!(matches!(
        ctrl.apply_source_preference(Some(":1.42"), "prefer_mozilla_apt", "c5")
            .await,
        Err(IpcError::AuthorizationDenied(_))
    ));
    assert!(matches!(
        ctrl.manage_firefox_package(Some(":1.42"), AptPackageAction::Install, "release", "c6")
            .await,
        Err(IpcError::AuthorizationDenied(_))
    ));

    assert!(!tmp.path().join(MANAGED_SOURCES_REL).exists());
    assert!(!tmp.path().join(MOZILLA_KEYRING_REL).exists());
    assert!(!tmp.path().join(MANAGED_PREFERENCES_REL).exists());
    assert_eq!(runner.call_count(), 0);
    Ok(())
}

#[tokio::test]
async fn missing_sender_and_invalid_inputs_are_rejected() -> Result<(), Box<dyn std::error::Error>>
{
    let tmp = tempfile::tempdir()?;
    let runner = Arc::new(RecordingRunner::new());
    let apt = Arc::new(AptRepositoryManager::with_root(runner.clone(), tmp.path()));
    let ctrl = DaemonController::new(Arc::new(AllowSenderRequiredAuthorizer), apt, "0.1.0");

    // Missing sender rejected even under permissive authorizer.
    assert!(matches!(
        ctrl.add_mozilla_repository(None, "amd64", "c1").await,
        Err(IpcError::AuthorizationDenied(_))
    ));

    // Malicious cancellation ID rejected.
    assert!(matches!(
        ctrl.add_mozilla_repository(Some(":1.1"), "amd64", "bad;rm -rf /")
            .await,
        Err(IpcError::InvalidArgument(_))
    ));

    // Unsupported architecture rejected.
    assert!(matches!(
        ctrl.add_mozilla_repository(Some(":1.1"), "amd64\nURIs: https://evil.invalid", "c2")
            .await,
        Err(IpcError::InvalidArgument(_))
    ));

    // Invalid, oversized, and private keys rejected.
    assert!(matches!(
        ctrl.install_signing_key(Some(":1.1"), b"not-a-key".to_vec(), "c3")
            .await,
        Err(IpcError::InvalidArgument(_))
    ));
    assert!(matches!(
        ctrl.install_signing_key(Some(":1.1"), vec![b'A'; MAX_SIGNING_KEY_BYTES + 1], "c4")
            .await,
        Err(IpcError::InvalidArgument(_))
    ));
    let private_key =
        b"-----BEGIN PGP PUBLIC KEY BLOCK-----\n-----BEGIN PGP PRIVATE KEY BLOCK-----\n-----END PGP PUBLIC KEY BLOCK-----";
    assert!(matches!(
        ctrl.install_signing_key(Some(":1.1"), private_key.to_vec(), "c5")
            .await,
        Err(IpcError::InvalidArgument(_))
    ));

    // Arbitrary package names / unknown channel rejected.
    assert!(matches!(
        ctrl.manage_firefox_package(Some(":1.1"), AptPackageAction::Install, "curl; id", "c6")
            .await,
        Err(IpcError::InvalidArgument(_))
    ));
    assert!(matches!(
        ctrl.apply_source_preference(Some(":1.1"), "arbitrary_policy", "c7")
            .await,
        Err(IpcError::InvalidArgument(_))
    ));
    assert_eq!(runner.call_count(), 0);
    Ok(())
}

#[tokio::test]
async fn authorized_lifecycle_creates_backups_and_executes_allowlisted_apt()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let runner = Arc::new(RecordingRunner::new());
    let apt = Arc::new(AptRepositoryManager::with_root(runner.clone(), tmp.path()));
    let ctrl = DaemonController::new(Arc::new(AllowSenderRequiredAuthorizer), apt, "0.1.0");

    let info = ctrl.service_info();
    assert_eq!(info.protocol_version, 1);
    assert!(!ctrl.verify_repository().repo_configured);

    let key_op = ctrl
        .install_signing_key(Some(":1.7"), VALID_TEST_KEY.to_vec(), "k1")
        .await?;
    assert_eq!(key_op.status, OpStatusDto::Succeeded);

    let repo_op = ctrl
        .add_mozilla_repository(Some(":1.7"), "amd64", "r1")
        .await?;
    assert_eq!(repo_op.status, OpStatusDto::Succeeded);

    let pref_op = ctrl
        .apply_source_preference(Some(":1.7"), "prefer_mozilla_apt", "p1")
        .await?;
    assert_eq!(pref_op.status, OpStatusDto::Succeeded);

    let verified = ctrl.verify_repository();
    assert!(verified.repo_configured);
    assert!(verified.signing_key_valid);
    assert!(verified.preference_configured);

    let sources_text = fs::read_to_string(tmp.path().join(MANAGED_SOURCES_REL))?;
    assert!(sources_text.contains("https://packages.mozilla.org/apt"));

    let pkg_op = ctrl
        .manage_firefox_package(Some(":1.7"), AptPackageAction::Install, "nightly", "i1")
        .await?;
    assert_eq!(pkg_op.status, OpStatusDto::Succeeded);
    assert_eq!(runner.call_count(), 1);

    // Removing creates rollback backup and clears managed file.
    let rm_op = ctrl.remove_mozilla_repository(Some(":1.7"), "r2").await?;
    assert_eq!(rm_op.status, OpStatusDto::Succeeded);
    assert!(!tmp.path().join(MANAGED_SOURCES_REL).exists());
    assert!(
        tmp.path()
            .join("var/lib/onlyfox/backups/onlyfox-mozilla.sources.bak")
            .is_file()
    );

    // Existing external mozilla.sources must NOT be silently overwritten.
    fs::write(
        tmp.path().join(EXISTING_MOZILLA_SOURCES_REL),
        "Types: deb\nURIs: https://packages.mozilla.org/apt\nSuites: mozilla\nComponents: main\nEnabled: yes\n",
    )?;
    assert!(matches!(
        ctrl.add_mozilla_repository(Some(":1.7"), "amd64", "r3")
            .await,
        Err(IpcError::OperationFailed(_))
    ));
    Ok(())
}

#[test]
fn desktop_error_classifier_distinguishes_all_ipc_outcomes() {
    assert!(matches!(
        classify_error_message::<()>("org.onlyfox.SystemService1.Error.AuthorizationDenied: no"),
        ServiceCallOutcome::AuthorizationDenied(_)
    ));
    assert!(matches!(
        classify_error_message::<()>("org.freedesktop.DBus.Error.AccessDenied: denied"),
        ServiceCallOutcome::AuthorizationDenied(_)
    ));
    assert!(matches!(
        classify_error_message::<()>("org.freedesktop.DBus.Error.ServiceUnknown: down"),
        ServiceCallOutcome::ServiceUnavailable(_)
    ));
    assert!(matches!(
        classify_error_message::<()>(
            "org.onlyfox.SystemService1.Error.OperationInterrupted: timeout"
        ),
        ServiceCallOutcome::Interrupted(_)
    ));
    assert!(matches!(
        classify_error_message::<()>("org.onlyfox.SystemService1.Error.UnsupportedOperation: nope"),
        ServiceCallOutcome::Unsupported(_)
    ));
    assert!(matches!(
        classify_error_message::<()>("org.onlyfox.SystemService1.Error.OperationFailed: boom"),
        ServiceCallOutcome::Failed(_)
    ));
}
