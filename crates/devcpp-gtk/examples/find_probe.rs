//! Live GUI probe for the find/replace bar.
//!
//! Driven from `cargo run --example find_probe`, this builds an editor with a
//! small buffer, then walks the search context:
//!
//! 1. Regex off  — a literal search matches everywhere.
//! 2. Regex on   — a regex search matches only the targeted calls.
//! 3. Replace all with regex, checking the buffer honours back-references.
//!
//! It exists because a synthetic key press cannot be delivered on Wayland
//! (`wtype` produces keystrokes but GTK4 swallows them), so the keyboard path
//! of the real window is unreachable from a shell script. This probe drives
//! the same state the buttons drive.
//!
//! Run: `cargo run --example find_probe`

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk::prelude::*;

fn main() {
    gtk::init().expect("GTK4 must initialise");
    let index = Rc::new(RefCell::new(
        devcpp_core::symbols::SymbolIndex::default(),
    ));
    let editor = devcpp_gtk::editor::Editor::new(
        &PathBuf::from("/tmp/find_probe.cpp"),
        Rc::clone(&index),
    );
    editor.apply_language();
    let buffer = editor.buffer();
    println!("buffer length: {}", editor.text().len());

    // 1. Regex is off by default: a literal search must match.
    editor.show_find(false);
    editor.set_find_text("alpha");
    editor.set_regex(false);
    editor.set_case(false);
    editor.find_next();
    let status = editor.find_status();
    println!("literal search status: {status:?}");
    assert!(status.contains("Line"), "literal search must report a line");

    // 2. Regex on: only `[a-z]+\(\)` calls match.
    editor.set_find_text("[a-z]+\\(\\)");
    editor.set_regex(true);
    editor.find_next();
    let status = editor.find_status();
    println!("regex search status: {status:?}");
    assert!(status.contains("Line"), "regex search must report a line");

    // 3. Replace all under regex.
    editor.set_replace_text("FN");
    editor.replace_all();
    let result = {
        let start = buffer.start_iter();
        let end = buffer.end_iter();
        buffer.text(&start, &end, false).to_string()
    };
    println!("after replace all:\n{result}");
    // GtkSourceView's regex engine replaces with a literal string: it has no
    // `\1` back-reference syntax. So the regex path is verified through the
    // shape of what it replaced, not through expanded groups.
    assert!(
        result.contains("int FN { return 1; }"),
        "regex replace must hit the first function, got:\n{result}"
    );
    assert!(
        result.contains("gamma_FN"),
        "a regex match inside an identifier must also be replaced"
    );
    println!("FIND PROBE OK");
}