//! Compiler Options dialog (Dev-C++ `CompOptionsFrm`, five tabs).
//!
//! The original lists 25 options split into C / C++ / Linker groups, a
//! description panel at the bottom, a Directories page (include / library /
//! resource) and a Programs page (tool paths). Each option is either a
//! checkbox (no choices) or a dropdown whose index into `choices` is what
//! `CompilerSettings=` persists, so the widget must map checkbox on/off to
//! 1/0 and dropdown to the choice index — exactly what `OptionDef::is_active`
//! and `OptionDef::switch` expect.
//!
//! Run: `show_compiler_options(&ui, &state)` from Tools → Compiler Options.
use std::cell::RefCell;
use std::rc::Rc;

use devcpp_core::compiler_options::{OptionDef, Step};

use crate::app::{AppState, Ui};
use crate::panels::{show_error, show_info};
use gtk::prelude::*;

/// One rendered option: the source row plus the widget reading it back.
struct Row {
    /// The option this row edits, kept for the id and choice list.
    def: OptionDef,
    /// Checkbox for a boolean option; `None` for a dropdown option.
    toggle: Option<gtk::CheckButton>,
    /// Dropdown for an option with choices; `None` for a checkbox option.
    combo: Option<gtk::DropDown>,
}

impl Row {
    /// The value this row currently holds, in `CompilerSettings` encoding.
    fn value(&self) -> u32 {
        if let Some(toggle) = &self.toggle {
            return u32::from(toggle.is_active());
        }
        let Some(combo) = &self.combo else {
            return 0;
        };
        // Index 0 is the blank "not selected" entry, which is also value 0.
        combo.selected()
    }

    /// Reads the row back into a value and writes it into `settings`.
    fn write(&self, index: usize, settings: &mut [u32]) {
        if index < settings.len() {
            settings[index] = self.value();
        }
    }
}

/// The tool paths edited on the Programs page, in `CompOptionsFrm` order.
/// `windres` and `dllwrap` are Windows-only resource tools and stay out; the
/// Linux toolchain has no equivalent.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ProgramKey {
    CCompiler,
    CppCompiler,
    Linker,
    Debugger,
    Make,
    Profiler,
}

/// Opens the dialog and writes the resulting settings back into the open
/// project and the global build config.
pub fn show_compiler_options(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    if state.borrow().project.is_none() {
        show_info(&ui.window, "No project", "Open a project first.");
        return;
    }
    let app = state.borrow();
    let options = app
        .project
        .as_ref()
        .map(|p| p.options.clone())
        .unwrap_or_default();
    let build = app.config.build.clone();
    drop(app);

    let dialog = gtk::Window::builder()
        .title("Compiler Options")
        .transient_for(&ui.window)
        .modal(true)
        .default_width(620)
        .default_height(560)
        .build();
    crate::panels::esc_close(&dialog);

    // The description panel under the notebook, like the original's
    // `TStaticText` that follows the option list.
    let description = gtk::Label::new(Some("Select an option to see its description."));
    description.set_xalign(0.0);
    description.set_wrap(true);
    description.set_wrap_mode(gtk::pango::WrapMode::Word);
    description.set_margin_start(10);
    description.set_margin_end(10);
    description.set_margin_top(6);
    description.set_margin_bottom(6);
    let description_frame = gtk::Frame::new(None);
    description_frame.set_child(Some(&description));
    description_frame.set_margin_start(8);
    description_frame.set_margin_end(8);

    let pages = build_pages(&options, &build, &description);
    // Dev hook (ADR-19): pick the starting tab for live verification, the
    // same way `show_editor_config_dialog` does; unset in normal runs.
    if let Ok(tab) = std::env::var("DEVCP_TAB") {
        if let Ok(index) = tab.parse::<u32>() {
            pages.notebook.set_current_page(Some(index));
        }
    }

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
    root.append(&pages.notebook);
    root.append(&description_frame);
    root.append(&buttons);
    dialog.set_child(Some(&root));

    let state_apply = state.clone();
    let ui_apply = ui.clone();
    let dialog_apply = dialog.clone();
    let pages_apply = pages.clone();
    apply.connect_clicked(move |_| {
        let settings = pages_apply.collect();
        let (includes, libs, resources) = pages_apply.collect_dirs();
        let programs = pages_apply.collect_programs();
        let mut app_state = state_apply.borrow_mut();
        if let Some(project) = app_state.project.as_mut() {
            project.options.compiler_options = settings;
            project.options.includes = includes;
            project.options.libs = libs;
            project.options.resource_includes = resources;
            for (key, command) in &programs {
                match key {
                    ProgramKey::CCompiler => project.options.compiler_cmd = command.clone(),
                    ProgramKey::CppCompiler => project.options.cpp_compiler_cmd = command.clone(),
                    ProgramKey::Linker => project.options.linker_cmd = command.clone(),
                    _ => {}
                }
            }
            drop(app_state);
            if let Some(project) = state_apply.borrow().project.clone() {
                if let Err(e) = project.save() {
                    show_error(&ui_apply.window, "Cannot save project", &e.to_string());
                }
            }
        }
        {
            let mut app_state = state_apply.borrow_mut();
            for (key, command) in &programs {
                match key {
                    ProgramKey::CCompiler => app_state.config.build.c_compiler = command.clone(),
                    ProgramKey::CppCompiler => {
                        app_state.config.build.cpp_compiler = command.clone();
                    }
                    ProgramKey::Linker => app_state.config.build.linker = command.clone(),
                    ProgramKey::Debugger => app_state.config.build.debugger = command.clone(),
                    ProgramKey::Make => app_state.config.build.make = command.clone(),
                    ProgramKey::Profiler => app_state.config.build.profiler = command.clone(),
                }
                // The launch paths read the toolchain, so the override has
                // to land there too, not only in the config file.
                match key {
                    ProgramKey::CCompiler => {
                        app_state.toolchain.c_compiler.command = command.clone()
                    }
                    ProgramKey::CppCompiler => {
                        app_state.toolchain.cpp_compiler.command = command.clone();
                    }
                    ProgramKey::Linker => app_state.toolchain.linker.command = command.clone(),
                    ProgramKey::Debugger => app_state.toolchain.debugger.command = command.clone(),
                    ProgramKey::Make => app_state.toolchain.make.command = command.clone(),
                    ProgramKey::Profiler => app_state.toolchain.gprof.command = command.clone(),
                }
            }
            let _ = app_state.config.save();
        }
        dialog_apply.close();
    });

    let dialog_cancel = dialog.clone();
    cancel.connect_clicked(move |_| dialog_cancel.close());

    dialog.present();
}

/// The notebook with one page per toolchain step plus Directories and
/// Programs, and the state to read back.
#[derive(Clone)]
struct Pages {
    notebook: gtk::Notebook,
    c: Vec<Rc<Row>>,
    cpp: Vec<Rc<Row>>,
    link: Vec<Rc<Row>>,
    include_dirs: Rc<RefCell<Vec<Rc<gtk::Entry>>>>,
    lib_dirs: Rc<RefCell<Vec<Rc<gtk::Entry>>>>,
    resource_dirs: Rc<RefCell<Vec<Rc<gtk::Entry>>>>,
    programs: Vec<(ProgramKey, gtk::Entry)>,
}

/// Non-empty directory entries joined the way the Makefile parser expects.
fn join_dirs(entries: &[Rc<gtk::Entry>]) -> String {
    entries
        .iter()
        .filter_map(|e| {
            let text = e.text().trim().to_string();
            (!text.is_empty()).then_some(text)
        })
        .collect::<Vec<_>>()
        .join(",")
}

impl Pages {
    /// The full `CompilerSettings` vector, in `OPTION_DEFS` order.
    fn collect(&self) -> Vec<u32> {
        let total = devcpp_core::compiler_options::OPTION_DEFS.len();
        let mut settings = vec![0u32; total];
        for (index, def) in devcpp_core::compiler_options::OPTION_DEFS
            .iter()
            .enumerate()
        {
            let rows = if def.is_c {
                &self.c
            } else if def.is_cpp {
                &self.cpp
            } else {
                &self.link
            };
            if let Some(row) = rows.iter().find(|r| r.def.id == def.id) {
                row.write(index, &mut settings);
            }
        }
        settings
    }

    /// `(includes, libs, resource_includes)` for the project options.
    fn collect_dirs(&self) -> (String, String, String) {
        (
            join_dirs(&self.include_dirs.borrow()),
            join_dirs(&self.lib_dirs.borrow()),
            join_dirs(&self.resource_dirs.borrow()),
        )
    }

    /// The edited tool paths, in display order.
    fn collect_programs(&self) -> Vec<(ProgramKey, String)> {
        self.programs
            .iter()
            .map(|(key, entry)| (*key, entry.text().trim().to_string()))
            .collect()
    }
}

/// Builds a page for one toolchain step and returns the rows it created.
fn build_step_page(
    options: &devcpp_core::project::ProjectOptions,
    step: Step,
    description: &gtk::Label,
) -> (gtk::ScrolledWindow, Vec<Rc<Row>>) {
    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(10)
        .margin_end(10)
        .build();
    let mut rows = Vec::new();
    for (index, def) in devcpp_core::compiler_options::OPTION_DEFS
        .iter()
        .enumerate()
        .filter(|(_, d)| step.matches(d))
    {
        let current = options.compiler_options.get(index).copied().unwrap_or(0);
        let row = build_row(def, current, description);
        list.append(&row.widget);
        rows.push(Rc::new(row.inner));
    }
    (
        gtk::ScrolledWindow::builder()
            .hexpand(true)
            .vexpand(true)
            .child(&list)
            .build(),
        rows,
    )
}

/// A label and a control for one option.
struct RowWidgets {
    widget: gtk::Box,
    inner: Row,
}

/// Renders one option: a checkbox when it has no choices, else a dropdown.
/// Clicking anywhere on the row shows the option's help text, like the
/// original's description panel.
fn build_row(def: &OptionDef, current: u32, description: &gtk::Label) -> RowWidgets {
    let widget = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(10)
        .build();
    let label = gtk::Label::new(Some(def.id));
    label.set_xalign(0.0);
    label.set_width_chars(18);
    widget.append(&label);

    let click = gtk::GestureClick::new();
    let help = description.clone();
    let text = def.description;
    click.connect_released(move |_, _, _, _| help.set_text(text));
    widget.add_controller(click);

    if def.choices.is_empty() {
        let toggle = gtk::CheckButton::new();
        toggle.set_active(def.is_active(current));
        widget.append(&toggle);
        return RowWidgets {
            widget,
            inner: Row {
                def: *def,
                toggle: Some(toggle),
                combo: None,
            },
        };
    }

    // Dropdown of the choice list; index 0 is the blank "not selected".
    let model = gtk::StringList::new(def.choices);
    let combo = gtk::DropDown::builder()
        .model(&model)
        .selected(current)
        .hexpand(true)
        .build();
    widget.append(&combo);
    RowWidgets {
        widget,
        inner: Row {
            def: *def,
            toggle: None,
            combo: Some(combo),
        },
    }
}

/// One directory row: an editable path and its remove button.
fn add_dir_row(container: &gtk::Box, entries: &Rc<RefCell<Vec<Rc<gtk::Entry>>>>) {
    let entry = Rc::new(gtk::Entry::new());
    entry.set_hexpand(true);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    row.append(entry.as_ref());
    let remove = gtk::Button::from_icon_name("list-remove-symbolic");
    remove.set_tooltip_text(Some("Remove this directory"));
    row.append(&remove);
    container.append(&row);
    entries.borrow_mut().push(Rc::clone(&entry));

    let entries_rm = Rc::clone(entries);
    let container_rm = container.clone();
    let row_rm = row.clone();
    let entry_rm = Rc::clone(&entry);
    remove.connect_clicked(move |_| {
        entries_rm
            .borrow_mut()
            .retain(|e| !Rc::ptr_eq(e, &entry_rm));
        container_rm.remove(&row_rm);
    });
}

/// A Directories sub-page: the directory rows plus an Add button.
fn build_dir_page(
    initial: &str,
    entries: &Rc<RefCell<Vec<Rc<gtk::Entry>>>>,
) -> gtk::ScrolledWindow {
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(10)
        .margin_end(10)
        .build();
    let rows = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .build();
    for path in initial.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        add_dir_row(&rows, entries);
        if let Some(entry) = entries.borrow_mut().last_mut() {
            entry.set_text(path);
        }
    }
    let add = gtk::Button::with_label("Add…");
    add.set_halign(gtk::Align::Start);
    let rows_add = rows.clone();
    let entries_add = Rc::clone(entries);
    add.connect_clicked(move |_| add_dir_row(&rows_add, &entries_add));
    column.append(&rows);
    column.append(&add);
    gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&column)
        .build()
}

/// Builds the Programs page: one editable path per tool.
fn build_programs_page(
    options: &devcpp_core::project::ProjectOptions,
    build: &devcpp_core::config::BuildConfig,
) -> (gtk::ScrolledWindow, Vec<(ProgramKey, gtk::Entry)>) {
    let rows: &[(ProgramKey, &str)] = &[
        (
            ProgramKey::CCompiler,
            if options.compiler_cmd.is_empty() {
                &build.c_compiler
            } else {
                &options.compiler_cmd
            },
        ),
        (
            ProgramKey::CppCompiler,
            if options.cpp_compiler_cmd.is_empty() {
                &build.cpp_compiler
            } else {
                &options.cpp_compiler_cmd
            },
        ),
        (
            ProgramKey::Linker,
            if options.linker_cmd.is_empty() {
                &build.linker
            } else {
                &options.linker_cmd
            },
        ),
        (ProgramKey::Debugger, &build.debugger),
        (ProgramKey::Make, &build.make),
        (ProgramKey::Profiler, &build.profiler),
    ];
    let labels = [
        "C compiler:",
        "C++ compiler:",
        "Linker:",
        "Debugger:",
        "Make:",
        "Profiler:",
    ];
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(10)
        .margin_end(10)
        .build();
    let mut programs = Vec::new();
    for ((key, value), label) in rows.iter().zip(labels) {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let text = gtk::Label::new(Some(label));
        text.set_xalign(0.0);
        text.set_width_chars(14);
        row.append(&text);
        let entry = gtk::Entry::new();
        entry.set_hexpand(true);
        entry.set_text(value);
        row.append(&entry);
        column.append(&row);
        programs.push((*key, entry));
    }
    (
        gtk::ScrolledWindow::builder()
            .hexpand(true)
            .vexpand(true)
            .child(&column)
            .build(),
        programs,
    )
}

/// Builds every page and keeps the rows to read back.
fn build_pages(
    options: &devcpp_core::project::ProjectOptions,
    build: &devcpp_core::config::BuildConfig,
    description: &gtk::Label,
) -> Pages {
    let notebook = gtk::Notebook::builder()
        .tab_pos(gtk::PositionType::Top)
        .build();
    let (c_page, c) = build_step_page(options, Step::C, description);
    let (cpp_page, cpp) = build_step_page(options, Step::Cpp, description);
    let (link_page, link) = build_step_page(options, Step::Link, description);
    notebook.append_page(&c_page, Some(&gtk::Label::new(Some("C options"))));
    notebook.append_page(&cpp_page, Some(&gtk::Label::new(Some("C++ options"))));
    notebook.append_page(&link_page, Some(&gtk::Label::new(Some("Linker"))));

    let include_dirs = Rc::new(RefCell::new(Vec::new()));
    let lib_dirs = Rc::new(RefCell::new(Vec::new()));
    let resource_dirs = Rc::new(RefCell::new(Vec::new()));
    let dirs = gtk::Notebook::builder().build();
    dirs.append_page(
        &build_dir_page(&options.includes, &include_dirs),
        Some(&gtk::Label::new(Some("Include"))),
    );
    dirs.append_page(
        &build_dir_page(&options.libs, &lib_dirs),
        Some(&gtk::Label::new(Some("Library"))),
    );
    dirs.append_page(
        &build_dir_page(&options.resource_includes, &resource_dirs),
        Some(&gtk::Label::new(Some("Resource"))),
    );
    notebook.append_page(&dirs, Some(&gtk::Label::new(Some("Directories"))));

    let (programs_page, programs) = build_programs_page(options, build);
    notebook.append_page(&programs_page, Some(&gtk::Label::new(Some("Programs"))));

    Pages {
        notebook,
        c,
        cpp,
        link,
        include_dirs,
        lib_dirs,
        resource_dirs,
        programs,
    }
}
