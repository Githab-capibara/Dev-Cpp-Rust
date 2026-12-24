//! Project Options dialog (Dev-C++ `ProjectOptionsFrm`).
//!
//! The original has eight tabs. This dialog carries General, Files,
//! Compiler, Output, Makefile and Version; the Windows-only directory
//! split (FilesDir/OutputDir/CompOpts) lives on the pages that already
//! cover the same data on Linux, so everything round-trips through the
//! `.dev` file.
//!
//! Run: `show_project_options(&ui, &state)` from Project → Project Options.
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use devcpp_core::project::{ProjectOptions, ProjectType, Unit, VersionInfo};

use crate::app::{AppState, Ui};
use crate::panels::{show_error, show_info};

/// Edits the open project's options; `None` when no project is loaded.
pub fn show_project_options(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    if state.borrow().project.is_none() {
        show_info(&ui.window, "No project", "Open a project first.");
        return;
    }
    let options = state
        .borrow()
        .project
        .as_ref()
        .map(|p| p.options.clone())
        .unwrap_or_default();
    let units = state
        .borrow()
        .project
        .as_ref()
        .map(|p| p.units.clone())
        .unwrap_or_default();
    let dialog = gtk::Window::builder()
        .title("Project options")
        .transient_for(&ui.window)
        .modal(true)
        .default_width(540)
        .default_height(560)
        .build();
    crate::panels::esc_close(&dialog);
    let pages = build_pages(&options, &units);
    // Dev hook (ADR-19): starting tab for live verification.
    if let Ok(tab) = std::env::var("DEVCP_TAB") {
        if let Ok(index) = tab.parse::<u32>() {
            pages.notebook.set_current_page(Some(index));
        }
    }
    let notebook = &pages.notebook;

    let apply = gtk::Button::with_label("Apply");
    let cancel = gtk::Button::with_label("Cancel");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(8)
        .margin_end(8)
        .build();
    buttons.append(&cancel);
    buttons.append(&apply);

    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    root.append(notebook);
    root.append(&buttons);
    dialog.set_child(Some(&root));

    let state_apply = state.clone();
    let ui_apply = ui.clone();
    let dialog_apply = dialog.clone();
    let pages_apply = pages.clone();
    apply.connect_clicked(move |_| {
        let fresh = pages_apply.collect();
        let mut app_state = state_apply.borrow_mut();
        if let Some(project) = app_state.project.as_mut() {
            project.options = fresh;
            pages_apply.apply_units(&mut project.units);
            drop(app_state);
            // The original writes the .dev file on OK; a failed save is
            // reported rather than silently dropping the edits.
            if let Some(project) = state_apply.borrow().project.clone() {
                if let Err(e) = project.save() {
                    show_error(&ui_apply.window, "Cannot save project", &e.to_string());
                }
            }
        }
        dialog_apply.close();
    });

    let dialog_cancel = dialog.clone();
    cancel.connect_clicked(move |_| dialog_cancel.close());

    dialog.present();
}

/// The dialog's pages: the notebook plus a way to read the widgets back.
///
/// Cloned into the Apply closure, so it is cheap to clone (Rc'd widgets).
#[derive(Clone)]
struct Pages {
    notebook: gtk::Notebook,
    /// Options that the dialog does not edit. They are copied back verbatim
    /// so Apply cannot erase compiler switches, folders or version data.
    preserved: ProjectOptions,
    gui: gtk::CheckButton,
    static_lib: gtk::CheckButton,
    dynamic_lib: gtk::CheckButton,
    compiler_c: gtk::Entry,
    compiler_cpp: gtk::Entry,
    linker: gtk::Entry,
    obj_files: gtk::Entry,
    libs: gtk::Entry,
    includes: gtk::Entry,
    use_gpp: gtk::CheckButton,
    exe_output: gtk::Entry,
    object_output: gtk::Entry,
    log_output: gtk::Entry,
    log_output_enabled: gtk::CheckButton,
    override_output: gtk::CheckButton,
    override_output_name: gtk::Entry,
    host_application: gtk::Entry,
    make_includes: gtk::Entry,
    cmd_line_args: gtk::Entry,
    /// One row per project unit: name plus its Compile/Link toggles.
    unit_rows: Vec<(String, gtk::CheckButton, gtk::CheckButton)>,
    ver_major: gtk::SpinButton,
    ver_minor: gtk::SpinButton,
    ver_release: gtk::SpinButton,
    ver_build: gtk::SpinButton,
    ver_language: gtk::SpinButton,
    ver_charset: gtk::SpinButton,
    ver_company: gtk::Entry,
    ver_file_version: gtk::Entry,
    ver_file_description: gtk::Entry,
    ver_internal_name: gtk::Entry,
    ver_legal_copyright: gtk::Entry,
    ver_legal_trademarks: gtk::Entry,
    ver_original_filename: gtk::Entry,
    ver_product_name: gtk::Entry,
    ver_product_version: gtk::Entry,
    ver_auto_inc: gtk::CheckButton,
    ver_sync: gtk::CheckButton,
}

impl Pages {
    /// Writes the Compile/Link toggles back onto the project units.
    fn apply_units(&self, units: &mut [Unit]) {
        for (name, compile, link) in &self.unit_rows {
            if let Some(unit) = units.iter_mut().find(|u| &u.file_name == name) {
                unit.compile = compile.is_active();
                unit.link = link.is_active();
            }
        }
    }

    /// The Version tab read back into a `VersionInfo`.
    fn collect_version(&self) -> VersionInfo {
        VersionInfo {
            major: self.ver_major.value() as u32,
            minor: self.ver_minor.value() as u32,
            release: self.ver_release.value() as u32,
            build: self.ver_build.value() as u32,
            language_id: self.ver_language.value() as u32,
            charset_id: self.ver_charset.value() as u32,
            company_name: self.ver_company.text().to_string(),
            file_version: self.ver_file_version.text().to_string(),
            file_description: self.ver_file_description.text().to_string(),
            internal_name: self.ver_internal_name.text().to_string(),
            legal_copyright: self.ver_legal_copyright.text().to_string(),
            legal_trademarks: self.ver_legal_trademarks.text().to_string(),
            original_filename: self.ver_original_filename.text().to_string(),
            product_name: self.ver_product_name.text().to_string(),
            product_version: self.ver_product_version.text().to_string(),
            auto_inc_build_nr: self.ver_auto_inc.is_active(),
            sync_product: self.ver_sync.is_active(),
        }
    }
    /// Reads the widgets into a new `ProjectOptions`.
    fn collect(&self) -> ProjectOptions {
        let project_type = project_type_of(
            self.gui.is_active(),
            self.static_lib.is_active(),
            self.dynamic_lib.is_active(),
        );
        ProjectOptions {
            project_type,
            compiler_cmd: self.compiler_c.text().to_string(),
            cpp_compiler_cmd: self.compiler_cpp.text().to_string(),
            linker_cmd: self.linker.text().to_string(),
            obj_files: self.obj_files.text().to_string(),
            libs: self.libs.text().to_string(),
            includes: self.includes.text().to_string(),
            make_includes: self.make_includes.text().to_string(),
            use_gpp: self.use_gpp.is_active(),
            exe_output: self.exe_output.text().to_string(),
            object_output: self.object_output.text().to_string(),
            log_output: self.log_output.text().to_string(),
            log_output_enabled: self.log_output_enabled.is_active(),
            override_output: self.override_output.is_active(),
            override_output_name: self.override_output_name.text().to_string(),
            host_application: self.host_application.text().to_string(),
            cmd_line_args: self.cmd_line_args.text().to_string(),
            private_resource: self.preserved.private_resource.clone(),
            resource_includes: self.preserved.resource_includes.clone(),
            use_custom_makefile: self.preserved.use_custom_makefile,
            custom_makefile: self.preserved.custom_makefile.clone(),
            folders: self.preserved.folders.clone(),
            include_version_info: self.preserved.include_version_info,
            support_xp_themes: self.preserved.support_xp_themes,
            compiler_set: self.preserved.compiler_set,
            compiler_options: self.preserved.compiler_options.clone(),
            version_info: self.collect_version(),
        }
    }
}

/// The project kind the radio group stands for.
///
/// Console is the fallback: a radio group always has one button active, and
/// Console is the kind every other state reports when no library button is
/// pressed.
fn project_type_of(gui: bool, static_lib: bool, dynamic_lib: bool) -> ProjectType {
    if gui {
        ProjectType::Gui
    } else if static_lib {
        ProjectType::StaticLibrary
    } else if dynamic_lib {
        ProjectType::DynamicLibrary
    } else {
        ProjectType::Console
    }
}

/// Builds every page and keeps a handle on the widgets that are read back.
fn build_pages(options: &ProjectOptions, units: &[Unit]) -> Pages {
    let notebook = gtk::Notebook::builder()
        .tab_pos(gtk::PositionType::Top)
        .build();

    // --- General -----------------------------------------------------------
    let general = grid();
    // GTK4 has no RadioButton widget. A group of CheckButtons with a shared
    // group leader provides the same mutually-exclusive behaviour; the
    // leader acts as the Console option.
    let console = gtk::CheckButton::with_label("Console");
    let gui = gtk::CheckButton::with_label("GUI");
    let static_lib = gtk::CheckButton::with_label("Static library");
    let dynamic_lib = gtk::CheckButton::with_label("Dynamic library");
    gui.set_group(Some(&console));
    static_lib.set_group(Some(&console));
    dynamic_lib.set_group(Some(&console));
    match options.project_type {
        ProjectType::Console => console.set_active(true),
        ProjectType::Gui => gui.set_active(true),
        ProjectType::StaticLibrary => static_lib.set_active(true),
        ProjectType::DynamicLibrary => dynamic_lib.set_active(true),
    }
    let types = hbox(&[&console, &gui, &static_lib, &dynamic_lib]);
    attach_label(&general, "Project type", &types, 0);

    let override_output = gtk::CheckButton::with_label("Override output name");
    override_output.set_active(options.override_output);
    let override_output_name = entry(&options.override_output_name);
    let override_box = hbox_pair(&override_output, &override_output_name);
    attach_label(&general, "Output", &override_box, 2);

    let host_application = entry(&options.host_application);
    attach_label(&general, "Host application", &host_application, 3);

    notebook.append_page(&general, Some(&gtk::Label::new(Some("General"))));

    // --- Files ---------------------------------------------------------------
    let (files, unit_rows) = build_files_page(units);
    notebook.append_page(&files, Some(&gtk::Label::new(Some("Files"))));

    // --- Compiler ----------------------------------------------------------
    let compiler = grid();
    let compiler_c = entry(&options.compiler_cmd);
    attach_label(&compiler, "C compiler", &compiler_c, 0);
    let compiler_cpp = entry(&options.cpp_compiler_cmd);
    attach_label(&compiler, "C++ compiler", &compiler_cpp, 1);
    let linker = entry(&options.linker_cmd);
    attach_label(&compiler, "Linker", &linker, 2);
    let use_gpp = gtk::CheckButton::with_label("Compile units as C++ by default");
    use_gpp.set_active(options.use_gpp);
    attach_label(&compiler, "Default language", &use_gpp, 3);
    let includes = entry(&options.includes);
    attach_label(&compiler, "Include dirs", &includes, 4);
    let libs = entry(&options.libs);
    attach_label(&compiler, "Libraries", &libs, 5);
    let obj_files = entry(&options.obj_files);
    attach_label(&compiler, "Extra objects", &obj_files, 6);
    notebook.append_page(&compiler, Some(&gtk::Label::new(Some("Compiler"))));

    // --- Directories and output --------------------------------------------
    let dirs = grid();
    let exe_output = entry(&options.exe_output);
    attach_label(&dirs, "Executable output dir", &exe_output, 0);
    let object_output = entry(&options.object_output);
    attach_label(&dirs, "Object output dir", &object_output, 1);
    let log_output = entry(&options.log_output);
    let log_output_enabled = gtk::CheckButton::new();
    log_output_enabled.set_active(options.log_output_enabled);
    let log_box = hbox_pair(&log_output_enabled, &log_output);
    attach_label(&dirs, "Build log file", &log_box, 2);
    notebook.append_page(&dirs, Some(&gtk::Label::new(Some("Output"))));

    // --- Makefile ----------------------------------------------------------
    let makefile = grid();
    let make_includes = entry(&options.make_includes);
    attach_label(&makefile, "Makefile includes", &make_includes, 0);
    let cmd_line_args = entry(&options.cmd_line_args);
    attach_label(&makefile, "Command-line parameters", &cmd_line_args, 1);
    notebook.append_page(&makefile, Some(&gtk::Label::new(Some("Makefile"))));

    // --- Version -------------------------------------------------------------
    let version = build_version_page(&options.version_info);
    notebook.append_page(&version.grid, Some(&gtk::Label::new(Some("Version"))));

    Pages {
        notebook,
        preserved: options.clone(),
        gui,
        static_lib,
        dynamic_lib,
        compiler_c,
        compiler_cpp,
        linker,
        obj_files,
        libs,
        includes,
        use_gpp,
        exe_output,
        object_output,
        log_output,
        log_output_enabled,
        override_output,
        override_output_name,
        host_application,
        make_includes,
        cmd_line_args,
        unit_rows,
        ver_major: version.ver_major,
        ver_minor: version.ver_minor,
        ver_release: version.ver_release,
        ver_build: version.ver_build,
        ver_language: version.ver_language,
        ver_charset: version.ver_charset,
        ver_company: version.ver_company,
        ver_file_version: version.ver_file_version,
        ver_file_description: version.ver_file_description,
        ver_internal_name: version.ver_internal_name,
        ver_legal_copyright: version.ver_legal_copyright,
        ver_legal_trademarks: version.ver_legal_trademarks,
        ver_original_filename: version.ver_original_filename,
        ver_product_name: version.ver_product_name,
        ver_product_version: version.ver_product_version,
        ver_auto_inc: version.ver_auto_inc,
        ver_sync: version.ver_sync,
    }
}

/// The Files page: one row per unit with its Compile and Link toggles.
///
/// The original lists the units with per-unit compile/link checkboxes;
/// an empty project shows a placeholder instead of a bare list.
fn build_files_page(
    units: &[Unit],
) -> (
    gtk::ScrolledWindow,
    Vec<(String, gtk::CheckButton, gtk::CheckButton)>,
) {
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(10)
        .margin_end(10)
        .build();
    let mut rows = Vec::new();
    if units.is_empty() {
        let empty = gtk::Label::new(Some("No units in the project."));
        empty.set_xalign(0.0);
        column.append(&empty);
    }
    for unit in units {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let name = gtk::Label::new(Some(&unit.file_name));
        name.set_xalign(0.0);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name.set_hexpand(true);
        row.append(&name);
        let compile = gtk::CheckButton::with_label("Compile");
        compile.set_active(unit.compile);
        row.append(&compile);
        let link = gtk::CheckButton::with_label("Link");
        link.set_active(unit.link);
        row.append(&link);
        column.append(&row);
        rows.push((unit.file_name.clone(), compile, link));
    }
    (
        gtk::ScrolledWindow::builder()
            .hexpand(true)
            .vexpand(true)
            .child(&column)
            .build(),
        rows,
    )
}

/// The Version tab: the `VersionInfoFrm` fields of the original.
struct VersionWidgets {
    grid: gtk::Grid,
    ver_major: gtk::SpinButton,
    ver_minor: gtk::SpinButton,
    ver_release: gtk::SpinButton,
    ver_build: gtk::SpinButton,
    ver_language: gtk::SpinButton,
    ver_charset: gtk::SpinButton,
    ver_company: gtk::Entry,
    ver_file_version: gtk::Entry,
    ver_file_description: gtk::Entry,
    ver_internal_name: gtk::Entry,
    ver_legal_copyright: gtk::Entry,
    ver_legal_trademarks: gtk::Entry,
    ver_original_filename: gtk::Entry,
    ver_product_name: gtk::Entry,
    ver_product_version: gtk::Entry,
    ver_auto_inc: gtk::CheckButton,
    ver_sync: gtk::CheckButton,
}

/// A spin button for one numeric version field.
fn spin(value: u32) -> gtk::SpinButton {
    let spin = gtk::SpinButton::with_range(0.0, 65535.0, 1.0);
    spin.set_value(f64::from(value));
    spin
}

fn build_version_page(info: &VersionInfo) -> VersionWidgets {
    let grid = grid();
    let ver_major = spin(info.major);
    let ver_minor = spin(info.minor);
    let ver_release = spin(info.release);
    let ver_build = spin(info.build);
    let numbers = hbox_spins(&[&ver_major, &ver_minor, &ver_release, &ver_build]);
    attach_label(&grid, "Version (major.minor.release.build)", &numbers, 0);
    let ver_language = spin(info.language_id);
    attach_label(&grid, "Language ID", &ver_language, 1);
    let ver_charset = spin(info.charset_id);
    attach_label(&grid, "Character set ID", &ver_charset, 2);
    let ver_company = entry(&info.company_name);
    attach_label(&grid, "Company name", &ver_company, 3);
    let ver_file_version = entry(&info.file_version);
    attach_label(&grid, "File version", &ver_file_version, 4);
    let ver_file_description = entry(&info.file_description);
    attach_label(&grid, "File description", &ver_file_description, 5);
    let ver_internal_name = entry(&info.internal_name);
    attach_label(&grid, "Internal name", &ver_internal_name, 6);
    let ver_legal_copyright = entry(&info.legal_copyright);
    attach_label(&grid, "Legal copyright", &ver_legal_copyright, 7);
    let ver_legal_trademarks = entry(&info.legal_trademarks);
    attach_label(&grid, "Legal trademarks", &ver_legal_trademarks, 8);
    let ver_original_filename = entry(&info.original_filename);
    attach_label(&grid, "Original filename", &ver_original_filename, 9);
    let ver_product_name = entry(&info.product_name);
    attach_label(&grid, "Product name", &ver_product_name, 10);
    let ver_product_version = entry(&info.product_version);
    attach_label(&grid, "Product version", &ver_product_version, 11);
    let ver_auto_inc = gtk::CheckButton::with_label("Increment build number automatically");
    ver_auto_inc.set_active(info.auto_inc_build_nr);
    attach_label(&grid, "", &ver_auto_inc, 12);
    let ver_sync = gtk::CheckButton::with_label("Keep product and file version in sync");
    ver_sync.set_active(info.sync_product);
    attach_label(&grid, "", &ver_sync, 13);
    VersionWidgets {
        grid,
        ver_major,
        ver_minor,
        ver_release,
        ver_build,
        ver_language,
        ver_charset,
        ver_company,
        ver_file_version,
        ver_file_description,
        ver_internal_name,
        ver_legal_copyright,
        ver_legal_trademarks,
        ver_original_filename,
        ver_product_name,
        ver_product_version,
        ver_auto_inc,
        ver_sync,
    }
}

/// Several spin buttons laid out horizontally.
fn hbox_spins(widgets: &[&gtk::SpinButton]) -> gtk::Box {
    let box_ = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    for w in widgets {
        box_.append(*w);
    }
    box_
}

/// A labelled grid with the standard dialog margins.
fn grid() -> gtk::Grid {
    gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(10)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(10)
        .margin_end(10)
        .build()
}

/// A label and a widget on one grid row.
fn attach_label(grid: &gtk::Grid, label: &str, widget: &impl gtk::prelude::WidgetExt, row: i32) {
    let text = gtk::Label::new(Some(label));
    text.set_xalign(0.0);
    grid.attach(&text, 0, row, 1, 1);
    grid.attach(widget, 1, row, 1, 1);
}

/// Several widgets laid out horizontally.
fn hbox(widgets: &[&gtk::CheckButton]) -> gtk::Box {
    let box_ = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();
    for w in widgets {
        box_.append(*w);
    }
    box_
}

/// A checkbox next to a text field.
fn hbox_pair(toggle: &gtk::CheckButton, entry: &gtk::Entry) -> gtk::Box {
    let box_ = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(6)
        .build();
    box_.append(toggle);
    box_.append(entry);
    box_
}

/// An entry pre-filled with `text` that grows with its row.
fn entry(text: &str) -> gtk::Entry {
    gtk::Entry::builder()
        .text(text)
        .hexpand(true)
        .activates_default(true)
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use devcpp_core::project::VersionInfo;

    #[gtk::test]
    fn files_page_toggles_write_back_to_units() {
        let unit = Unit {
            file_name: "main.cpp".to_string(),
            compile: true,
            link: true,
            ..Unit::default()
        };
        let pages = build_pages(&ProjectOptions::default(), std::slice::from_ref(&unit));
        assert_eq!(pages.unit_rows.len(), 1);
        // Uncheck Compile on the row, then write the toggles back.
        pages.unit_rows[0].1.set_active(false);
        let mut units = vec![unit];
        pages.apply_units(&mut units);
        assert!(!units[0].compile);
        assert!(units[0].link);
    }

    #[gtk::test]
    fn collect_preserves_options_not_rendered_by_the_dialog() {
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

        let pages = build_pages(&options, &[]);
        let collected = pages.collect();

        assert_eq!(collected.private_resource, options.private_resource);
        assert_eq!(collected.resource_includes, options.resource_includes);
        assert_eq!(collected.use_custom_makefile, options.use_custom_makefile);
        assert_eq!(collected.custom_makefile, options.custom_makefile);
        assert_eq!(collected.folders, options.folders);
        assert_eq!(collected.include_version_info, options.include_version_info);
        assert_eq!(collected.support_xp_themes, options.support_xp_themes);
        assert_eq!(collected.compiler_set, options.compiler_set);
        assert_eq!(collected.compiler_options, options.compiler_options);
        assert_eq!(collected.version_info, options.version_info);
    }
}
