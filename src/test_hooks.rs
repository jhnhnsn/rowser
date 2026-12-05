//! The gate on the hidden test hooks: `ROWSER_TEST_*` environment variables
//! and hidden test flags. Debug builds (`cargo test`) keep them; a release
//! build ignores the variables and refuses the flags (docs/spec.md, Tests).

use std::ffi::OsString;

/// True when this build acts on the hidden test hooks: debug builds only.
pub const ENABLED: bool = cfg!(debug_assertions);

/// Reads the hidden test variable `name`, or `None` in a release build.
pub fn var_os(name: &str) -> Option<OsString> {
    var_from(ENABLED, name, |k| std::env::var_os(k))
}

/// [`var_os`] with the gate and the lookup given, so tests can check the
/// release path in a debug build.
pub fn var_from(
    enabled: bool,
    name: &str,
    lookup: impl Fn(&str) -> Option<OsString>,
) -> Option<OsString> {
    if enabled {
        lookup(name)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_build(k: &str) -> Option<OsString> {
        (k == "ROWSER_TEST_LOCAL_BUILD").then(|| OsString::from("/tmp/rowser"))
    }

    #[test]
    fn a_release_build_ignores_rowser_test_local_build() {
        assert_eq!(
            var_from(false, "ROWSER_TEST_LOCAL_BUILD", local_build),
            None
        );
    }

    #[test]
    fn a_debug_build_reads_rowser_test_local_build() {
        assert_eq!(
            var_from(true, "ROWSER_TEST_LOCAL_BUILD", local_build),
            Some(OsString::from("/tmp/rowser"))
        );
    }
}
