//! Dev-C++ keyboard map parity.
//!
//! The original binds the build pipeline to F9/F10/F11/F12 and debugging to
//! F5/F4/F6/F7/F8. These tests pin the complete map and reject duplicate
//! accelerators: one GTK action silently swallowing another is easy to miss
//! in a large menu.
use std::collections::HashSet;

use devcpp_gtk::shortcuts::ACCELERATORS;

#[test]
fn original_devcpp_function_keys_are_bound() {
    let expected = [
        ("build", "F9"),
        ("run", "F10"),
        ("compile-run", "F11"),
        ("rebuild", "F12"),
        ("debug", "F5"),
        ("toggle-breakpoint", "F4"),
        ("debug-stop", "F6"),
        ("debug-next", "F7"),
        ("debug-step", "F8"),
    ];

    for (action, key) in expected {
        assert_eq!(
            ACCELERATORS
                .iter()
                .find(|(name, _)| *name == action)
                .map(|(_, accelerator)| *accelerator),
            Some(key),
            "action {action} must keep original shortcut {key}"
        );
    }
}

#[test]
fn original_devcpp_control_shortcuts_are_bound() {
    let expected = [
        ("save-all", "<Shift><Control>s"),
        ("close-tab", "<Control>w"),
        ("close-all-tabs", "<Shift><Control>w"),
        ("replace", "<Control>r"),
        ("project-options", "<Control>h"),
        ("goto-line", "<Control>g"),
        ("goto-function", "<Shift><Control>g"),
        ("format", "<Shift><Control>a"),
        ("find-in-files", "<Shift><Control>f"),
        ("toggle-inline-comment", "<Control>semicolon"),
        ("duplicate-line", "<Control>e"),
        ("delete-line", "<Control>d"),
    ];

    for (action, key) in expected {
        assert_eq!(
            ACCELERATORS
                .iter()
                .find(|(name, _)| *name == action)
                .map(|(_, accelerator)| *accelerator),
            Some(key),
            "action {action} must keep original shortcut {key}"
        );
    }
}

#[test]
fn no_accelerator_is_bound_twice() {
    let mut seen = HashSet::new();
    for (action, accelerator) in ACCELERATORS {
        assert!(
            seen.insert(*accelerator),
            "accelerator {accelerator} is assigned twice; action {action} would be swallowed"
        );
    }
}

#[test]
fn every_accelerated_action_has_a_name() {
    for (action, accelerator) in ACCELERATORS {
        assert!(!action.is_empty(), "empty action for {accelerator}");
        assert!(!accelerator.is_empty(), "empty accelerator for {action}");
    }
}
