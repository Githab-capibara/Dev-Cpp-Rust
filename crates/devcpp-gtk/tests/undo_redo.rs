//! Undo/redo invariants of the source editor.
//!
//! The editor uses snapshot-based undo instead of GtkSourceView's built-in
//! undo manager because formatted text must remain undoable as one operation.
use std::cell::RefCell;
use std::rc::Rc;

use devcpp_gtk::editor::Editor;

fn editor_of(source: &str) -> Rc<Editor> {
    let path = std::env::temp_dir().join(format!("undo_redo_{}.cpp", std::process::id()));
    std::fs::write(&path, source).expect("write fixture");
    let index = Rc::new(RefCell::new(devcpp_core::symbols::SymbolIndex::default()));
    let editor = Editor::new(&path, Rc::clone(&index));
    editor.apply_language();
    editor
}

#[gtk::test]
fn two_undos_step_back_through_both_edits() {
    let editor = editor_of("start\n");
    editor.set_text("one\n");
    editor.set_text("two\n");

    editor.undo();
    assert_eq!(editor.text(), "one\n");
    editor.undo();
    assert_eq!(editor.text(), "start\n");
}

#[gtk::test]
fn a_new_edit_invalidates_redo_history() {
    let editor = editor_of("start\n");
    editor.set_text("one\n");
    editor.undo();
    assert_eq!(editor.text(), "start\n");

    editor.set_text("new branch\n");
    editor.redo();
    assert_eq!(
        editor.text(),
        "new branch\n",
        "redo must not overwrite work done after undo"
    );
}

#[gtk::test]
fn undo_back_to_saved_text_clears_the_modified_flag() {
    let editor = editor_of("saved\n");
    editor.set_text("changed\n");
    assert!(*editor.modified.borrow());
    editor.undo();
    assert!(
        !*editor.modified.borrow(),
        "returning to the saved text must make the editor clean"
    );
}
