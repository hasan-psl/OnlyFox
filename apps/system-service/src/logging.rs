//! Tracing subscriber initialization for `onlyfox-daemon`.

use tracing_subscriber::EnvFilter;

/// Initialize non-ANSI, journald-friendly structured tracing writing to stderr.
///
/// Reads `ONLYFOX_LOG` first, then `RUST_LOG`, defaulting to `info`.
pub(crate) fn init_tracing() {
    let filter = EnvFilter::try_from_env("ONLYFOX_LOG")
        .or_else(|_| EnvFilter::try_from_default_env())
        .unwrap_or_else(|_| EnvFilter::new("info"));

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_target(true)
        .with_writer(std::io::stderr)
        .init();
}
