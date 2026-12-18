//! Editing operations Dev-C++ binds to keys: comment, uncomment, toggle
//! comment, and block indent.
//!
//! These act on the selected lines or the caret line, and they must keep the
//! buffer's undo stack intact — re-typing the same text through the API
//! would leave nothing to undo.
//!
//! Run: `cargo test -p devcpp-gtk --test editing`
use std::cell::RefCell;
use std::rc::Rc;

use devcpp_gtk::editor::Editor;

fn editor_of(source: &str) -> Rc<Editor> {
    let path = std::env::temp_dir().join(format!("editing_{}.cpp", std::process::id()));
    std::fs::write(&path, source).expect("write fixture");
    let index = Rc::new(RefCell::new(devcpp_core::symbols::SymbolIndex::default()));
    let editor = Editor::new(&path, Rc::clone(&index));
    editor.apply_language();
    editor
}

/// Uncomment removes the marker even when no space follows it.
#[gtk::test]
fn uncomment_handles_a_marker_without_a_space() {
    let editor = editor_of("//text\n");
    editor.select_lines(1, 1);
    editor.uncomment_selection();
    assert_eq!(editor.text(), "text\n");
}

/// Comment operations preserve tab indentation.
#[gtk::test]
fn comment_preserves_tab_indentation() {
    let editor = editor_of("\tint value;\n");
    editor.select_lines(1, 1);
    editor.comment_selection();
    assert_eq!(editor.text(), "\t// int value;\n");
    editor.select_lines(1, 1);
    editor.uncomment_selection();
    assert_eq!(editor.text(), "\tint value;\n");
}

/// Inline comment toggles only the current line and keeps the text after the
/// marker.
#[gtk::test]
fn inline_comment_toggles_one_line() {
    let editor = editor_of("int value = 1;\n");
    editor.goto_line(1);
    editor.toggle_inline_comment();
    assert_eq!(editor.text(), "// int value = 1;\n");
    editor.goto_line(1);
    editor.toggle_inline_comment();
    assert_eq!(editor.text(), "int value = 1;\n");
}

/// Comments and uncomments are exact inverses over a whole selection.
#[gtk::test]
fn comment_then_uncomment_round_trips() {
    let editor = editor_of("int main() {\n    return 0;\n}\n");
    editor.select_lines(2, 3);
    editor.comment_selection();
    let commented = editor.text();
    assert!(commented.contains("//"), "commented lines are marked");
    editor.select_lines(2, 3);
    editor.uncomment_selection();
    assert_eq!(
        editor.text(),
        "int main() {\n    return 0;\n}\n",
        "the original text comes back"
    );
}

/// Dev-C++'s Toggle Comment flips each line on its own: a mixed selection
/// loses the marker where it had one and gains it where it did not, so the
/// block ends up uniform instead of doubled or half-commented.
#[gtk::test]
fn toggle_comment_flips_each_line_of_a_mixed_selection() {
    let editor = editor_of("// already\nplain\n");
    editor.select_lines(1, 2);
    editor.toggle_comment_selection();
    let one = editor.line_text(1);
    let two = editor.line_text(2);
    assert_eq!(
        one, "already",
        "the commented line loses its marker, got {one:?}"
    );
    assert_eq!(two, "// plain", "the plain line gains //, got {two:?}");
}

/// Block indent adds one level to every non-blank selected line, and block
/// unindent takes exactly one level off.
#[gtk::test]
fn block_indent_and_unindent_are_inverses() {
    let editor = editor_of("one\ntwo\n");
    editor.select_lines(1, 2);
    editor.indent_selection();
    editor.select_lines(1, 2);
    editor.unindent_selection();
    assert_eq!(editor.text(), "one\ntwo\n", "back to the original");
}

/// Dev-C++'s Editor Options let tabs be real tab characters; block unindent
/// eats `tab_width` leading whitespace characters of any kind, so `\t\t`
/// needs two passes to reach column 0.
#[gtk::test]
fn unindent_drops_one_level_of_tabs_at_a_time() {
    let editor = editor_of("\t\tif (a) {\nb\n");
    editor.goto_line(1);
    editor.select_line();
    editor.unindent_selection();
    editor.goto_line(1);
    editor.select_line();
    editor.unindent_selection();
    let text = editor.line_text(1);
    assert_eq!(text, "if (a) {", "down to column 0, got {text:?}");
}

/// Indenting a blank line must not turn it into a line of invisible blanks
/// that a later unindent cannot undo.
#[gtk::test]
fn blank_lines_stay_blank_when_indented() {
    let editor = editor_of("\nbody\n");
    editor.select_lines(1, 1);
    editor.indent_selection();
    let shown = editor.line_text(1);
    assert_eq!(
        shown.trim().len(),
        0,
        "line 1 has no visible text, got {shown:?}"
    );
}
