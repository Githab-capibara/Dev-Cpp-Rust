//! Compiler Options dialog (Dev-C++ `CompilerOptionsFrm`, four tabs).
//!
//! The original lists 25 options split into C / C++ / Linker groups. Each
//! option is either a checkbox (no choices) or a dropdown whose index into
//! `choices` is what `CompilerSettings=` persists, so the widget must map
//! checkbox on/off to 1/0 and dropdown to the choice index — exactly what
//! `OptionDef::is_active` and `OptionDef::switch` expect.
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

/// Opens the dialog and writes the resulting setting vector back into the
/// open project.
pub fn show_compiler_options(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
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
    let dialog = gtk::Window::builder()
        .title("Compiler Options")
        .transient_for(&ui.window)
        .modal(true)
        .default_width(620)
        .default_height(560)
        .build();
    crate::panels::esc_close(&dialog);
    let pages = build_pages(&options);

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
            project.options.compiler_options = fresh;
            drop(app_state);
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

/// The notebook with one page per toolchain step, plus the rows to read back.
#[derive(Clone)]
struct Pages {
    notebook: gtk::Notebook,
    c: Vec<Rc<Row>>,
    cpp: Vec<Rc<Row>>,
    link: Vec<Rc<Row>>,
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
}

/// Builds a page for one toolchain step and returns the rows it created.
fn build_step_page(
    options: &devcpp_core::project::ProjectOptions,
    step: Step,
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
        let row = build_row(def, current);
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
fn build_row(def: &OptionDef, current: u32) -> RowWidgets {
    let widget = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(10)
        .build();
    let label = gtk::Label::new(Some(def.id));
    label.set_xalign(0.0);
    label.set_width_chars(18);
    widget.append(&label);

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

/// Builds every page and keeps the rows to read back.
fn build_pages(options: &devcpp_core::project::ProjectOptions) -> Pages {
    let notebook = gtk::Notebook::builder()
        .tab_pos(gtk::PositionType::Top)
        .build();
    let (c_page, c) = build_step_page(options, Step::C);
    let (cpp_page, cpp) = build_step_page(options, Step::Cpp);
    let (link_page, link) = build_step_page(options, Step::Link);
    notebook.append_page(&c_page, Some(&gtk::Label::new(Some("C options"))));
    notebook.append_page(&cpp_page, Some(&gtk::Label::new(Some("C++ options"))));
    notebook.append_page(&link_page, Some(&gtk::Label::new(Some("Linker"))));

    Pages {
        notebook,
        c,
        cpp,
        link,
    }
}
