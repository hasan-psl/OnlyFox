# OnlyFox Development Guide

## Target Platform

- **OS:** Ubuntu 26.10
- **Rust:** `edition = "2024"`, MSRV `1.92` (required by `gtk4 0.11.5` / `gtk-rs 0.22`; verified on `rustc 1.97.1` / `cargo 1.97.1`)
- **GTK / libadwaita target libraries:** `libgtk-4-1 4.24.1+ds-1`, `libadwaita-1-0 1.10.0-0ubuntu2`

## System Dependencies (Ubuntu 26.10)

Install the development headers required to compile `gtk4` / `libadwaita` and the
Rust formatting/linting tools:

```sh
sudo apt update
sudo apt install libgtk-4-dev libadwaita-1-dev pkg-config rustfmt rust-clippy
```

*(Note: `gtk4` `0.11.5` and `libadwaita` `0.9.2` currently use baseline API features
for broader distro compatibility; Ubuntu 26.10 also supports enabling `v4_24` and
`v1_10` if newer APIs are needed later.)*

## Conventions

### Error Handling
- Library crates define strongly typed error enums using `thiserror` (never `String` errors).
- Filesystem I/O errors use contextual helpers such as `CoreError::io(operation, path, source)`.
- Never silently ignore errors. Workspace lints warn on `unwrap_used`, `expect_used`, and `todo`.
- Map errors explicitly across crate and D-Bus boundaries.

### Logging & Tracing
- Binaries (`onlyfox-desktop` and `onlyfox-daemon`) initialize `tracing-subscriber`
  using `ONLYFOX_LOG` (falling back to `RUST_LOG`, default `info`).
- `onlyfox-desktop` writes formatted logs to `stderr`.
- `onlyfox-daemon` writes non-ANSI, journald-friendly logs to `stderr`.
- Library crates must never install a global tracing subscriber.

### Configuration & Application-Data Directories

Resolved by `onlyfox_core::paths`:

| Scope | Variable / Fallback | Path |
| :--- | :--- | :--- |
| User config | `$XDG_CONFIG_HOME` / `~/.config` | `<base>/onlyfox` |
| User data | `$XDG_DATA_HOME` / `~/.local/share` | `<base>/onlyfox` |
| User state | `$XDG_STATE_HOME` / `~/.local/state` | `<base>/onlyfox` |
| User cache | `$XDG_CACHE_HOME` / `~/.cache` | `<base>/onlyfox` |
| User backups | Derived from data dir | `<data_dir>/backups` |
| System config | Fixed (`onlyfox-daemon`) | `/etc/onlyfox` |
| System state | Fixed (`onlyfox-daemon`) | `/var/lib/onlyfox` |
| System runtime | Fixed (`onlyfox-daemon`) | `/run/onlyfox` |
| System backups | Fixed (`onlyfox-daemon`) | `/var/lib/onlyfox/backups` |

## Verification Commands

```sh
cargo fmt --check
cargo clippy --workspace --all-targets
cargo test --workspace
cargo check --workspace
```
