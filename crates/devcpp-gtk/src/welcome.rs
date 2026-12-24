//! The WELCOME start page of Embarcadero Dev-C++ 6.3.
//!
//! The original opens a built-in start page when it launches without a
//! project: logo, version line, the hotkey list (Open, Save, Zoom, Run,
//! Compile, Clear), quick-start buttons and the theme/font/language
//! shortcuts (`main.dfm`, the `WELCOME` panel with its `PanelDesc*`
//! children). The clone used to open an empty `untitled` tab instead, which
//! was the first thing a visual comparison flagged; this module builds the
//! page and puts it in front of the editor until real work takes over.
//!
//! The logo is a CSS-styled label rather than an image: this machine's
//! gdk-pixbuf has no loaders at all, so neither SVG nor PNG could be decoded
//! from a file.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;

use crate::app::{AppState, Ui};

/// The hotkey list of the original's WELCOME panel.
const HOTKEYS: [(&str, &str); 6] = [
    ("Open", "Ctrl+O"),
    ("Save", "Ctrl+S"),
    ("Zoom", "Ctrl+Scroll"),
    ("Run", "F10"),
    ("Compile", "F9"),
    ("Clear", "Ctrl+W"),
];

/// Shows the welcome page in front of the editor; a no-op when it is already
/// open, so repeated launches stay idempotent.
pub fn show(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    if let Some(page) = ui.welcome_page.borrow().clone() {
        page.set_visible(true);
        if ui.welcome_position.get() < 0 {
            ui.notebook
                .append_page(&page, Some(&gtk::Label::new(Some("Welcome"))));
            ui.welcome_position.set(ui.notebook.page(&page).position());
        }
        ui.notebook
            .set_current_page(Some(ui.welcome_position.get() as u32));
        return;
    }
    let page = build(ui, state);
    ui.notebook
        .append_page(&page, Some(&gtk::Label::new(Some("Welcome"))));
    ui.welcome_position.set(ui.notebook.page(&page).position());
    ui.notebook
        .set_current_page(Some(ui.welcome_position.get() as u32));
    *ui.welcome_page.borrow_mut() = Some(page);
}

/// Drops the welcome page once a file or project takes over the window.
///
/// The page leaves the notebook entirely: page indices map 1:1 onto
/// `AppState::editors`, so a page that merely hides at index 0 would shift
/// every editor lookup — and every close-tab removal — by one.
pub fn dismiss(ui: &Rc<Ui>) {
    let position = ui.welcome_position.get();
    if position >= 0 {
        ui.notebook.remove_page(Some(position as u32));
        ui.welcome_position.set(-1);
    }
}

fn build(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) -> gtk::Box {
    // No hexpand/vexpand: the page keeps its natural size so the notebook
    // centres it via the alignments below instead of stretching it.
    let page = gtk::Box::new(gtk::Orientation::Vertical, 6);
    page.set_halign(gtk::Align::Center);
    page.set_valign(gtk::Align::Center);

    let logo = gtk::Label::new(Some("C++"));
    logo.add_css_class("devcpp-logo");
    page.append(&logo);

    let title = gtk::Label::new(Some("Embarcadero Dev-C++"));
    title.add_css_class("title-1");
    page.append(&title);

    let version = gtk::Label::new(Some(&format!("Version {}", env!("CARGO_PKG_VERSION"))));
    version.add_css_class("dim-label");
    page.append(&version);

    // The hotkey grid: name on the left, key on the right, six rows.
    let grid = gtk::Grid::new();
    grid.set_column_spacing(24);
    grid.set_row_spacing(4);
    for (row, (name, key)) in HOTKEYS.iter().enumerate() {
        let name = gtk::Label::new(Some(name));
        name.set_xalign(0.0);
        grid.attach(&name, 0, row as i32, 1, 1);
        let key = gtk::Label::new(Some(key));
        key.set_xalign(1.0);
        key.add_css_class("dim-label");
        grid.attach(&key, 1, row as i32, 1, 1);
    }
    page.append(&grid);

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::Center);
    let action_button = |label: &str, action: &str| {
        let button = gtk::Button::with_label(label);
        button.set_action_name(Some(action));
        button
    };
    buttons.append(&action_button("New Document", "win.new-file"));
    buttons.append(&action_button("Open Document", "win.open"));
    buttons.append(&action_button("Options", "win.editor-config"));
    // The original switches theme/font/language from the page; the clone has
    // the theme pair (dark/light) today, so the button cycles that pair.
    let theme_button = gtk::Button::with_label("Change Theme");
    let ui_theme = Rc::clone(ui);
    let state_theme = Rc::clone(state);
    theme_button.connect_clicked(move |_| {
        let next = {
            let config = state_theme.borrow();
            if crate::theme::selected(&config.config.theme) == "dark" {
                "light"
            } else {
                "dark"
            }
        };
        state_theme.borrow_mut().config.theme = next.to_string();
        let _ = state_theme.borrow().config.save();
        crate::theme::apply(&ui_theme.window, next);
    });
    buttons.append(&theme_button);
    page.append(&buttons);

    let sponsored = gtk::Label::new(Some("Sponsored by Embarcadero"));
    sponsored.add_css_class("dim-label");
    sponsored.add_css_class("caption");
    page.append(&sponsored);

    page
}
