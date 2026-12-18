//! The compile-log tally and the status bar's caret field.
//!
//! Dev-C++'s compile log ends with "Errors: 1, Warnings: 0" and the status
//! bar repeats it. A build that failed only in the diagnostics — not in the
//! exit code — must still read as failed when the output panel is closed,
//! which is what these tests pin.
//!
//! Run: `cargo test -p devcpp-gtk --test build_tally`
use devcpp_core::diagnostics::{Diagnostic, Severity};

fn diagnostic(severity: Severity) -> Diagnostic {
    Diagnostic {
        severity,
        message: "boom".to_string(),
        file: Some(std::path::PathBuf::from("unit.cpp")),
        line: Some(12),
        column: Some(4),
        source_line: None,
    }
}

/// Errors and warnings are counted separately, because Dev-C++'s tally names
/// both and a single "problems" number loses the distinction.
#[gtk::test]
fn the_tally_separates_errors_from_warnings() {
    let panel = devcpp_gtk::panels::OutputPanel::new();
    assert_eq!(panel.counts(), (0, 0), "an empty panel has no tally");

    panel.add_diagnostic(&diagnostic(Severity::Error));
    panel.add_diagnostic(&diagnostic(Severity::Warning));
    panel.add_diagnostic(&diagnostic(Severity::Warning));
    let (errors, warnings) = panel.counts();
    assert_eq!(errors, 1);
    assert_eq!(warnings, 2);
}

/// Notes and info never inflate the tally: they carry no "problem".
#[gtk::test]
fn notes_are_counted_as_nothing() {
    let panel = devcpp_gtk::panels::OutputPanel::new();
    panel.add_diagnostic(&diagnostic(Severity::Note));
    panel.add_diagnostic(&diagnostic(Severity::Info));
    assert_eq!(panel.counts(), (0, 0));
    assert_eq!(panel.summary(), None, "no tally line without a problem");
}

/// "Jump to error" must skip warnings and notes.
#[gtk::test]
fn first_error_ignores_warnings_and_notes() {
    let panel = devcpp_gtk::panels::OutputPanel::new();
    panel.add_diagnostic(&diagnostic(Severity::Warning));
    panel.add_diagnostic(&diagnostic(Severity::Note));
    panel.add_diagnostic(&diagnostic(Severity::Error));
    assert_eq!(
        panel.first_error().map(|d| d.severity),
        Some(Severity::Error)
    );
}

/// A clean build has no tally line, so the log ends without a bogus
/// "0 error(s), 0 warning(s)".
#[gtk::test]
fn a_clean_build_has_no_summary() {
    let panel = devcpp_gtk::panels::OutputPanel::new();
    panel.append("make: Nothing to be done.\n");
    assert_eq!(panel.summary(), None);
}

/// The summary names both numbers in the order the status bar shows them.
#[gtk::test]
fn the_summary_names_errors_then_warnings() {
    let panel = devcpp_gtk::panels::OutputPanel::new();
    panel.add_diagnostic(&diagnostic(Severity::Error));
    panel.add_diagnostic(&diagnostic(Severity::Warning));
    assert_eq!(panel.summary().as_deref(), Some("1 error(s), 1 warning(s)"));
}

/// `clear` resets the tally too, or the next build would inherit the last
/// one's numbers.
#[gtk::test]
fn clearing_resets_the_tally() {
    let panel = devcpp_gtk::panels::OutputPanel::new();
    panel.add_diagnostic(&diagnostic(Severity::Error));
    assert_eq!(panel.counts().0, 1);
    panel.clear();
    assert_eq!(panel.counts(), (0, 0));
    assert_eq!(panel.summary(), None);
}

/// A diagnostic the build produced is still clickable next to the tally:
/// the counts and the click-to-jump share one list.
#[gtk::test]
fn the_tally_and_the_click_target_share_a_list() {
    let panel = devcpp_gtk::panels::OutputPanel::new();
    let error = diagnostic(Severity::Error);
    panel.add_diagnostic(&error);
    assert_eq!(panel.counts(), (1, 0));
    let jumped = panel.diagnostic(0).expect("the error is still listed");
    assert_eq!(jumped.message, "boom");
    assert_eq!(jumped.line, Some(12), "a click can still jump to it");
}
