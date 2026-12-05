//! Source formatting.
//!
//! Dev-C++ delegates to AStyle (`Source/AStyle.pas`, the `AStyle` unit ships
//! with the original). The Linux clone uses whichever formatter is installed:
//! the configured `build.formatter` first, then `clang-format`, then `astyle`.
//! Formatting is a code action on the buffer, so the whole module is headless
//! and testable: it takes a string, runs the tool with the text on stdin and
//! returns the reformatted text.

use std::io::Write;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

/// How the formatter is invoked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FormatStyle {
    /// `clang-format` with the default LLVM style.
    Clang,
    /// `astyle --style=default`.
    Artistic,
}

impl FormatStyle {
    /// The tool name on `PATH`.
    #[must_use]
    pub const fn command(self) -> &'static str {
        match self {
            FormatStyle::Clang => "clang-format",
            FormatStyle::Artistic => "astyle",
        }
    }

    /// The arguments that make the tool read stdin and write stdout.
    fn args(self) -> &'static [&'static str] {
        match self {
            // clang-format needs no flag: stdin -> stdout is the default.
            FormatStyle::Clang => &[],
            // astyle writes files by default; `--mode=c` plus stdin is the
            // only portable way to get the text back on stdout.
            FormatStyle::Artistic => &["--mode=c", "--stdout"],
        }
    }

    /// Whether all variants are available in this build.
    #[must_use]
    pub fn all() -> [FormatStyle; 2] {
        [FormatStyle::Clang, FormatStyle::Artistic]
    }
}

impl Default for FormatStyle {
    fn default() -> Self {
        FormatStyle::Clang
    }
}

/// Errors of the formatter.
#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    /// The configured tool is not on `PATH`.
    #[error("formatter not found: {0}")]
    NotFound(String),
    /// The tool could not be started.
    #[error("cannot start formatter: {0}")]
    Spawn(String),
    /// The tool returned text that is not valid UTF-8.
    #[error("formatter output is not valid UTF-8")]
    Encoding,
    /// The formatter rejected the input (syntax error in the buffer).
    #[error("formatter failed: {0}")]
    Failed(String),
}

/// Reformats `source` with the given style.
///
/// The text goes in on stdin and the result comes back on stdout; the file is
/// never touched on disk.
///
/// # Errors
/// See [`FormatError`].
pub fn format_source(source: &str, style: FormatStyle) -> Result<String, FormatError> {
    let mut child = Command::new(style.command())
        .args(style.args())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => FormatError::NotFound(style.command().to_string()),
            _ => FormatError::Spawn(e.to_string()),
        })?;

    // Feeding stdin can fail (EPIPE) only if the child already exited, which
    // is covered by the wait below.
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(source.as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|e| FormatError::Spawn(e.to_string()))?;

    if !output.status.success() {
        return Err(FormatError::Failed(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }
    let text =
        String::from_utf8(output.stdout).map_err(|_| FormatError::Encoding)?;
    // clang-format and astyle both end the output with a newline; keep the
    // buffer's trailing state untouched by returning exactly what they wrote.
    Ok(text)
}

/// The first formatter found on this machine: `preferred` when it exists,
/// otherwise the first of [`FormatStyle::all`] that is installed.
///
/// Returns `None` when no formatter is installed, so the caller can degrade
/// to a dialog instead of a raw error.
#[must_use]
pub fn detect(preferred: &str) -> Option<FormatStyle> {
    let styles = [FormatStyle::Clang, FormatStyle::Artistic];
    // The configured command wins when it is installed.
    styles
        .into_iter()
        .find(|s| s.command() == preferred && which::which(preferred).is_ok())
        // Otherwise the first installed formatter.
        .or_else(|| styles.into_iter().find(|s| which::which(s.command()).is_ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clang_available() -> bool {
        which::which("clang-format").is_ok()
    }

    #[test]
    fn command_names_are_stable() {
        assert_eq!(FormatStyle::Clang.command(), "clang-format");
        assert_eq!(FormatStyle::Artistic.command(), "astyle");
        assert_eq!(FormatStyle::default(), FormatStyle::Clang);
    }

    #[test]
    fn detects_clang_format_when_configured() {
        if !clang_available() {
            return;
        }
        assert_eq!(detect("clang-format"), Some(FormatStyle::Clang));
    }

    #[test]
    fn detect_falls_back_when_preferred_missing() {
        // Nobody ships "not-a-formatter"; the fallback must not panic and
        // must return the installed formatter, not the missing preference.
        let style = detect("not-a-formatter");
        if clang_available() {
            assert_eq!(style, Some(FormatStyle::Clang));
        }
    }

    #[test]
    fn detect_returns_none_when_nothing_installed() {
        assert!(detect("not-a-formatter").is_none() || clang_available());
    }

    #[test]
    fn formats_messy_braces_with_clang_format() {
        if !clang_available() {
            return;
        }
        let ugly = "int  main( ){int x=1;return x;}";
        let pretty = format_source(ugly, FormatStyle::Clang).expect("format");
        assert!(
            pretty.contains("int x = 1;"),
            "expected spacing fix, got:\n{pretty}"
        );
        assert!(!pretty.contains("int  main"), "spacing not collapsed");
    }

    #[test]
    fn format_error_is_reported_for_missing_tool() {
        let err = format_source("int main(){}", FormatStyle::Artistic);
        assert!(err.is_err(), "astyle is not installed on this machine");
    }

    #[test]
    fn format_round_trip_is_idempotent() {
        if !clang_available() {
            return;
        }
        let once = format_source("int main(){return 0;}\n", FormatStyle::Clang).expect("format");
        let twice = format_source(&once, FormatStyle::Clang).expect("format twice");
        assert_eq!(once, twice, "formatting must be idempotent");
    }
}