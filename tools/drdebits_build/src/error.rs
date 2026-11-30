// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! The failures the original builder distinguished, by the Python exception
//! that carried them. Each command reports or escalates them as the Python
//! command did, so a malformed input and a checker that fell over keep their
//! separate exit codes.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    /// `ModelError`: a source or record that does not meet its contract.
    Model(String),
    /// `BuildError`: the tree cannot be built at all.
    Build(String),
    /// `OSError`, already rendered as Python renders it.
    Os(String),
    /// `UnicodeDecodeError`, already rendered.
    Decode(String),
    /// `HarnessError`: a responses file the scorer refuses.
    Harness(String),
    /// `BundleError`: a bundle that fails its approved manifest.
    Bundle(String),
    /// Any other exception, which the Python builder let escape as a traceback.
    Internal(String),
}

impl fmt::Display for Fail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fail::Model(m)
            | Fail::Build(m)
            | Fail::Os(m)
            | Fail::Decode(m)
            | Fail::Harness(m)
            | Fail::Bundle(m) => f.write_str(m),
            Fail::Internal(m) => write!(f, "unexpected error: {m}"),
        }
    }
}

impl Fail {
    /// Python's `ValueError` family, which `except ValueError` also catches.
    pub fn is_value_error(&self) -> bool {
        matches!(self, Fail::Decode(_) | Fail::Bundle(_))
    }
}

#[cfg(test)]
thread_local! {
    static FAULT: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// Make the I/O step named `step` fail on this thread, for a unit test of an
/// error only a race or a full disk could otherwise cause.
#[cfg(test)]
pub(crate) fn arm_fault(step: &'static str) {
    FAULT.with(|f| f.set(Some(step)));
}

/// Run before an I/O step: fails once where a unit test armed that step.
#[cfg(test)]
pub(crate) fn fault(step: &str) -> std::io::Result<()> {
    if FAULT.with(|f| f.get()) == Some(step) {
        FAULT.with(|f| f.set(None));
        return Err(std::io::Error::other("injected fault"));
    }
    Ok(())
}

/// Release and integration-test builds carry no fault hook.
#[cfg(not(test))]
pub(crate) fn fault(_step: &str) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_failure_prints_its_message() {
        for (fail, shown, value_error) in [
            (Fail::Model("m".into()), "m", false),
            (Fail::Build("b".into()), "b", false),
            (Fail::Os("o".into()), "o", false),
            (Fail::Decode("d".into()), "d", true),
            (Fail::Harness("h".into()), "h", false),
            (Fail::Bundle("u".into()), "u", true),
            (
                Fail::Internal("KeyError: 'x'".into()),
                "unexpected error: KeyError: 'x'",
                false,
            ),
        ] {
            assert_eq!(fail.to_string(), shown);
            // UnicodeDecodeError and BundleError are the ValueError family.
            assert_eq!(fail.is_value_error(), value_error, "{fail:?}");
        }
    }
}
