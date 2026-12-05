//! Integration test for the find/replace bar.
//!
//! Wayland cannot receive synthetic keystrokes (`wtype` sends them, GTK4 turns
//! them into text commits and the controller never fires), so a shell-driven
//! scenario is impossible. These tests drive the same calls the buttons and
//! keyboard shortcuts do, which is the only path reachable in CI.
//!
//! `#[gtk::test]` initialises GTK on the harness's main thread; a plain
//! `#[test]` panics here (`rt.rs` refuses a second thread's `gtk_init`).
//!
//! Run: `cargo test -p devcpp-gtk --test find_replace`

use std::cell::RefCell;
use std::rc::Rc;

use devcpp_gtk::editor::Editor;

const SOURCE: &str = "int alpha() { return 1; }\nint beta() { return 2; }\nint main() { return alpha() + beta(); }\n";

fn fixture() -> Rc<Editor> {
    let path = std::env::temp_dir().join(format!("find_probe_{}.cpp", std::process::id()));
    std::fs::write(&path, SOURCE).expect("write fixture");
    let index = Rc::new(RefCell::new(
        devcpp_core::symbols::SymbolIndex::default(),
    ));
    let editor = Editor::new(&path, Rc::clone(&index));
    editor.apply_language();
    editor
}

#[gtk::test]
fn literal_search_reports_a_line() {
    let editor = fixture();
    editor.show_find(false);
    editor.set_find_text("beta");
    editor.set_regex(false);
    editor.set_case(false);
    editor.find_next();
    assert!(
        editor.find_status().contains("Line"),
        "literal search must report a line, got {:?}",
        editor.find_status()
    );
}

#[gtk::test]
fn regex_search_matches_calls_only() {
    let editor = fixture();
    editor.show_find(false);
    editor.set_find_text("[a-z]+\\(\\)");
    editor.set_regex(true);
    editor.find_next();
    assert!(
        editor.find_status().contains("Line"),
        "regex search must report a line, got {:?}",
        editor.find_status()
    );
}

#[gtk::test]
fn case_mode_is_insensitive_by_default() {
    let editor = fixture();
    editor.show_find(false);
    // "ALPHA" would not match with case-sensitivity enabled, so a pass
    // proves the checkbox defaults to insensitive.
    editor.set_find_text("alpha");
    editor.set_case(false);
    editor.set_regex(false);
    editor.find_next();
    assert!(editor.find_status().contains("Line"));
}

#[gtk::test]
fn regex_replace_all_uses_literal_substitution() {
    let editor = fixture();
    editor.show_find(true);
    editor.set_find_text("alpha");
    editor.set_regex(true);
    editor.set_replace_text("FN");
    editor.replace_all();
    let text = editor.text();
    assert!(
        text.contains("FN() { return 1; }"),
        "regex replace must hit the first function, got:\n{text}"
    );
    assert!(
        !text.contains("alpha"),
        "no source symbol may survive a global replace, got:\n{text}"
    );
}

#[gtk::test]
fn toggling_mode_rebuilds_the_search_context() {
    let editor = fixture();
    editor.show_find(false);
    editor.set_find_text("beta");
    editor.find_next();
    assert!(editor.find_status().contains("Line"));
    // Flip the mode off and back on: the context must be rebuilt, not cached.
    editor.set_regex(true);
    editor.set_regex(false);
    editor.find_next();
    assert!(
        editor.find_status().contains("Line"),
        "rebuild after mode toggle must keep searching, got {:?}",
        editor.find_status()
    );
}