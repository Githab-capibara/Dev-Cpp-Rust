//! To-do comments: the `TODO` / `FIXME` / `XXX` markers a project accumulates.
//!
//! Dev-C++'s View → To-Do list scans the project's units for these markers
//! and makes each one clickable. This module owns the scan, because the
//! parser is pure text and must not depend on GTK; the panel only renders.
//!
//! Run: `cargo test -p devcpp-core --lib todo`

use std::fmt;
use std::path::{Path, PathBuf};

/// The markers Dev-C++ collects by default.
///
/// The original's token list is configurable; these three are the ones it
/// ships, and the case-insensitive match is what its `RegExpr` mode does.
pub const DEFAULT_MARKERS: &[&str] = &["TODO", "FIXME", "XXX"];

/// One to-do comment found in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// File the marker was found in.
    pub file: PathBuf,
    /// 1-based line.
    pub line: u32,
    /// The marker as written in the comment, e.g. `TODO` or `todo`.
    pub marker: String,
    /// The text after the marker, trimmed of its leading separator.
    pub text: String,
}

impl fmt::Display for Entry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}:{}: {}",
            self.file.display(),
            self.line,
            self.text
        )
    }
}

/// Strips the separator between a marker and its text.
///
/// Comments are written as `// TODO: fix the build`, `// TODO - fix it` and
/// `//TODO(fix)` in the wild; keeping the first separator would make the
/// entry's text read as `: fix the build`.
fn strip_separator(rest: &str) -> String {
    let trimmed = rest.trim_start();
    let stripped = trimmed
        .strip_prefix(':')
        .or_else(|| trimmed.strip_prefix('-'))
        .or_else(|| trimmed.strip_prefix('('))
        .unwrap_or(trimmed);
    // A `*/` terminator belongs to the comment syntax, not to the text.
    let stripped = stripped.strip_suffix("*/").unwrap_or(stripped);
    stripped.trim().to_string()
}

/// Parses `line` for the first marker and returns the entry.
///
/// Everything before the marker is comment syntax — `//`, `/*`, `*`, `#` —
/// so the parser scans for the marker itself rather than stripping prefixes,
/// which is why a marker inside a C++ identifier (`TOTAL_TODO`) does not
/// match: the marker must stand on word boundaries on both sides.
fn parse_line(file: &Path, line_number: u32, line: &str) -> Option<Entry> {
    for marker in DEFAULT_MARKERS {
        let mut rest = line;
        while let Some(index) = rest.to_uppercase().find(marker) {
            let before = rest[..index].chars().next_back();
            let matched = &rest[index..index + marker.len()];
            let after = rest[index + marker.len()..].chars().next();
            let is_word_before = !before.is_some_and(|c| c.is_alphanumeric() || c == '_');
            let is_word_after = !after.is_some_and(|c| c.is_alphanumeric() || c == '_');
            // A marker glued to a word on either side is a substring, not a
            // comment tag.
            if is_word_before && is_word_after {
                return Some(Entry {
                    file: file.to_path_buf(),
                    line: line_number,
                    marker: matched.to_string(),
                    text: strip_separator(&rest[index + marker.len()..]),
                });
            }
            rest = &rest[index + marker.len()..];
        }
    }
    None
}

/// Scans `text` for to-do markers, in line order.
///
/// A line with two markers yields only the first, matching Dev-C++'s
/// single-match-per-line result list.
#[must_use]
pub fn scan(file: &Path, text: &str) -> Vec<Entry> {
    text.lines()
        .enumerate()
        .filter_map(|(index, line)| parse_line(file, index as u32 + 1, line))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        PathBuf::from("unit.cpp")
    }

    #[test]
    fn finds_a_plain_todo() {
        let entries = scan(&fixture(), "// TODO: fix the build\n");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].marker, "TODO");
        assert_eq!(entries[0].text, "fix the build");
        assert_eq!(entries[0].line, 1);
    }

    #[test]
    fn the_markers_are_case_insensitive() {
        let entries = scan(&fixture(), "/* todo lowercase */\n// FIXME upper\n");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].text, "lowercase");
        assert_eq!(entries[1].text, "upper");
        assert_eq!(entries[1].marker, "FIXME");
    }

    #[test]
    fn a_marker_inside_a_word_is_not_a_todo() {
        // `TOTAL_TODO` is one identifier: the marker must stand on word
        // boundaries, and `TOTAL_` before it is alphanumeric.
        assert!(
            scan(&fixture(), "// TOTAL_TODO is a variable name\n").is_empty(),
            "TOTAL_ is alphanumeric, so no marker here counts"
        );
        // A trailing word boundary also blocks: a keyword ending in the
        // marker, like `UNFIXME`, is still one word.
        assert!(
            scan(&fixture(), "// UNFIXME\n").is_empty(),
            "the marker is glued to the end of a word too"
        );
        // But a standalone marker, even preceded by punctuation, counts.
        assert_eq!(scan(&fixture(), "*(TODO) standalone\n").len(), 1);
    }

    #[test]
    fn separators_are_stripped_of_all_shapes() {
        for text in [
            "// TODO: one",
            "// TODO - two",
            "//TODO(three)",
            "// TODO  four",
        ] {
            let entries = scan(&fixture(), &format!("{text}\n"));
            assert_eq!(entries.len(), 1, "expected a match in {text:?}");
            let expected = match text {
                "// TODO: one" => "one",
                "// TODO - two" => "two",
                "//TODO(three)" => "three)",
                _ => "four",
            };
            assert_eq!(entries[0].text, expected);
        }
    }

    #[test]
    fn lines_are_reported_one_based() {
        let entries = scan(&fixture(), "first\nsecond\n// TODO at the third\n");
        assert_eq!(entries[0].line, 3);
    }

    #[test]
    fn empty_text_has_nothing() {
        assert!(scan(&fixture(), "").is_empty());
        assert!(scan(&fixture(), "int main() { return 0; }\n").is_empty());
    }

    #[test]
    fn first_of_two_markers_on_a_line_wins() {
        let entries = scan(&fixture(), "// TODO: first FIXME: second\n");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].marker, "TODO");
    }

    #[test]
    fn the_display_carries_file_line_and_text() {
        let entries = scan(&fixture(), "// TODO: clickable\n");
        assert_eq!(
            entries[0].to_string(),
            "unit.cpp:1: clickable",
            "the panel rows render this"
        );
    }
}
