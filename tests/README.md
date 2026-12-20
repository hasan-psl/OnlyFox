# Tests & Fixtures

Because OnlyFox is a virtual Cargo workspace (no root package), Cargo automatically
discovers:

- **Unit tests** inside each crate's `src/` modules (`#[cfg(test)]`).
- **Integration tests** inside each crate's `tests/` directory (for example,
  `crates/core/tests/` and `crates/ipc/tests/`).

Shared read-only test fixtures (sample `.sources` files, `apt-cache policy` outputs,
`profiles.ini` files, theme manifests) live under `tests/fixtures/` so multiple crates
can reference them without duplicating test data.
