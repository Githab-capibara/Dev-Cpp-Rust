//! Integration tests for the Edit-menu line operations.
//!
//! These drive the same `Editor` methods the menu actions call, which is the
//! path reachable in CI: real key presses never reach the controller on
//! Wayland (see `find_replace.rs`).
//!
//! Run: `cargo test -p devcpp-gtk --test editor_lines`
use std::cell::RefCell;
use std::rc::Rc;

use devcpp_gtk::editor::Editor;

fn fixture(source: &str) -> Rc<Editor> {
    let path = std::env::temp_dir().join(format!("line_ops_{}.cpp", std::process::id()));
    std::fs::write(&path, source).expect("write fixture");
    let index = Rc::new(RefCell::new(devcpp_core::symbols::SymbolIndex::default()));
    let editor = Editor::new(&path, Rc::clone(&index));
    editor.apply_language();
    editor
}

#[gtk::test]
fn duplicate_line_appends_at_the_same_place() {
    let editor = fixture("alpha\nbeta\ngamma\n");
    editor.goto_line(2);
    editor.duplicate_line();
    assert_eq!(
        editor.text(),
        "alpha\nbeta\nbeta\ngamma\n".to_string().as_str()
    );
}

#[gtk::test]
fn delete_line_removes_it() {
    let editor = fixture("one\ntwo\nthree\n");
    editor.goto_line(2);
    editor.delete_line();
    assert_eq!(editor.text(), "one\nthree\n");
}

#[gtk::test]
fn move_line_down_swaps_neighbours() {
    let editor = fixture("first\nsecond\nthird\n");
    editor.goto_line(1);
    editor.move_line_down();
    assert_eq!(editor.text(), "second\nfirst\nthird\n");
}

#[gtk::test]
fn move_line_up_swaps_neighbours() {
    let editor = fixture("first\nsecond\nthird\n");
    editor.goto_line(2);
    editor.move_line_up();
    assert_eq!(editor.text(), "second\nfirst\nthird\n");
}

#[gtk::test]
fn comment_then_uncomment_round_trips() {
    let editor = fixture("int a;\nint b;\n");
    editor.select_all();
    editor.comment_selection();
    // The buffer changed under the selection, so re-select the first line.
    editor.select_all();
    editor.uncomment_selection();
    assert_eq!(editor.text(), "int a;\nint b;\n");
}

#[gtk::test]
fn toggle_comment_flips_state() {
    let editor = fixture("int a;\n");
    editor.select_all();
    editor.toggle_comment_selection();
    assert!(editor.text().contains("// int a;"));
    editor.select_all();
    editor.toggle_comment_selection();
    assert_eq!(editor.text().trim(), "int a;");
}

#[gtk::test]
fn indent_adds_one_tab_width_and_unindent_removes_it() {
    let editor = fixture("int a;\nint b;\n");
    editor.select_all();
    editor.indent_selection();
    assert_eq!(editor.text(), "    int a;\n    int b;\n");
    // The buffer changed under the selection, so select it again.
    editor.select_all();
    editor.unindent_selection();
    assert_eq!(editor.text(), "int a;\nint b;\n");
}

#[gtk::test]
fn duplicate_line_is_undoable() {
    let editor = fixture("solo\n");
    editor.goto_line(1);
    editor.duplicate_line();
    editor.undo();
    assert_eq!(editor.text(), "solo\n");
}
