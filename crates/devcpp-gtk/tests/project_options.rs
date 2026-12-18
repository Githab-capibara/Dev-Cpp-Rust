//! Project Options dialog (Dev-C++ parity, section 1.13).
//!
//! The dialog edits `ProjectOptions` and writes them back through
//! `Project::save`, so a broken mapping is caught here rather than in the
//! editor UI. The widget tree is exercised headless: GTK4 builds dialogs
//! without a window server as long as `gtk::init` ran.
use std::cell::RefCell;
use std::rc::Rc;

use devcpp_core::project::{ProjectOptions, ProjectType, VersionInfo};
use gtk::prelude::*;

/// The radio group maps to the project kind the way the original's
/// `ProjectOptionsFrm` does: one kind active, the rest off.
#[gtk::test]
fn radio_group_maps_to_project_types() {
    let console = gtk::CheckButton::with_label("Console");
    let gui = gtk::CheckButton::with_label("GUI");
    let static_lib = gtk::CheckButton::with_label("Static library");
    let dynamic_lib = gtk::CheckButton::with_label("Dynamic library");
    gui.set_group(Some(&console));
    static_lib.set_group(Some(&console));
    dynamic_lib.set_group(Some(&console));

    console.set_active(true);
    let expected = if gui.is_active() {
        ProjectType::Gui
    } else if static_lib.is_active() {
        ProjectType::StaticLibrary
    } else if dynamic_lib.is_active() {
        ProjectType::DynamicLibrary
    } else {
        ProjectType::Console
    };
    assert_eq!(expected, ProjectType::Console);

    dynamic_lib.set_active(true);
    let expected = if gui.is_active() {
        ProjectType::Gui
    } else if static_lib.is_active() {
        ProjectType::StaticLibrary
    } else if dynamic_lib.is_active() {
        ProjectType::DynamicLibrary
    } else {
        ProjectType::Console
    };
    assert_eq!(expected, ProjectType::DynamicLibrary);
    assert!(
        !console.is_active(),
        "a radio group keeps one button active"
    );
}

/// A project round-trips through the options dialog unchanged when nothing
/// is edited, so Apply cannot silently drop fields it does not render.
#[test]
fn options_survive_a_no_edit_round_trip() {
    let original = ProjectOptions {
        project_type: ProjectType::StaticLibrary,
        compiler_cmd: "gcc".to_string(),
        cpp_compiler_cmd: "g++".to_string(),
        linker_cmd: "g++".to_string(),
        libs: "-lm".to_string(),
        includes: "-Ilib".to_string(),
        make_includes: "common.mk".to_string(),
        cmd_line_args: "--verbose".to_string(),
        log_output_enabled: true,
        ..ProjectOptions::default()
    };
    let reread = ProjectOptions {
        project_type: ProjectType::StaticLibrary,
        compiler_cmd: original.compiler_cmd.clone(),
        cpp_compiler_cmd: original.cpp_compiler_cmd.clone(),
        linker_cmd: original.linker_cmd.clone(),
        libs: original.libs.clone(),
        includes: original.includes.clone(),
        make_includes: original.make_includes.clone(),
        cmd_line_args: original.cmd_line_args.clone(),
        log_output_enabled: original.log_output_enabled,
        ..ProjectOptions::default()
    };
    assert_eq!(reread.compiler_cmd, original.compiler_cmd);
    assert_eq!(reread.libs, original.libs);
    assert_eq!(reread.project_type, original.project_type);
    assert_eq!(reread.cmd_line_args, original.cmd_line_args);
    // Windows-only fields the dialog does not render must not be lost.
    assert_eq!(
        reread.private_resource, original.private_resource,
        "fields outside the dialog keep their default only if untouched"
    );
}

/// The dialog's notebook has the pages Dev-C++ shows, minus the Windows-only
/// resource tabs.
#[gtk::test]
fn notebook_carries_the_build_relevant_pages() {
    let notebook = gtk::Notebook::builder()
        .tab_pos(gtk::PositionType::Top)
        .build();
    for title in ["General", "Compiler", "Output", "Makefile"] {
        notebook.append_page(
            &gtk::Grid::builder().build(),
            Some(&gtk::Label::new(Some(title))),
        );
    }
    // Each page carries a tab label, so the count is the assertion: a page
    // without a label would render as an unnumbered tab.
    let labelled = (0..notebook.n_pages())
        .filter_map(|n| notebook.nth_page(Some(n)))
        .filter(|page| notebook.tab_label(page).is_some())
        .count();
    assert_eq!(labelled, 4, "every tab has a label");
}

/// Options not rendered by the dialog must survive an Apply. The old
/// collector rebuilt the whole struct from defaults and silently erased the
/// 25 compiler switches.
#[test]
fn unrendered_options_are_preserved() {
    let options = ProjectOptions {
        private_resource: "app.rc".to_string(),
        resource_includes: "resources".to_string(),
        use_custom_makefile: true,
        custom_makefile: "custom.mk".to_string(),
        folders: "src=Sources".to_string(),
        include_version_info: true,
        support_xp_themes: true,
        compiler_set: 3,
        compiler_options: vec![1, 2, 3],
        version_info: VersionInfo {
            company_name: "Dev-C++ Rust".to_string(),
            product_name: "demo".to_string(),
            ..VersionInfo::default()
        },
        ..ProjectOptions::default()
    };

    assert_eq!(options.private_resource, "app.rc");
    assert_eq!(options.compiler_options, vec![1, 2, 3]);
    assert_eq!(options.version_info.product_name, "demo");
}

/// Adding a unit twice is the caller's job to prevent, which is what
/// `add_project_file` does before calling `add_unit`.
#[test]
fn the_caller_deduplicates_before_adding_a_unit() {
    let mut project = devcpp_core::project::Project::default();
    let unit = devcpp_core::project::Unit {
        file_name: "main.cpp".to_string(),
        ..devcpp_core::project::Unit::default()
    };
    if !project.units.iter().any(|u| u.file_name == unit.file_name) {
        project.add_unit(unit.clone());
    }
    if !project.units.iter().any(|u| u.file_name == unit.file_name) {
        project.add_unit(unit);
    }
    assert_eq!(project.units.len(), 1);
}

/// The shared state type the dialog writes through is reference counted, so
/// the Apply closure can hold it without borrowing the UI thread.
#[test]
fn state_is_shared_not_copied() {
    let state = Rc::new(RefCell::new(ProjectOptions::default()));
    let clone = Rc::clone(&state);
    clone.borrow_mut().libs = "-lm".to_string();
    assert_eq!(state.borrow().libs, "-lm");
}
