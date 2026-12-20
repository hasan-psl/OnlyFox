//! Shell-free structured subprocess execution contract.
//!
//! Implementations MUST execute `program` directly with `args` (never via
//! `/bin/sh -c`) and SHOULD enforce `LC_ALL=C.UTF-8` / `LANG=C.UTF-8` so
//! downstream parsers never depend on localized human-readable output.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::Command;

use crate::error::ExecError;

/// Structured, shell-free subprocess specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    /// Executable name or absolute path.
    pub program: PathBuf,
    /// Structured argv elements (excluding `argv[0]`).
    pub args: Vec<OsString>,
    /// Additional environment overrides.
    pub env: Vec<(OsString, OsString)>,
}

impl CommandSpec {
    /// Construct a [`CommandSpec`] with `LC_ALL=C.UTF-8` and `LANG=C.UTF-8` forced.
    pub fn new(
        program: impl Into<PathBuf>,
        args: impl IntoIterator<Item = impl Into<OsString>>,
    ) -> Self {
        Self {
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
            env: vec![
                (OsString::from("LC_ALL"), OsString::from("C.UTF-8")),
                (OsString::from("LANG"), OsString::from("C.UTF-8")),
            ],
        }
    }
}

/// Captured stdout, stderr, and exit status of a completed command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// Process exit code, or `None` if terminated by signal.
    pub status: Option<i32>,
    /// Raw stdout bytes.
    pub stdout: Vec<u8>,
    /// Raw stderr bytes.
    pub stderr: Vec<u8>,
}

impl CommandOutput {
    /// Whether the process exited with status code `0`.
    pub fn success(&self) -> bool {
        self.status == Some(0)
    }

    /// Decode stdout as lossy UTF-8.
    pub fn stdout_lossy(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.stdout)
    }

    /// Decode stderr as lossy UTF-8.
    pub fn stderr_lossy(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.stderr)
    }
}

/// Injectable subprocess runner enabling deterministic fixture-based tests.
pub trait ProcessRunner: Send + Sync {
    /// Execute `spec` directly without invoking a shell.
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, ExecError>;
}

/// Production [`ProcessRunner`] backed by `std::process::Command`.
#[derive(Debug, Default, Clone, Copy)]
pub struct StdProcessRunner;

impl ProcessRunner for StdProcessRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, ExecError> {
        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args);
        for (key, value) in &spec.env {
            cmd.env(key, value);
        }

        let output = cmd.output().map_err(|source| {
            if source.kind() == io::ErrorKind::NotFound {
                ExecError::NotFound {
                    program: spec.program.clone(),
                }
            } else {
                ExecError::Spawn {
                    program: spec.program.clone(),
                    source,
                }
            }
        })?;

        Ok(CommandOutput {
            status: output.status.code(),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }
}
