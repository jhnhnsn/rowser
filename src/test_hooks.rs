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

    /// Guard: every `ROWSER_TEST_*` read goes through this gate. Outside
    /// this file, a `ROWSER_TEST_` literal may only name a `*_VAR`
    /// constant, and no code reads such a constant with `std::env`.
    #[test]
    fn every_test_variable_read_goes_through_the_gate() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![src];
        let mut bad = Vec::new();
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") || path.ends_with("test_hooks.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                for (n, line) in text.lines().enumerate() {
                    let t = line.trim_start();
                    let literal = line.contains("\"ROWSER_TEST_")
                        && !(t.contains("const ") && t.contains("_VAR: &str = \"ROWSER_TEST_"));
                    let direct = line.contains("env::var") && line.contains("TEST_");
                    if literal || direct {
                        bad.push(format!("{}:{}: {}", path.display(), n + 1, t));
                    }
                }
            }
        }
        assert!(
            bad.is_empty(),
            "read through test_hooks::var_os:\n{}",
            bad.join("\n")
        );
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
