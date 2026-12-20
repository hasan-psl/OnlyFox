//! Privileged system D-Bus service entrypoint (`onlyfox-daemon`).
//!
//! Enforces Polkit authorization and strict allow-list validation on every
//! mutating operation, delegating only fixed Firefox/Mozilla-APT tasks to
//! `onlyfox-pkg-apt`. Never links GTK, UI, rendering, or user-profile crates.

mod logging;

use std::process::ExitCode;
use std::sync::Arc;

use onlyfox_core::{ProcessRunner, StdProcessRunner, SystemPaths};
use onlyfox_daemon::auth::PolkitAuthorizer;
use onlyfox_daemon::service::{
    DaemonController, MozillaRepositoryInterface, PackageManagerInterface, ServiceInfoInterface,
    SourcePolicyInterface,
};
use onlyfox_ipc::constants::{SYSTEM_BUS_NAME, SYSTEM_OBJECT_PATH};
use onlyfox_pkg_apt::repository::AptRepositoryManager;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    logging::init_tracing();

    tracing::info!(
        bus_name = SYSTEM_BUS_NAME,
        object_path = SYSTEM_OBJECT_PATH,
        config_dir = SystemPaths::CONFIG_DIR,
        state_dir = SystemPaths::STATE_DIR,
        version = env!("CARGO_PKG_VERSION"),
        "starting onlyfox-daemon"
    );

    if let Err(err) = run_daemon().await {
        tracing::error!(error = %err, "onlyfox-daemon exited with error");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

async fn run_daemon() -> Result<(), Box<dyn std::error::Error>> {
    let auth_conn = zbus::Connection::system().await?;
    let authorizer = Arc::new(PolkitAuthorizer::new(auth_conn));
    let runner: Arc<dyn ProcessRunner> = Arc::new(StdProcessRunner);
    let apt = Arc::new(AptRepositoryManager::new(runner));
    let controller = Arc::new(DaemonController::new(
        authorizer,
        apt,
        env!("CARGO_PKG_VERSION"),
    ));

    let _conn = zbus::conn::Builder::system()
        .name(SYSTEM_BUS_NAME)
        .serve_at(
            SYSTEM_OBJECT_PATH,
            ServiceInfoInterface::new(Arc::clone(&controller)),
        )
        .serve_at(
            SYSTEM_OBJECT_PATH,
            MozillaRepositoryInterface::new(Arc::clone(&controller)),
        )
        .serve_at(
            SYSTEM_OBJECT_PATH,
            SourcePolicyInterface::new(Arc::clone(&controller)),
        )
        .serve_at(SYSTEM_OBJECT_PATH, PackageManagerInterface::new(controller))
        .build()
        .await?;

    tracing::info!(bus_name = SYSTEM_BUS_NAME, "system D-Bus service active");
    wait_for_shutdown_signal().await;
    tracing::info!("shutdown signal received; stopping onlyfox-daemon");
    Ok(())
}

async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm = signal(SignalKind::terminate()).ok();
        if let Some(ref mut term) = sigterm {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
        } else {
            let _ = tokio::signal::ctrl_c().await;
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
