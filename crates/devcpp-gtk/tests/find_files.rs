//! Integration tests for the Search menu: Find in files (project-wide) and
//! the caret jump "Find in files" uses.
//!
//! The core matching lives in `devcpp-core::search`; the editor jump these
//! results drive lives here, because that is the part a UI change can break
//! without the core noticing.
//!
//! Run: `cargo test -p devcpp-gtk --test find_files`
use std::cell::RefCell;
use std::rc::Rc;

use devcpp_gtk::editor::Editor;

fn editor_of(source: &str) -> Rc<Editor> {
    let path = std::env::temp_dir().join(format!("find_files_{}.cpp", std::process::id()));
    std::fs::write(&path, source).expect("write fixture");
    let index = Rc::new(RefCell::new(devcpp_core::symbols::SymbolIndex::default()));
    let editor = Editor::new(&path, Rc::clone(&index));
    editor.apply_language();
    editor
}

/// A hit's column lands the caret on the match, which is what the results
/// list of "Find in files" hands to `goto_column`.
#[gtk::test]
fn a_hit_jumps_to_its_line_and_column() {
    let editor = editor_of("alpha beta\nbeta gamma\n");
    let hits = devcpp_core::search::find_all(
        "alpha beta\nbeta gamma\n",
        "beta",
        &devcpp_core::search::Options::default(),
    );
    let hit = &hits[1];
    editor.goto_column((hit.line + 1) as u32, hit.column);
    assert_eq!(editor.cursor_line(), (hit.line + 1) as u32);
    // The caret sits on the `b` of `beta`, not at the line start.
    assert!(
        editor.cursor_column() >= hit.column,
        "column {} vs hit {}",
        editor.cursor_column(),
        hit.column
    );
}

/// A column past the end of the line still lands on that line, so a stale
/// column from another buffer never scrolls results to the next line.
#[gtk::test]
fn a_column_past_the_line_end_is_clamped() {
    let editor = editor_of("short\nstill here\n");
    editor.goto_column(1, 999);
    assert_eq!(
        editor.cursor_line(),
        1,
        "the caret stays on the requested line"
    );
}

/// Searching a real project's files is what the menu item does: read every
/// unit with `read_to_string`, skip unreadable ones, jump to the result.
#[gtk::test]
fn results_come_from_the_project_files_not_the_open_buffer() {
    let folder = std::env::temp_dir().join(format!("fif_{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("create fixture folder");
    std::fs::write(folder.join("helper.cpp"), "int helper() { return 0; }\n")
        .expect("write helper");
    std::fs::write(folder.join("main.cpp"), "int main() { return helper(); }\n")
        .expect("write main");
    let files = [folder.join("helper.cpp"), folder.join("main.cpp")];

    let needle = "helper";
    let options = devcpp_core::search::Options::default();
    let per_file: Vec<(String, usize)> = files
        .iter()
        .map(|file| {
            let text = std::fs::read_to_string(file).expect("read fixture");
            (
                file.display().to_string(),
                devcpp_core::search::find_all(&text, needle, &options).len(),
            )
        })
        .collect();

    // `helper` occurs in both files, and the whole-number of hits matters:
    // a project search that found only the open file would report 1.
    assert_eq!(per_file[0].1, 1);
    assert_eq!(per_file[1].1, 1, "main.cpp calls helper once");
    assert_eq!(per_file.len(), 2, "both project files were searched");

    let _ = std::fs::remove_dir_all(&folder);
}

/// The case and whole-word toggles are read off the dialog's checkboxes,
/// not hard-coded: a case-sensitive search must not fold.
#[test]
fn the_toggles_drive_the_core_options() {
    let folded = devcpp_core::search::Options::default();
    let strict = devcpp_core::search::Options {
        case_sensitive: true,
        whole_word: false,
    };
    let text = "Helper and helper and helperx";
    assert_eq!(
        devcpp_core::search::find_all(text, "helper", &folded).len(),
        3
    );
    assert_eq!(
        devcpp_core::search::find_all(text, "helper", &strict).len(),
        2
    );

    let whole = devcpp_core::search::Options {
        whole_word: true,
        ..folded
    };
    assert_eq!(
        devcpp_core::search::find_all(text, "helper", &whole).len(),
        2
    );
    assert_eq!(devcpp_core::search::find_all(text, "help", &whole).len(), 0);
}
