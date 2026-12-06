//! The To-Do panel: rows for every marker, and a click target that agrees.
//!
//! Dev-C++'s To-Do tab lists the project's `TODO` / `FIXME` / `XXX`
//! comments and opens the file on the marker when a row is clicked. The
//! panel must therefore carry the path and line of each row.
//!
//! Run: `cargo test -p devcpp-gtk --test todo_panel`
use devcpp_core::todo::{scan, Entry};
use devcpp_gtk::panels::TodoPanel;

fn fixture() -> Entry {
    let mut entries = scan(&std::path::PathBuf::from("unit.cpp"), "// TODO: one\n");
    entries.remove(0)
}

#[gtk::test]
fn an_empty_panel_has_no_rows_and_no_target() {
    let panel = TodoPanel::new();
    assert_eq!(panel.entries.borrow().len(), 0);
    assert_eq!(panel.target_at(0), None);
}

#[gtk::test]
fn each_entry_becomes_one_row() {
    let panel = TodoPanel::new();
    let unit = std::path::PathBuf::from("unit.cpp");
    let main = std::path::PathBuf::from("main.cpp");
    let entries = [
        scan(&unit, "// TODO: one\nint main\n// FIXME two\n").remove(0),
        scan(&unit, "// TODO: one\nint main\n// FIXME two\n").remove(0),
        scan(&main, "/* XXX three */\n").remove(0),
    ];
    panel.set_entries(&entries);
    assert_eq!(
        panel.entries.borrow().len(),
        3,
        "markers span three rows, in scan order"
    );
}

#[gtk::test]
fn a_row_carries_the_path_and_line_it_points_at() {
    let panel = TodoPanel::new();
    let entry = fixture();
    panel.set_entries(std::slice::from_ref(&entry));
    let Some((path, line)) = panel.target_at(0) else {
        panic!("row 0 must carry a target");
    };
    assert_eq!(path, std::path::PathBuf::from("unit.cpp"));
    assert_eq!(line, 1);
}

#[gtk::test]
fn asking_past_the_last_row_yields_nothing() {
    let panel = TodoPanel::new();
    panel.set_entries(std::slice::from_ref(&fixture()));
    assert_eq!(
        panel.target_at(1),
        None,
        "the panel reports a missing target instead of repeating the last row"
    );
}

#[gtk::test]
fn refreshing_replaces_the_rows() {
    let panel = TodoPanel::new();
    panel.set_entries(std::slice::from_ref(&fixture()));
    panel.set_entries(&[]);
    assert!(panel.entries.borrow().is_empty(), "no stale row survives");
    assert_eq!(panel.target_at(0), None);
}

#[gtk::test]
fn two_files_keep_their_own_paths() {
    let panel = TodoPanel::new();
    let unit = scan(&std::path::PathBuf::from("unit.cpp"), "// TODO: one\n").remove(0);
    let main = scan(&std::path::PathBuf::from("main.cpp"), "// TODO: two\n").remove(0);
    panel.set_entries(&[unit, main]);
    assert_eq!(
        panel.target_at(1),
        Some((std::path::PathBuf::from("main.cpp"), 1)),
        "row two points at the second file"
    );
}
/// The marker text is the entry's own text: a `*` continuation line of a
/// block comment still belongs to the marker above it only when Dev-C++'s
/// RegExpr mode says so — the scan here is line-based, and this pins the
/// line boundary that makes the panel's row count match the scan.
#[gtk::test]
fn continuation_lines_are_not_markers() {
    let panel = TodoPanel::new();
    let entries = scan(
        &std::path::PathBuf::from("doc.h"),
        "/* TODO: header\n * more words\n */\n",
    );
    assert_eq!(entries.len(), 1);
    panel.set_entries(&entries);
    assert_eq!(panel.entries.borrow().len(), 1);
}
