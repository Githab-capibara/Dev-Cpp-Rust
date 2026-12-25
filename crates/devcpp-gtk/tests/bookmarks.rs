//! Bookmarks: the gutter marks, the toggle, and the "next" order.
//!
//! Dev-C++ binds F2 to "Toggle Bookmark", Shift+F2 to "Goto next bookmark",
//! and paints a marker in the left gutter. The mark lives in the buffer as a
//! source mark of `BOOKMARK_CATEGORY`, so undo, reload and the gutter render
//! all agree without the editor keeping a second copy of the truth.
//!
//! Run: `cargo test -p devcpp-gtk --test bookmarks`
use std::cell::RefCell;
use std::rc::Rc;

use devcpp_gtk::editor::Editor;

fn editor_of(source: &str) -> Rc<Editor> {
    let path = std::env::temp_dir().join(format!("bookmarks_{}.cpp", std::process::id()));
    std::fs::write(&path, source).expect("write fixture");
    let index = Rc::new(RefCell::new(devcpp_core::symbols::SymbolIndex::default()));
    let editor = Editor::new(&path, Rc::clone(&index));
    editor.apply_language();
    editor
}

#[gtk::test]
fn toggling_adds_one_mark_and_one_list_entry() {
    let editor = editor_of("alpha\nbeta\n");
    editor.toggle_bookmark(2);
    assert_eq!(editor.bookmarks(), vec![2]);
    editor.toggle_bookmark(1);
    assert_eq!(editor.bookmarks(), vec![1, 2], "the list stays sorted");
}

#[gtk::test]
fn the_same_line_toggles_off() {
    let editor = editor_of("alpha\nbeta\n");
    editor.toggle_bookmark(2);
    editor.toggle_bookmark(2);
    assert!(
        editor.bookmarks().is_empty(),
        "a second toggle on the same line removes the mark"
    );
}

#[gtk::test]
fn marks_live_in_the_buffer_so_they_reload_with_the_text() {
    let editor = editor_of("alpha\nbeta\n");
    editor.toggle_bookmark(2);
    assert!(
        editor.bookmark_mark(2).is_some(),
        "the mark lives in the buffer, so the gutter renders it"
    );
    assert_eq!(editor.bookmark_mark(1), None, "no mark on a free line");
}

#[gtk::test]
fn next_bookmark_jumps_forward_and_wraps_like_devcpp() {
    let editor = editor_of("a\nb\nc\nd\ne\n");
    editor.toggle_bookmark(2);
    editor.toggle_bookmark(4);
    editor.goto_line(1);
    assert_eq!(editor.next_bookmark(), Some(2));
    editor.goto_line(3);
    assert_eq!(editor.next_bookmark(), Some(4));
    // Past the last mark, Dev-C++'s "next" wraps to the first: staying put
    // would read as "no bookmark" for every later line.
    editor.goto_line(5);
    assert_eq!(editor.next_bookmark(), Some(2));
}

#[gtk::test]
fn a_file_without_bookmarks_has_nothing_to_goto() {
    let editor = editor_of("a\nb\n");
    assert_eq!(editor.next_bookmark(), None);
}

#[gtk::test]
fn a_bookmark_on_the_last_line_is_kept() {
    let editor = editor_of("a\nb\nc");
    editor.toggle_bookmark(3);
    assert!(editor.bookmarks().contains(&3));
    assert!(editor.bookmark_mark(3).is_some());
}

#[gtk::test]
fn toggling_on_a_line_past_the_end_is_harmless() {
    let editor = editor_of("a\nb\n");
    // Dev-C++ moves the caret anywhere; a line number with no text must not
    // panic and must not book an invisible jump target.
    editor.toggle_bookmark(999);
    assert!(
        editor.bookmarks().is_empty(),
        "no listener without a gutter mark to jump to"
    );
}

#[gtk::test]
fn goto_bookmark_lands_where_the_list_says() {
    let editor = editor_of("a\nb\nc\nd\n");
    editor.toggle_bookmark(3);
    editor.goto_line(1);
    editor.goto_line(editor.next_bookmark().expect("bookmark exists"));
    assert_eq!(editor.cursor_line(), 3);
}

/// The numbered bookmarks of the report: Dev-C++ offers ten slots, each
/// holding one line, and the gutter paints the slot digit.
#[gtk::test]
fn a_numbered_slot_toggles_and_gotos() {
    let editor = editor_of("a\nb\nc\n");
    let message = editor.toggle_bookmark_slot(2, 3);
    assert!(
        message.contains('3'),
        "the message names the slot: {message}"
    );
    assert_eq!(editor.goto_bookmark_slot(3), Some(2));
    assert_eq!(
        editor.toggle_bookmark_slot(2, 3),
        "Removed bookmark 3 on line 2",
        "the same slot on the same line toggles off"
    );
    assert_eq!(editor.goto_bookmark_slot(3), None);
}

#[gtk::test]
fn the_unnumbered_toggle_takes_the_first_free_slot() {
    let editor = editor_of("a\nb\nc\n");
    editor.toggle_bookmark_slot(2, 7);
    editor.toggle_bookmark(1);
    assert_eq!(editor.goto_bookmark_slot(0), Some(1), "slot 0 was free");
    assert_eq!(editor.goto_bookmark_slot(7), Some(2), "slot 7 kept");
}

#[gtk::test]
fn a_slot_moves_to_the_new_line_and_leaves_the_old() {
    let editor = editor_of("a\nb\nc\n");
    editor.toggle_bookmark_slot(1, 5);
    editor.toggle_bookmark_slot(3, 5);
    assert_eq!(editor.goto_bookmark_slot(5), Some(3));
    assert_eq!(editor.bookmarks(), vec![3], "one line per slot");
}

#[gtk::test]
fn a_line_moved_to_another_slot_leaves_only_one() {
    let editor = editor_of("a\nb\nc\n");
    editor.toggle_bookmark_slot(2, 1);
    editor.toggle_bookmark_slot(2, 4);
    assert_eq!(editor.bookmarks(), vec![2], "the line carries one slot");
    assert_eq!(editor.goto_bookmark_slot(1), None, "the old slot is free");
    assert_eq!(editor.goto_bookmark_slot(4), Some(2));
}

#[gtk::test]
fn the_eleventh_bookmark_is_refused() {
    let editor = editor_of("a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\n");
    for (slot, line) in (0..=9).zip(1..=10) {
        editor.toggle_bookmark_slot(line, slot);
    }
    let message = editor.toggle_bookmark(11);
    assert!(
        message.contains("All 10"),
        "the eleventh says so: {message}"
    );
    assert_eq!(editor.bookmarks().len(), 10);
}

/// The find bar's incremental mode: typing the needle must move the caret to
/// the first match without pressing a button, and an empty entry must clear
/// the state so the next search starts fresh.
#[gtk::test]
fn typing_in_the_find_entry_moves_to_the_match() {
    let editor = editor_of("alpha beta\nbeta gamma\n");
    editor.show_find(false);
    editor.set_find_text("beta");
    assert_eq!(editor.cursor_line(), 1, "the first beta is selected");
    editor.set_find_text("gamma");
    assert_eq!(editor.find_status(), "Line 2", "gamma is on line 2");
    editor.set_find_text("");
    assert!(
        editor.find_status().is_empty(),
        "an empty needle reports nothing"
    );
}

/// The mouse and the keyboard reach the same path: a click on the gutter
/// is a Dev-C++ bookmark jump, and the bookmark must be gone after the
/// toggle-remove path, not just after the list forgets it.
#[gtk::test]
fn removing_a_bookmark_drops_both_mark_and_list() {
    let editor = editor_of("a\nb\n");
    editor.toggle_bookmark(2);
    assert!(editor.bookmark_mark(2).is_some());
    editor.toggle_bookmark(2);
    assert!(
        editor.bookmark_mark(2).is_none(),
        "the gutter mark goes too"
    );
    assert!(editor.bookmarks().is_empty());
}
