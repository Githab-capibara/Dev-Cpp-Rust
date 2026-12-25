//! The `utf8` editor option and the status-bar encoding/EOL record: the
//! document keeps the encoding and line-ending style it was loaded with, and
//! the ANSI fallback round-trips Latin-1 bytes.
//!
//! Run: `cargo test -p devcpp-gtk --test encoding`
use std::cell::RefCell;
use std::rc::Rc;

use devcpp_gtk::editor::Editor;

fn editor_at(path: &std::path::Path) -> Rc<Editor> {
    let index = Rc::new(RefCell::new(devcpp_core::symbols::SymbolIndex::default()));
    let editor = Editor::new(path, Rc::clone(&index));
    editor.apply_language();
    editor
}

#[gtk::test]
fn load_records_crlf_and_utf8() {
    let path = std::env::temp_dir().join("encoding_eol.cpp");
    std::fs::write(&path, "int main() {\r\n    return 0;\r\n}\r\n").expect("write fixture");
    let editor = editor_at(&path);
    assert_eq!(*editor.doc_eol.borrow(), "CRLF");
    assert!(*editor.doc_utf8.borrow(), "UTF-8 is the default");
    std::fs::remove_file(&path).ok();
}

#[gtk::test]
fn load_records_lf() {
    let path = std::env::temp_dir().join("encoding_lf.cpp");
    std::fs::write(&path, "int main() {\n    return 0;\n}\n").expect("write fixture");
    let editor = editor_at(&path);
    assert_eq!(*editor.doc_eol.borrow(), "LF");
    std::fs::remove_file(&path).ok();
}

#[gtk::test]
fn ansi_mode_round_trips_latin1() {
    let path = std::env::temp_dir().join("encoding_ansi.cpp");
    // Latin-1 bytes: "café" with é = 0xE9.
    std::fs::write(&path, b"caf\xe9\n").expect("write fixture");
    let editor = editor_at(&path);
    editor.doc_utf8.replace(false);
    editor.load();
    assert_eq!(editor.text(), "café\n", "Latin-1 bytes decode as ANSI");
    editor.save().expect("save");
    assert_eq!(
        std::fs::read(&path).expect("read"),
        b"caf\xe9\n",
        "ANSI save re-encodes Latin-1"
    );
    std::fs::remove_file(&path).ok();
}

#[gtk::test]
fn ansi_mode_replaces_unmappable_chars() {
    let path = std::env::temp_dir().join("encoding_unmappable.cpp");
    std::fs::write(&path, "x\n").expect("write fixture");
    let editor = editor_at(&path);
    editor.doc_utf8.replace(false);
    editor.set_text("€\n");
    editor.save().expect("save");
    assert_eq!(std::fs::read(&path).expect("read"), b"?\n");
    std::fs::remove_file(&path).ok();
}
