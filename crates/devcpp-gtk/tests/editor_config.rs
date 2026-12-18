//! Editor configuration must affect observable editor behaviour.
use std::cell::RefCell;
use std::rc::Rc;

use devcpp_core::config::EditorConfig;
use devcpp_gtk::editor::Editor;
use sourceview::prelude::ViewExt;

fn editor_of(path: &std::path::Path) -> Rc<Editor> {
    let index = Rc::new(RefCell::new(devcpp_core::symbols::SymbolIndex::default()));
    let editor = Editor::new(path, Rc::clone(&index));
    editor.apply_language();
    editor
}

#[gtk::test]
fn indentation_width_is_applied_separately_from_tab_width() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("main.cpp");
    std::fs::write(&path, "int main() {}\n").expect("write source");
    let editor = editor_of(&path);

    let config = EditorConfig {
        tab_width: 2,
        indent_width: 8,
        ..EditorConfig::default()
    };
    editor.apply_editor_config(&config);

    assert_eq!(editor.view.tab_width(), 2);
    assert_eq!(editor.view.indent_width(), 8);
}

#[gtk::test]
fn trailing_whitespace_is_trimmed_on_save_when_enabled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("main.cpp");
    std::fs::write(&path, "int x;   \n").expect("write source");
    let editor = editor_of(&path);

    let config = EditorConfig {
        trailing_ws_trim: true,
        ..EditorConfig::default()
    };
    editor.apply_editor_config(&config);
    editor.save().expect("save");

    assert_eq!(
        std::fs::read_to_string(&path).expect("read source"),
        "int x;\n"
    );
}

#[gtk::test]
fn a_backup_is_written_before_the_file_is_overwritten() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("main.cpp");
    std::fs::write(&path, "old\n").expect("write source");
    let editor = editor_of(&path);

    let config = EditorConfig {
        backup_enabled: true,
        backup_count: 1,
        ..EditorConfig::default()
    };
    editor.apply_editor_config(&config);
    editor.set_text("new\n");
    editor.save().expect("save");

    let backup = path.with_extension("cpp.bak");
    assert!(backup.exists(), "backup must exist: {}", backup.display());
    assert_eq!(
        std::fs::read_to_string(backup).expect("read backup"),
        "old\n"
    );
}

#[gtk::test]
fn default_editor_settings_match_original_devcpp() {
    let config = EditorConfig::default();
    assert_eq!(config.font_family, "Consolas");
    assert_eq!(config.font_size, 10);
    assert!(
        !config.insert_spaces,
        "the original writes real tab characters"
    );
}
