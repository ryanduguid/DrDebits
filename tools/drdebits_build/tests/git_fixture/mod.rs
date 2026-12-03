// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

/// A child of a synthetic repository must not inherit the committing worktree's Git environment.
pub fn fixture_command(dir: &Path, program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    cmd.current_dir(dir).env_clear();
    for key in ["PATH", "SYSTEMROOT", "TEMP", "TMP"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd.env("HOME", dir)
        .env("USERPROFILE", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        );
    cmd
}
