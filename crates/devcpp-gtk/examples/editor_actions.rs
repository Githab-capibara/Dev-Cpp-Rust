//! Live GUI probe for the editor-context actions: format and font resize.
//!
//! The Wayland keyboard path cannot be driven from a shell script (`wtype`
//! sends keystrokes that GTK4 turns into text commits and the controller
//! never fires), so this probe invokes the same handlers the menu actions
//! invoke. Its value is that it exercises the real widgets: an ugly buffer
//! goes in, a formatted buffer comes out, and the font setting is applied to
//! the live editor CSS.
//!
//! Run: `cargo run --example editor_actions`

use std::cell::RefCell;
use std::rc::Rc;

fn main() {
    gtk::init().expect("GTK4 must initialise");
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("probe.cpp");
    // A deliberately badly formatted function, like Dev-C++'s AStyle examples.
    std::fs::write(&path, "int  main( ){int  x=1;\n\n return  x*2 ;}\n").expect("write fixture");
    let index = Rc::new(RefCell::new(devcpp_core::symbols::SymbolIndex::default()));
    let editor = devcpp_gtk::editor::Editor::new(&path, Rc::clone(&index));
    editor.apply_language();
    let ugly = editor.text();
    println!("--- before ---\n{ugly}");

    let style = devcpp_core::format::detect("clang-format")
        .or_else(|| devcpp_core::format::detect("astyle"))
        .expect("a formatter must exist on this host");
    let pretty = devcpp_core::format::format_source(&ugly, style).expect("format");
    println!("--- formatted ---\n{pretty}");
    assert!(
        pretty.contains("int x = 1;"),
        "formatting must fix the spacing, got:\n{pretty}"
    );

    // Apply to the live buffer, the way Tools > Format Source does.
    editor.set_text(&pretty);
    editor.save().expect("save");
    assert_eq!(editor.text(), pretty);

    // The EditorConfig path: every field must reach the view without a
    // CSS parse warning (a bad selector is printed to stderr by GTK).
    let cfg = devcpp_core::config::EditorConfig {
        font_size: 18,
        word_wrap: true,
        show_minimap: true,
        tab_width: 4,
        insert_spaces: true,
        ..Default::default()
    };
    editor.apply_editor_config(&cfg);
    println!("font cfg applied: 18pt, wrap, minimap, tab 4");

    std::mem::forget(dir);
    println!("EDITOR ACTIONS PROBE OK");
}
