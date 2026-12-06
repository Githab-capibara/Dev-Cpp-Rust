//! The main application window.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};

use devcpp_core::build::{self, BuildJob, BuildMessage, RunMode};
use devcpp_core::config::Config;
use devcpp_core::debugger::Debugger;
use devcpp_core::project::Project;
use devcpp_core::symbols::SymbolIndex;
use devcpp_core::templates;
use devcpp_core::toolchain::Toolchain;

use crate::compiler_options_dialog::show_compiler_options;
use crate::editor::Editor;
use crate::panels::{self, ClassPanel, DebugPanel, OutputPanel, ProjectPanel, TodoPanel};
use crate::panels::{show_error, show_info};
use crate::project_options::show_project_options;

/// Shared application state.
pub(crate) struct AppState {
    /// The currently open project.
    pub(crate) project: Option<Project>,
    /// Open editors, in tab order.
    editors: Vec<Rc<Editor>>,
    /// The project symbol index.
    index: Rc<RefCell<SymbolIndex>>,
    /// The running build job.
    build_job: Option<BuildJob>,
    /// The active GDB session.
    debugger: Option<Debugger>,
    /// User configuration.
    config: Config,
    /// The detected toolchain.
    toolchain: Toolchain,
}

impl AppState {
    /// Re-applies `editor` settings to every open editor and persists them.
    ///
    /// Dev-C++'s Editor Options act immediately and survive a restart, so an
    /// OK that did neither was a dead dialog. This takes `&mut self`: the
    /// caller borrows the AppState's RefCell, so writing the stored config
    /// is safe here.
    pub(crate) fn apply_editor_settings(&mut self, editor: &devcpp_core::config::EditorConfig) {
        self.config.editor = editor.clone();
        if let Err(e) = self.config.save() {
            // A config that cannot be written must not block the settings
            // the user just asked for; the editors still get them.
            eprintln!("cannot save config: {e}");
        }
        let editors = self.editors.clone();
        for editor in &editors {
            editor.apply_editor_config(&self.config.editor);
        }
    }
}

/// Starts the GTK application.
///
/// # Errors
/// Returns an error when GTK cannot be initialized.
pub fn run() -> anyhow::Result<()> {
    let app = gtk::Application::builder()
        .application_id("org.devcpp.ide")
        // Accept "devcpp-gtk file.dev" and "devcpp-gtk main.cpp", like
        // Dev-C++ when a project or unit is associated with the IDE.
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    app.connect_activate(build_ui);
    app.connect_open(open_files_from_launch);
    app.run();
    Ok(())
}

/// The UI of a running window plus its shared state.
type LiveUi = (Rc<Ui>, Rc<RefCell<AppState>>);

thread_local! {
    /// The live UI of the running window, set when it is built. File
    /// arguments are handled by the `open` signal, which fires after
    /// `activate`, so the window already exists here.
    static LIVE_UI: RefCell<Option<LiveUi>> = const { RefCell::new(None) };
}

/// Builds the UI for files passed on the command line.
fn open_files_from_launch(app: &gtk::Application, files: &[gio::File], _hint: &str) {
    if app.active_window().is_none() {
        build_ui(app);
    }
    LIVE_UI.with(|slot| {
        let Some((ui, state)) = slot
            .borrow()
            .as_ref()
            .map(|(u, s)| (Rc::clone(u), Rc::clone(s)))
        else {
            return;
        };
        for file in files {
            let Some(path) = file.path() else {
                continue;
            };
            open_launch_target(&ui, &state, &path);
        }
    });
}

/// Opens a launch argument: `.dev` loads the project (and its units), any
/// other file opens as a source tab.
fn open_launch_target(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>, path: &Path) {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dev"))
    {
        match Project::load(path) {
            Ok(project) => {
                ui.project_panel.set_project(&project);
                let symbol_index = index_for(&project);
                ui.class_panel.set_index(&symbol_index);
                *state.borrow_mut().index.borrow_mut() = symbol_index;
                state.borrow_mut().project = Some(project);
                refresh_todo(ui, state);
                remember_project(ui, state, path);
                panels::set_status(&ui.statusbar, "Project opened");
                open_project_sources(ui, state);
            }
            Err(e) => panels::show_error(&ui.window, "Cannot open project", &e.to_string()),
        }
    } else {
        open_file(ui, state, path);
    }
}

/// Stores `path` as the most recent project and rebuilds the Reopen submenu.
///
/// Dev-C++ refreshes File → Reopen on every open; without this write the
/// submenu showed yesterday's list forever.
fn remember_project(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>, path: &Path) {
    {
        let mut config = state.borrow().config.clone();
        config.push_recent(path);
        if let Err(e) = config.save() {
            eprintln!("cannot save recent projects: {e}");
        }
        state.borrow_mut().config = config;
    }
    let recent = state.borrow().config.recent_projects.clone();
    RECENT_SLOTS.with(|slot| *slot.borrow_mut() = recent);
    install_menu(ui, state);
}

fn build_ui(app: &gtk::Application) {
    let config = Config::load();
    let toolchain = Toolchain::detect();

    let state = Rc::new(RefCell::new(AppState {
        project: None,
        editors: Vec::new(),
        index: Rc::new(RefCell::new(SymbolIndex::default())),
        build_job: None,
        debugger: None,
        config,
        toolchain,
    }));

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("devcpp — Dev-C++ for Linux")
        .default_width(1200)
        .default_height(760)
        // An IDE opens maximized, like Dev-C++ on Windows.
        .maximized(true)
        .build();

    let notebook = gtk::Notebook::builder().hexpand(true).vexpand(true).build();
    notebook.set_tab_pos(gtk::PositionType::Top);

    let project_panel = Rc::new(ProjectPanel::new());
    let class_panel = Rc::new(ClassPanel::new());
    let todo_panel = Rc::new(TodoPanel::new());
    let output_panel = Rc::new(OutputPanel::new());
    let debug_panel = Rc::new(DebugPanel::new());

    // Left side: project tree over class browser.
    let side_notebook = gtk::Notebook::builder().vexpand(true).build();
    side_notebook.append_page(
        &project_panel.widget,
        Some(&gtk::Label::new(Some("Project"))),
    );
    side_notebook.append_page(&class_panel.widget, Some(&gtk::Label::new(Some("Classes"))));
    side_notebook.append_page(&todo_panel.widget, Some(&gtk::Label::new(Some("To-Do"))));
    let side_scroller = gtk::ScrolledWindow::builder()
        .hexpand(false)
        .vexpand(true)
        .child(&side_notebook)
        .build();
    // The View menu toggles these wrappers, not the scroller/notebook itself.
    let side_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    side_box.append(&side_scroller);
    let bottom_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    bottom_box.set_size_request(-1, 220);

    let paned = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .build();
    paned.set_start_child(Some(&side_box));
    paned.set_end_child(Some(&notebook));
    paned.set_position(260);

    // Bottom: compiler output over debug panel.
    let bottom_notebook = gtk::Notebook::builder().hexpand(true).build();
    bottom_notebook.append_page(
        &output_panel.widget,
        Some(&gtk::Label::new(Some("Compiler Output"))),
    );
    bottom_notebook.append_page(&debug_panel.widget, Some(&gtk::Label::new(Some("Debug"))));
    bottom_notebook.set_size_request(-1, 220);

    let main_paned = gtk::Paned::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    main_paned.set_start_child(Some(&paned));
    main_paned.set_end_child(Some(&bottom_notebook));
    // A fixed pixel position collapses the output panel on small windows, so
    // the split is derived from the real height once it is known.
    let paned_for_layout = main_paned.clone();
    glib::idle_add_local_once(move || {
        let height = paned_for_layout.height();
        if height > 120 {
            paned_for_layout.set_position(((height as f32) * 0.72) as i32);
        }
    });

    let statusbar = gtk::Label::new(Some("Ready"));
    statusbar.set_xalign(0.0);
    statusbar.set_margin_start(6);
    statusbar.set_margin_end(6);
    statusbar.set_hexpand(true);
    // Dev-C++'s second status field: `Line: 12 Col: 5`, always the right edge.
    let cursor_field = gtk::Label::new(None);
    cursor_field.set_xalign(1.0);
    cursor_field.set_margin_end(6);
    let status_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .build();
    status_row.append(&statusbar);
    status_row.append(&cursor_field);
    let toolbar = build_toolbar();
    let vbox = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    vbox.append(&toolbar);
    vbox.append(&main_paned);
    vbox.append(&status_row);
    window.set_child(Some(&vbox));

    let ui = Rc::new(Ui {
        window,
        notebook,
        project_panel,
        class_panel,
        todo_panel,
        output_panel,
        debug_panel,
        statusbar,
        cursor_field,
        status_row,
        side_box,
        bottom_box,
    });

    install_actions(app, &ui, &state);
    install_menu(&ui, &state);
    install_mouse_gestures(&ui, &state);
    install_project_tree(&ui, &state);

    panels::set_status(&ui.statusbar, "Ready");
    // Start with one editor tab focused, like any editor-first IDE: typing
    // must never land on a toolbar button.
    open_new_editor(&ui, &state);
    install_window_keys(&ui, &state);
    // Quitting must not leave the UI slot dangling: it holds the only strong
    // references outside the window tree.
    ui.window.connect_close_request(|_| {
        LIVE_UI.with(|slot| *slot.borrow_mut() = None);
        glib::Propagation::Proceed
    });
    LIVE_UI.with(|slot| {
        *slot.borrow_mut() = Some((Rc::clone(&ui), Rc::clone(&state)));
    });
    ui.window.present();
}

/// Window-level keys: Escape closes an open find/replace bar first.
fn install_window_keys(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let keys = gtk::EventControllerKey::new();
    let ui_keys = Rc::clone(ui);
    let state_keys = state.clone();
    keys.connect_key_pressed(move |_, keyval, _, _| {
        if keyval == gdk::Key::Escape {
            if let Some(editor) = current_editor(&ui_keys, &state_keys) {
                if editor.find_bar_visible() {
                    editor.hide_find();
                    editor.view.grab_focus();
                    return gtk::glib::Propagation::Stop;
                }
            }
        }
        gtk::glib::Propagation::Proceed
    });
    ui.window.add_controller(keys);
}

/// The widgets the actions operate on.
pub(crate) struct Ui {
    pub(crate) window: gtk::ApplicationWindow,
    notebook: gtk::Notebook,
    pub(crate) project_panel: Rc<ProjectPanel>,
    class_panel: Rc<ClassPanel>,
    /// The To-Do list of the project (View → To-Do).
    todo_panel: Rc<TodoPanel>,
    output_panel: Rc<OutputPanel>,
    debug_panel: Rc<DebugPanel>,
    statusbar: gtk::Label,
    /// `Line: X Col: Y`, updated on every caret move.
    cursor_field: gtk::Label,
    /// The row holding both status fields; View → Status Bar hides it whole.
    status_row: gtk::Box,
    /// Side column (project manager + class browser), toggled by the View menu.
    side_box: gtk::Box,
    /// Bottom column (compiler output + debug), toggled by the View menu.
    bottom_box: gtk::Box,
}

/// Global accelerators, in GTK4 `<Control>f9` syntax.
const ACCELERATORS: &[(&str, &str)] = &[
    ("build", "<Control>F9"),
    ("run", "<Control>F10"),
    // Dev-C++ binds Rebuild to F12 (Compiling wiki); Compile and Run keep
    // the clone's Ctrl+F9/F10 so plain F9/F10 stay free for the terminal.
    ("rebuild", "F12"),
    ("debug", "<Control>F8"),
    ("new-file", "<Control>n"),
    ("open", "<Control>o"),
    ("save", "<Control>s"),
    ("save-as", "<Shift><Control>s"),
    ("quit", "<Control>q"),
    ("complete", "<Control>space"),
    // F2 toggles a bookmark in Dev-C++ (Edit → Bookmarks); F4 toggles a
    // breakpoint in its Debug menu. `debug` keeps Ctrl+F8 so F8 stays free.
    ("toggle-bookmark", "F2"),
    ("edit-goto-bookmark", "<Shift>F2"),
    ("toggle-breakpoint", "F4"),
    ("find", "<Control>f"),
    ("replace", "<Control>h"),
    // F3 is Dev-C++'s "Search again" (next hit, no dialog); Shift+F3 goes back.
    ("find-next", "F3"),
    ("find-prev", "<Shift>F3"),
    ("find-in-files", "<Control><Shift>f"),
    ("goto-function", "<Control>g"),
    ("format", "<Shift><Control>f"),
    ("cut", "<Control>x"),
    ("copy", "<Control>c"),
    ("paste", "<Control>v"),
    ("select-all", "<Control>a"),
    ("font-larger", "<Control>plus"),
    ("font-smaller", "<Control>minus"),
    ("font-reset", "<Control>0"),
];

fn install_actions(app: &gtk::Application, ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    // Accelerators are registered on the application, which routes "win."
    // actions to the active window. This replaces per-key shortcut
    // controllers and is the standard GTK4 mechanism.
    for (action, accelerator) in ACCELERATORS {
        app.set_accels_for_action(&format!("win.{action}"), &[accelerator]);
    }

    let group = gio::SimpleActionGroup::new();

    let add = |name: &str, handler: Box<dyn Fn()>| {
        let action = gio::SimpleAction::new(name, None);
        action.connect_activate(move |_, _| handler());
        group.add_action(&action);
    };

    // Tool Manager: one action per registered tool, plus the configurator.
    // Names are `tool.<tool name>`, so the menu and the group stay in sync.
    let tools = state.borrow().config.tools.clone();
    for tool in tools {
        let name = tool.name.clone();
        let ui_tool = ui.clone();
        let state_tool = state.clone();
        add(
            &format!("tool.{name}"),
            Box::new(move || run_tool(&name, &ui_tool, &state_tool)),
        );
    }

    let ui_tools = ui.clone();
    let state_tools = state.clone();
    add(
        "configure-tools",
        Box::new(move || show_tool_configurator(&ui_tools, &state_tools)),
    );

    let ui_build = ui.clone();
    let state_build = state.clone();
    add(
        "build",
        Box::new(move || build_project_now(&ui_build, &state_build)),
    );

    let ui_run = ui.clone();
    let state_run = state.clone();
    add(
        "run",
        Box::new(move || run_project_now(&ui_run, &state_run)),
    );

    let ui_rebuild = ui.clone();
    let state_rebuild = state.clone();
    add(
        "rebuild",
        Box::new(move || rebuild_project_now(&ui_rebuild, &state_rebuild)),
    );

    let ui_clean = ui.clone();
    let state_clean = state.clone();
    add(
        "clean",
        Box::new(move || clean_project_now(&ui_clean, &state_clean)),
    );

    let ui_check = ui.clone();
    let state_check = state.clone();
    add(
        "check",
        Box::new(move || syntax_check_now(&ui_check, &state_check)),
    );

    let ui_debug = ui.clone();
    let state_debug = state.clone();
    add(
        "debug",
        Box::new(move || debug_project_now(&ui_debug, &state_debug)),
    );

    let ui_new = ui.clone();
    let state_new = state.clone();
    add(
        "new-file",
        Box::new(move || action_new_file_now(&ui_new, &state_new)),
    );

    let ui_newproj = ui.clone();
    let state_newproj = state.clone();
    add(
        "new-project",
        Box::new(move || show_new_project_wizard(&ui_newproj, &state_newproj)),
    );

    let ui_open = ui.clone();
    let state_open = state.clone();
    add(
        "open",
        Box::new(move || action_open_now(&ui_open, &state_open)),
    );

    let ui_save = ui.clone();
    let state_save = state.clone();
    add(
        "save",
        Box::new(move || action_save_now(&ui_save, &state_save)),
    );

    let ui_saveas = ui.clone();
    let state_saveas = state.clone();
    add(
        "save-as",
        Box::new(move || action_save_as_now(&ui_saveas, &state_saveas)),
    );

    let ui_quit = ui.clone();
    add("quit", Box::new(move || ui_quit.window.close()));

    let ui_complete = ui.clone();
    let state_complete = state.clone();
    add(
        "complete",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_complete, &state_complete) {
                editor.show_completion();
            }
        }),
    );

    let ui_break = ui.clone();
    let state_break = state.clone();
    add(
        "toggle-breakpoint",
        Box::new(move || toggle_breakpoint(&ui_break, &state_break)),
    );

    // --- View: refresh the to-do list -------------------------------------
    let ui_todo = ui.clone();
    let state_todo = state.clone();
    add(
        "refresh-todo",
        Box::new(move || refresh_todo(&ui_todo, &state_todo)),
    );

    // --- Edit: bookmarks (Dev-C++ F2 / Shift+F2) --------------------------
    let ui_mark = ui.clone();
    let state_mark = state.clone();
    add(
        "toggle-bookmark",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_mark, &state_mark) {
                let line = editor.cursor_line();
                let message = editor.toggle_bookmark(line);
                let total = editor.bookmarks().len();
                panels::set_status(
                    &ui_mark.statusbar,
                    &format!("{message} — {total} bookmark(s) in this file"),
                );
            }
        }),
    );
    let ui_gmark = ui.clone();
    let state_gmark = state.clone();
    add(
        "edit-goto-bookmark",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_gmark, &state_gmark) {
                match editor.next_bookmark() {
                    Some(line) => editor.goto_line(line),
                    None => panels::set_status(&ui_gmark.statusbar, "No bookmark in this file"),
                }
            }
        }),
    );

    let ui_find = ui.clone();
    let state_find = state.clone();
    add(
        "find",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_find, &state_find) {
                editor.show_find(false);
            }
        }),
    );

    let ui_replace = ui.clone();
    let state_replace = state.clone();
    add(
        "replace",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_replace, &state_replace) {
                editor.show_find(true);
            }
        }),
    );

    // --- Search: find in files (whole project, not just this buffer) --------
    let ui_fif = ui.clone();
    let state_fif = state.clone();
    add(
        "find-in-files",
        Box::new(move || show_find_in_files(&ui_fif, &state_fif)),
    );

    let ui_cut = ui.clone();
    let state_cut = state.clone();
    add(
        "cut",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_cut, &state_cut) {
                editor.snapshot_undo();
                let clipboard = editor.view.clipboard();
                editor.buffer.cut_clipboard(&clipboard, true);
            }
        }),
    );

    let ui_copy = ui.clone();
    let state_copy = state.clone();
    add(
        "copy",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_copy, &state_copy) {
                let clipboard = editor.view.clipboard();
                editor.buffer.copy_clipboard(&clipboard);
            }
        }),
    );

    let ui_paste = ui.clone();
    let state_paste = state.clone();
    add(
        "paste",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_paste, &state_paste) {
                editor.snapshot_undo();
                let clipboard = editor.view.clipboard();
                editor.buffer.paste_clipboard(&clipboard, None, true);
            }
        }),
    );

    let ui_select = ui.clone();
    let state_select = state.clone();
    add(
        "select-all",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_select, &state_select) {
                editor.select_all();
            }
        }),
    );

    let ui_undo = ui.clone();
    let state_undo = state.clone();
    add(
        "undo",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_undo, &state_undo) {
                editor.undo();
            }
        }),
    );

    let ui_redo = ui.clone();
    let state_redo = state.clone();
    add(
        "redo",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_redo, &state_redo) {
                editor.redo();
            }
        }),
    );

    let ui_about = ui.clone();
    add(
        "about",
        Box::new(move || {
            panels::show_info(
                &ui_about.window,
                "About devcpp",
                "devcpp — a native Linux C/C++ IDE written in Rust.\n\
             A faithful clone of Embarcadero Dev-C++ 6.x.\n\n\
             Version 1.0.0",
            );
        }),
    );

    let ui_tools = ui.clone();
    let state_tools = state.clone();
    add(
        "tools",
        Box::new(move || show_tools(&ui_tools, &state_tools)),
    );

    let ui_tools = ui.clone();
    let state_tools = state.clone();
    add(
        "format",
        Box::new(move || format_current_file(&ui_tools, &state_tools)),
    );

    let ui_zoom = ui.clone();
    let state_zoom = state.clone();
    add(
        "font-larger",
        Box::new(move || adjust_font(&ui_zoom, &state_zoom, Some(1))),
    );

    let ui_unzoom = ui.clone();
    let state_unzoom = state.clone();
    add(
        "font-smaller",
        Box::new(move || adjust_font(&ui_unzoom, &state_unzoom, Some(-1))),
    );

    let ui_reset = ui.clone();
    let state_reset = state.clone();
    add(
        "font-reset",
        Box::new(move || adjust_font(&ui_reset, &state_reset, None)),
    );

    let ui_goto = ui.clone();
    let state_goto = state.clone();
    add(
        "goto-error",
        Box::new(move || goto_first_error(&ui_goto, &state_goto)),
    );

    // --- Search: go to function (project symbol index) --------------------
    let ui_gfunc = ui.clone();
    let state_gfunc = state.clone();
    add(
        "goto-function",
        Box::new(move || show_goto_function_dialog(&ui_gfunc, &state_gfunc)),
    );

    let state_run_dbg = state.clone();
    add(
        "debug-run",
        Box::new(move || {
            if let Some(debugger) = state_run_dbg.borrow().debugger.as_ref() {
                let _ = debugger.run();
            }
        }),
    );

    let state_cont = state.clone();
    add(
        "debug-continue",
        Box::new(move || {
            if let Some(debugger) = state_cont.borrow().debugger.as_ref() {
                let _ = debugger.cont();
            }
        }),
    );

    let state_step = state.clone();
    add(
        "debug-step",
        Box::new(move || {
            if let Some(debugger) = state_step.borrow().debugger.as_ref() {
                let _ = debugger.step();
            }
        }),
    );

    let state_next = state.clone();
    add(
        "debug-next",
        Box::new(move || {
            if let Some(debugger) = state_next.borrow().debugger.as_ref() {
                let _ = debugger.next();
            }
        }),
    );

    // --- Edit menu line operations (Dev-C++ `actDuplicateLine` etc.) -------
    let macro_actions: &[(&str, EditorAction)] = &[
        ("duplicate-line", |e| e.duplicate_line()),
        ("delete-line", |e| e.delete_line()),
        ("move-line-up", |e| e.move_line_up()),
        ("move-line-down", |e| e.move_line_down()),
        ("comment", |e| e.comment_selection()),
        ("uncomment", |e| e.uncomment_selection()),
        ("toggle-comment", |e| e.toggle_comment_selection()),
        ("indent", |e| e.indent_selection()),
        ("unindent", |e| e.unindent_selection()),
        ("insert-date", |e| e.insert_date()),
        ("select-line", |e| e.select_line()),
        ("goto-line", |e| e.goto_line(e.cursor_line())),
    ];
    for (name, method) in macro_actions {
        let ui_op = ui.clone();
        let state_op = state.clone();
        let method = *method;
        add(
            name,
            Box::new(move || {
                if let Some(editor) = current_editor(&ui_op, &state_op) {
                    method(&editor);
                }
            }),
        );
    }

    // --- File: bulk save and tab management -------------------------------
    // Dev-C++ offers Close / Save All / Close All under File; they reuse the
    // per-file save path, which is where the "unsaved changes" prompt lives.
    let ui_save_all = ui.clone();
    let state_save_all = state.clone();
    add(
        "save-all",
        Box::new(move || {
            let editors = state_save_all.borrow().editors.clone();
            for editor in editors {
                if editor.path.borrow().as_os_str().is_empty() {
                    continue;
                }
                if let Err(e) = editor.save() {
                    panels::show_error(&ui_save_all.window, "Cannot save", &e.to_string());
                }
            }
            panels::set_status(&ui_save_all.statusbar, "All files saved");
        }),
    );

    let ui_close = ui.clone();
    let state_close = state.clone();
    add(
        "close-tab",
        Box::new(move || {
            let Some(page) = ui_close.notebook.current_page() else {
                return;
            };
            close_tab(&ui_close, &state_close, page);
        }),
    );

    let ui_close_all = ui.clone();
    let state_close_all = state.clone();
    add(
        "close-all-tabs",
        Box::new(move || {
            while ui_close_all.notebook.n_pages() > 0 {
                close_tab(&ui_close_all, &state_close_all, 0);
            }
        }),
    );

    // --- Edit: delete selection, Dev-C++'s actDelete -----------------------
    let ui_del = ui.clone();
    let state_del = state.clone();
    add(
        "delete-selection",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_del, &state_del) {
                let (mut from, mut to) = editor.selection_bounds();
                editor.buffer().delete(&mut from, &mut to);
            }
        }),
    );

    // --- Search: find next / previous with wrap-around ---------------------
    let ui_fnext = ui.clone();
    let state_fnext = state.clone();
    add(
        "find-next",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_fnext, &state_fnext) {
                if !editor.find_status().is_empty() {
                    editor.set_find_text(&editor.find_status());
                }
                editor.find_next();
            }
        }),
    );

    let ui_fprev = ui.clone();
    let state_fprev = state.clone();
    add(
        "find-prev",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_fprev, &state_fprev) {
                if !editor.find_status().is_empty() {
                    editor.set_find_text(&editor.find_status());
                }
                editor.find_prev();
            }
        }),
    );

    // --- Tools: compiler options dialog ----------------------------------
    let ui_comp_opts = ui.clone();
    let state_comp_opts = state.clone();
    add(
        "compiler-options",
        Box::new(move || show_compiler_options(&ui_comp_opts, &state_comp_opts)),
    );

    // --- View: editor option toggles --------------------------------------
    let ui_cfg = ui.clone();
    let state_cfg = state.clone();
    add(
        "editor-config",
        Box::new(move || show_editor_config_dialog(&ui_cfg, &state_cfg)),
    );

    // --- Project -----------------------------------------------------------
    let ui_proj = ui.clone();
    let state_proj = state.clone();
    add(
        "project-options",
        Box::new(move || show_project_options(&ui_proj, &state_proj)),
    );
    let ui_unit = ui.clone();
    let state_unit = state.clone();
    add(
        "new-unit",
        Box::new(move || add_project_file(&ui_unit, &state_unit)),
    );
    let ui_addfile = ui.clone();
    let state_addfile = state.clone();
    add(
        "add-file",
        Box::new(move || add_project_file(&ui_addfile, &state_addfile)),
    );
    let ui_rmfile = ui.clone();
    let state_rmfile = state.clone();
    add(
        "remove-file",
        Box::new(move || remove_project_file(&ui_rmfile, &state_rmfile)),
    );

    // View menu toggles: (action name, current value of the field). The field
    // is flipped, persisted and re-applied to every editor.
    let macro_view: &[(&str, bool)] = &[
        ("toggle-word-wrap", state.borrow().config.editor.word_wrap),
        (
            "toggle-whitespace",
            state.borrow().config.editor.show_whitespace,
        ),
    ];
    for (name, current) in macro_view {
        let name_owned = (*name).to_string();
        let ui_v = ui.clone();
        let state_v = state.clone();
        let action = gio::SimpleAction::new_stateful(name, None, &current.to_variant());
        action.connect_change_state(|a, v| {
            if let Some(v) = v {
                a.set_state(v);
            }
        });
        action.connect_activate(move |a, _| {
            let next = !a.state().and_then(|v| v.get::<bool>()).unwrap_or(false);
            a.set_state(&next.to_variant());
            let mut cfg = state_v.borrow().config.editor.clone();
            if name_owned == "toggle-word-wrap" {
                cfg.word_wrap = next;
            } else if name_owned == "toggle-whitespace" {
                cfg.show_whitespace = next;
            }
            state_v.borrow_mut().config.editor = cfg.clone();
            let _ = state_v.borrow().config.save();
            for editor in state_v.borrow().editors.clone() {
                editor.apply_editor_config(&cfg);
            }
            let _ = ui_v;
        });
        group.add_action(&action);
    }

    // --- Debug: finish, stop, watch, evaluate ------------------------------
    let state_finish = state.clone();
    add(
        "debug-finish",
        Box::new(move || {
            if let Some(d) = state_finish.borrow().debugger.as_ref() {
                let _ = d.finish();
            }
        }),
    );

    let state_stop = state.clone();
    add(
        "debug-stop",
        Box::new(move || {
            if let Some(d) = state_stop.borrow().debugger.as_ref() {
                let _ = d.kill();
            }
        }),
    );

    let ui_watch = ui.clone();
    let state_watch = state.clone();
    add(
        "add-watch",
        Box::new(move || show_watch_dialog(&ui_watch, &state_watch)),
    );

    let ui_eval = ui.clone();
    let state_eval = state.clone();
    add(
        "evaluate",
        Box::new(move || show_evaluate_dialog(&ui_eval, &state_eval)),
    );

    // --- Execute: program parameters --------------------------------------
    // Dev-C++'s Execute > Parameters feeds the command line of Console and
    // Win32 GUI projects; the value lives in `options.cmd_line_args`.
    let ui_args = ui.clone();
    let state_args = state.clone();
    add(
        "set-arguments",
        Box::new(move || {
            let current = state_args
                .borrow()
                .project
                .as_ref()
                .map(|p| p.options.cmd_line_args.clone())
                .unwrap_or_default();
            show_arguments_dialog(&ui_args, &state_args, current);
        }),
    );

    // --- View: panel visibility toggles -----------------------------------
    let macro_toggles: &[(&str, PanelToggle)] = &[
        ("toggle-project-manager", |ui, v| ui.side_box.set_visible(v)),
        ("toggle-statusbar", |ui, v| ui.status_row.set_visible(v)),
        ("toggle-output-panel", |ui, v| ui.bottom_box.set_visible(v)),
    ];
    for (name, toggle) in macro_toggles {
        let ui_t = ui.clone();
        let toggle = *toggle;
        let action = gio::SimpleAction::new_stateful(name, None, &true.to_variant());
        action.connect_change_state(|a, v| {
            if let Some(v) = v {
                a.set_state(v);
            }
        });
        action.connect_activate(move |a, _| {
            let next = !a.state().and_then(|v| v.get::<bool>()).unwrap_or(true);
            a.set_state(&next.to_variant());
            toggle(&ui_t, next);
        });
        group.add_action(&action);
    }

    // --- File: Reopen (recent projects) ------------------------------------
    // Dev-C++'s File > Reopen lists the last projects; each entry needs its own
    // action because a plain `append` carries no index.
    let recent = state.borrow().config.recent_projects.clone();
    RECENT_SLOTS.with(|slot| {
        *slot.borrow_mut() = recent.clone();
    });
    // One action per slot, carrying its index as the target: a bare
    // `win.open-recent` shares a single handler across every row, so no row
    // could know which path it meant.
    let registered = RECENT_ACTION_COUNT.with(|count| {
        let previous = count.get();
        for index in 0..previous {
            group.remove_action(&format!("open-recent.{index}"));
        }
        let ui_recent = ui.clone();
        let state_recent = state.clone();
        for index in 0..recent.len() {
            let action = gio::SimpleAction::new(&format!("open-recent.{index}"), None);
            let ui_row = ui_recent.clone();
            let state_row = state_recent.clone();
            action.connect_activate(move |_, _| {
                open_recent_at(&ui_row, &state_row, index);
            });
            group.add_action(&action);
        }
        count.set(recent.len());
        previous
    });
    let _ = registered;
    let ui_reopen_menu = ui.clone();
    let state_reopen_menu = state.clone();
    add(
        "clear-recent",
        Box::new(move || {
            state_reopen_menu
                .borrow_mut()
                .config
                .recent_projects
                .clear();
            let _ = state_reopen_menu.borrow().config.save();
            RECENT_SLOTS.with(|slot| slot.borrow_mut().clear());
            install_menu(&ui_reopen_menu, &state_reopen_menu);
        }),
    );

    ui.window.insert_action_group("win", Some(&group));
}

/// A one-shot action over the active editor (Dev-C++ menu entry).
type EditorAction = fn(&Rc<Editor>);

/// Shows or hides one docked panel from the View menu.
type PanelToggle = fn(&Ui, bool);

thread_local! {
    /// The projects offered in File > Reopen, refreshed whenever the config or
    /// the menu is rebuilt. `gio::Menu` cannot carry user data per item, so the
    /// index of the chosen item is looked up here.
    static RECENT_SLOTS: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };

    /// How many positional `open-recent.<n>` actions this menu registered.
    /// A menu rebuild has to drop the old ones first: `SimpleActionGroup`
    /// replaces an action of the same name but keeps the old item's target,
    /// which would leave a stale entry pointing at a new index.
    static RECENT_ACTION_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Opens the project at slot `index` of the recent list.
///
/// The index comes from the menu item's action target, so the handler does not
/// depend on which row the user saw; a rebuilt menu simply registers more
/// slots.
fn open_recent_at(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>, index: usize) {
    let Some(path) = RECENT_SLOTS.with(|slot| slot.borrow().get(index).cloned()) else {
        panels::set_status(&ui.statusbar, "That project is no longer in the list");
        return;
    };
    open_launch_target(ui, state, &path);
}

fn install_menu(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let menu = gio::Menu::new();

    // --- File --------------------------------------------------------------
    let file_menu = gio::Menu::new();
    file_menu.append(Some("_New Project…"), Some("win.new-project"));
    file_menu.append(Some("_New File"), Some("win.new-file"));
    file_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    file_menu.append(Some("_Open…"), Some("win.open"));
    file_menu.append(Some("_Save"), Some("win.save"));
    file_menu.append(Some("Save _As…"), Some("win.save-as"));
    file_menu.append(Some("Save A_ll"), Some("win.save-all"));
    file_menu.append(Some("_Close"), Some("win.close-tab"));
    file_menu.append(Some("Close All"), Some("win.close-all-tabs"));
    file_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    // Reopen: the last projects, each with its own positional action.
    let recent = RECENT_SLOTS.with(|slot| slot.borrow().clone());
    if recent.is_empty() {
        file_menu.append(Some("Reopen"), None);
    } else {
        let recent_menu = gio::Menu::new();
        for (index, path) in recent.iter().enumerate() {
            recent_menu.append(
                Some(&path.display().to_string()),
                Some(&format!("win.open-recent.{index}")),
            );
        }
        recent_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
        recent_menu.append(Some("_Clear List"), Some("win.clear-recent"));
        file_menu.append_submenu(Some("Re_open"), &recent_menu);
    }
    file_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    file_menu.append(Some("_Quit"), Some("win.quit"));
    menu.append_submenu(Some("_File"), &file_menu);

    // --- Edit --------------------------------------------------------------
    let edit_menu = gio::Menu::new();
    edit_menu.append(Some("_Undo"), Some("win.undo"));
    edit_menu.append(Some("_Redo"), Some("win.redo"));
    edit_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    edit_menu.append(Some("Cu_t"), Some("win.cut"));
    edit_menu.append(Some("_Copy"), Some("win.copy"));
    edit_menu.append(Some("_Paste"), Some("win.paste"));
    edit_menu.append(Some("De_lete"), Some("win.delete-selection"));
    edit_menu.append(Some("Select _All"), Some("win.select-all"));
    edit_menu.append(Some("Select _Line"), Some("win.select-line"));
    edit_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    edit_menu.append(Some("Duplicate _Line"), Some("win.duplicate-line"));
    edit_menu.append(Some("Delete Line"), Some("win.delete-line"));
    edit_menu.append(Some("Move _Up"), Some("win.move-line-up"));
    edit_menu.append(Some("Move Do_wn"), Some("win.move-line-down"));
    edit_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    edit_menu.append(Some("_Comment"), Some("win.comment"));
    edit_menu.append(Some("Uncomm_ent"), Some("win.uncomment"));
    edit_menu.append(Some("Toggle Comme_nt"), Some("win.toggle-comment"));
    edit_menu.append(Some("_Indent"), Some("win.indent"));
    edit_menu.append(Some("Uninde_nt"), Some("win.unindent"));
    edit_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    edit_menu.append(Some("Insert _Date"), Some("win.insert-date"));
    edit_menu.append(Some("Complete _Code"), Some("win.complete"));
    edit_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    // Dev-C++ files these under Edit → Bookmarks (F2 / Shift+F2), and keeps
    // the breakpoint in the Debug menu only.
    edit_menu.append(Some("Toggle _Bookmark"), Some("win.toggle-bookmark"));
    edit_menu.append(Some("Goto _Next Bookmark"), Some("win.edit-goto-bookmark"));
    menu.append_submenu(Some("_Edit"), &edit_menu);

    // --- Search ------------------------------------------------------------
    let search_menu = gio::Menu::new();
    search_menu.append(Some("_Find…"), Some("win.find"));
    search_menu.append(Some("_Replace…"), Some("win.replace"));
    search_menu.append(Some("Find _Next"), Some("win.find-next"));
    search_menu.append(Some("Find _Previous"), Some("win.find-prev"));
    search_menu.append(Some("_Find in Files…"), Some("win.find-in-files"));
    search_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    search_menu.append(Some("_Go to Line…"), Some("win.goto-line"));
    search_menu.append(Some("Go to _Function…"), Some("win.goto-function"));
    menu.append_submenu(Some("_Search"), &search_menu);

    // --- View --------------------------------------------------------------
    let view_menu = gio::Menu::new();
    let font_menu = gio::Menu::new();
    font_menu.append(Some("Font _Larger"), Some("win.font-larger"));
    font_menu.append(Some("Font _Smaller"), Some("win.font-smaller"));
    font_menu.append(Some("_Reset Font"), Some("win.font-reset"));
    view_menu.append_submenu(Some("Editor _Font"), &font_menu);
    view_menu.append(Some("_Word Wrap"), Some("win.toggle-word-wrap"));
    view_menu.append(Some("_Whitespace"), Some("win.toggle-whitespace"));
    view_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    view_menu.append(Some("_Project Manager"), Some("win.toggle-project-manager"));
    view_menu.append(Some("_Output & Debug"), Some("win.toggle-output-panel"));
    view_menu.append(Some("Status _Bar"), Some("win.toggle-statusbar"));
    view_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    // Dev-C++'s View → To-Do opens the panel; the list itself refreshes on
    // demand, because no file watcher tells us a TODO was typed.
    view_menu.append(Some("Refresh _To-Do List"), Some("win.refresh-todo"));
    view_menu.append(Some("Editor Con_figuration…"), Some("win.editor-config"));
    menu.append_submenu(Some("_View"), &view_menu);

    // --- Project -----------------------------------------------------------
    // Dev-C++ keeps unit management under Project; the clone had them
    // scattered between File and the project tree's context menu.
    let project_menu = gio::Menu::new();
    project_menu.append(Some("_New Unit"), Some("win.new-unit"));
    project_menu.append(Some("_Add File to Project…"), Some("win.add-file"));
    project_menu.append(Some("_Remove File from Project"), Some("win.remove-file"));
    project_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    project_menu.append(Some("Project _Options…"), Some("win.project-options"));
    menu.append_submenu(Some("_Project"), &project_menu);

    // --- Execute (Dev-C++ names it Execute; the clone says Build) ----------
    let build_menu = gio::Menu::new();
    build_menu.append(Some("_Compile"), Some("win.build"));
    build_menu.append(Some("Compile and _Run"), Some("win.run"));
    // Dev-C++'s Execute menu also carries Rebuild All, Clean and Syntax
    // Check; they share the build pipeline and differ only in the make
    // target (or, for the check, the compiler invocation).
    build_menu.append(Some("Re_build All"), Some("win.rebuild"));
    build_menu.append(Some("Clean"), Some("win.clean"));
    build_menu.append(Some("S_yntax Check"), Some("win.check"));
    build_menu.append(Some("Jump to _Error"), Some("win.goto-error"));
    build_menu.append(Some("_Parameters…"), Some("win.set-arguments"));
    menu.append_submenu(Some("E_xecute"), &build_menu);

    // --- Debug -------------------------------------------------------------
    let debug_menu = gio::Menu::new();
    debug_menu.append(Some("_Debug"), Some("win.debug"));
    debug_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    debug_menu.append(Some("_Run"), Some("win.debug-run"));
    debug_menu.append(Some("_Continue"), Some("win.debug-continue"));
    debug_menu.append(Some("_Step"), Some("win.debug-step"));
    debug_menu.append(Some("Ne_xt"), Some("win.debug-next"));
    debug_menu.append(Some("_Finish"), Some("win.debug-finish"));
    debug_menu.append(Some("Sto_p"), Some("win.debug-stop"));
    debug_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    debug_menu.append(Some("Toggle _Breakpoint"), Some("win.toggle-breakpoint"));
    debug_menu.append(Some("_Watch Variable…"), Some("win.add-watch"));
    debug_menu.append(Some("_Evaluate…"), Some("win.evaluate"));
    menu.append_submenu(Some("De_bug"), &debug_menu);

    // --- Tools -------------------------------------------------------------
    let tools_menu = gio::Menu::new();
    for tool in &state.borrow().config.tools {
        // Each tool gets its own action, named after the tool name, so the
        // menu can be rebuilt without touching the action group.
        let action_name = format!("win.tool.{}", tool.name);
        tools_menu.append(Some(&tool.name), Some(&action_name));
    }
    if !state.borrow().config.tools.is_empty() {
        tools_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    }
    tools_menu.append(Some("_Compiler Options…"), Some("win.compiler-options"));
    tools_menu.append(Some("_Format Source"), Some("win.format"));
    tools_menu.append(Some("_Toolchain…"), Some("win.tools"));
    tools_menu.append(Some("_Configure Tools…"), Some("win.configure-tools"));
    menu.append_submenu(Some("_Tools"), &tools_menu);

    // --- Help --------------------------------------------------------------
    let help_menu = gio::Menu::new();
    help_menu.append(Some("_About"), Some("win.about"));
    menu.append_submenu(Some("_Help"), &help_menu);

    // GTK4 has no menu model on windows: the menu bar lives in the header bar.
    let menu_bar = gtk::PopoverMenuBar::from_model(Some(&menu));
    let header = gtk::HeaderBar::builder()
        .title_widget(&gtk::Label::new(Some("devcpp")))
        .build();
    header.pack_start(&menu_bar);
    ui.window.set_titlebar(Some(&header));

    let _ = state;
}
fn build_toolbar() -> gtk::Box {
    let toolbar = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(4)
        .margin_top(4)
        .margin_bottom(4)
        .margin_start(4)
        .margin_end(4)
        .build();

    let button = |icon: &str, tooltip: &str, action: &str| {
        let button = gtk::Button::from_icon_name(icon);
        button.set_tooltip_text(Some(tooltip));
        button.set_action_name(Some(action));
        button
    };

    toolbar.append(&button("document-new", "New project", "win.new-project"));
    toolbar.append(&button("document-open", "Open project", "win.open"));
    toolbar.append(&button("document-save", "Save", "win.save"));
    toolbar.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    toolbar.append(&button("media-record", "Compile", "win.build"));
    toolbar.append(&button("system-run", "Compile and run", "win.run"));
    toolbar.append(&button("debug-run", "Debug", "win.debug"));
    toolbar
}

/// Opens the file that the user double-clicks in the project tree.
fn install_project_tree(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let ui_tree = Rc::clone(ui);
    let state_tree = Rc::clone(state);
    ui.project_panel
        .view
        .connect_row_activated(move |_, path, _column| {
            let Some(name) = panels::row_path(&ui_tree.project_panel.view, path) else {
                return;
            };
            let base = state_tree
                .borrow()
                .project
                .as_ref()
                .map_or_else(|| PathBuf::from("."), |p| p.directory());
            let candidate = if name.is_absolute() {
                name
            } else {
                base.join(name)
            };
            if candidate.is_file() {
                open_file(&ui_tree, &state_tree, &candidate);
            }
        });
    // To-Do list: a click opens the file and moves the caret to the marker,
    // like Dev-C++'s To-Do tab.
    let ui_todo = Rc::clone(ui);
    let state_todo = Rc::clone(state);
    ui.todo_panel
        .view
        .connect_row_activated(move |_view, path, _| {
            // `row_activated` hands a tree path of digits, e.g. "0" or "3".
            let Some(index) = path.indices().first().map(|index| *index as usize) else {
                return;
            };
            let Some((file, line)) = ui_todo.todo_panel.target_at(index) else {
                return;
            };
            open_file(&ui_todo, &state_todo, &file);
            if let Some(editor) = current_editor(&ui_todo, &state_todo) {
                editor.goto_line(line);
            }
        });
}

fn install_mouse_gestures(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    // Compiler output: click a diagnostic to jump to it, like Dev-C++.
    let ui_output = Rc::clone(ui);
    let state_output = Rc::clone(state);
    let click = gtk::GestureClick::new();
    click.connect_released(move |_, _, x, y| {
        let panel = &ui_output.output_panel;
        let (bx, by) =
            panel
                .view
                .window_to_buffer_coords(gtk::TextWindowType::Text, x as i32, y as i32);
        if let Some(iter) = panel.view.iter_at_location(bx, by) {
            if let Some(diagnostic) = panel.diagnostic_at_line(iter.line()) {
                jump_to_diagnostic(&ui_output, &state_output, &diagnostic);
            }
        }
    });
    ui.output_panel.view.add_controller(click);

    let ui_click = Rc::clone(ui);
    let controller = gtk::GestureClick::new();
    controller.set_button(gdk::BUTTON_SECONDARY);
    controller.connect_pressed(move |_, _, x, y| {
        show_context_menu(&ui_click, x, y);
    });
    ui.window.add_controller(controller);
}

fn current_editor(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) -> Option<Rc<Editor>> {
    let page = ui.notebook.current_page()?;
    let index = page as usize;
    let app_state = state.borrow();
    app_state.editors.get(index).cloned()
}

/// Wires an editor's caret moves into the status bar's position field.
///
/// Dev-C++ shows `Line: X Col: Y`; the editor never knows the label, so the
/// hook is registered here, once per tab.
fn attach_cursor_field(editor: &Rc<Editor>, ui: &Rc<Ui>) {
    let field = ui.cursor_field.clone();
    // Paint the position before the first caret move, otherwise a freshly
    // opened tab shows an empty field until the user types.
    let line = editor.cursor_line();
    let column = editor.cursor_column();
    field.set_text(&format!("Line: {line} Col: {column}"));
    editor.on_cursor_moved(move |line, column| {
        field.set_text(&format!("Line: {line} Col: {column}"));
    });
}

/// Opens `path` in the editor, reusing an already open tab.
fn open_file(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>, path: &Path) {
    let index = Rc::clone(&state.borrow().index);
    let editor = Editor::new(path, index);
    attach_cursor_field(&editor, ui);
    editor.apply_language();
    let cfg = state.borrow().config.editor.clone();
    editor.apply_editor_config(&cfg);
    // A file already open in another tab is focused instead of duplicated.
    let existing = {
        let app_state = state.borrow();
        app_state
            .editors
            .iter()
            .position(|e| *e.path.borrow() == path)
    };
    if let Some(index) = existing {
        ui.notebook.set_current_page(Some(index as u32));
        state.borrow().editors[index].view.grab_focus();
        return;
    }
    let title = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "untitled".to_string());
    let page = ui
        .notebook
        .append_page(&editor.widget, Some(&gtk::Label::new(Some(&title))));
    ui.notebook.set_current_page(Some(page));
    state.borrow_mut().editors.push(editor);
    if let Some(editor) = current_editor(ui, state) {
        editor.view.grab_focus();
    }
}

/// Opens a new in-memory editor tab, like Dev-C++'s "New Source" before the
/// first save. The path is empty until Save As picks one.
fn open_new_editor(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let index = Rc::clone(&state.borrow().index);
    let editor = Editor::new(Path::new(""), index);
    attach_cursor_field(&editor, ui);
    {
        let cfg = state.borrow().config.editor.clone();
        editor.apply_editor_config(&cfg);
    }
    let page = ui
        .notebook
        .append_page(&editor.widget, Some(&gtk::Label::new(Some("untitled"))));
    ui.notebook.set_current_page(Some(page));
    state.borrow_mut().editors.push(editor);
    editor_focus(ui, state);
}

/// Moves keyboard focus into the current editor, so toolbar buttons never
/// swallow typing (e.g. Space activating a button).
fn editor_focus(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    if let Some(editor) = current_editor(ui, state) {
        editor.view.grab_focus();
    }
}

fn jump_to_diagnostic(
    ui: &Rc<Ui>,
    state: &Rc<RefCell<AppState>>,
    diag: &devcpp_core::diagnostics::Diagnostic,
) {
    let Some(file) = diag.file.clone() else {
        return;
    };
    let line = diag.line.unwrap_or(1);
    let path = if file.is_absolute() {
        file.clone()
    } else {
        let base = state
            .borrow()
            .project
            .as_ref()
            .map_or_else(|| PathBuf::from("."), |p| p.directory());
        base.join(&file)
    };
    // Find an already open editor for this file.
    let existing = {
        let app_state = state.borrow();
        app_state
            .editors
            .iter()
            .position(|e| *e.path.borrow() == path)
    };
    if let Some(index) = existing {
        let editor = state.borrow().editors[index].clone();
        editor.goto_line(line);
        ui.notebook.set_current_page(Some(index as u32));
        panels::set_status(
            &ui.statusbar,
            &format!("Jumped to {}:{line}", file.display()),
        );
        return;
    }
    open_file(ui, state, &path);
    if let Some(editor) = current_editor(ui, state) {
        editor.goto_line(line);
    }
    panels::set_status(
        &ui.statusbar,
        &format!("Jumped to {}:{line}", file.display()),
    );
}

/// Jumps to the first error of the last build, like Dev-C++'s "jump to next
/// error" button.
fn goto_first_error(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(diag) = ui.output_panel.diagnostic(0) else {
        panels::set_status(&ui.statusbar, "No errors to jump to");
        return;
    };
    jump_to_diagnostic(ui, state, &diag);
}

/// Starts the debugger session and polls its events.
fn start_debugger(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) -> Result<(), String> {
    let Some(project) = state.borrow().project.clone() else {
        return Err("Open or create a project first.".to_string());
    };
    let gdb = state.borrow().toolchain.debugger.command.clone();
    let debugger = Debugger::start(&gdb).map_err(|e| e.to_string())?;
    let exe = project.executable_path();
    debugger.load_program(&exe).map_err(|e| e.to_string())?;
    ui.debug_panel.append(&format!("Loaded {}", exe.display()));
    state.borrow_mut().debugger = Some(debugger);
    Ok(())
}

/// Polls the debugger and refreshes the debug panels.
fn poll_debugger(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let ui_clone = Rc::clone(ui);
    let state_clone = Rc::clone(state);
    glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
        let events: Vec<_> = {
            let app_state = state_clone.borrow();
            app_state
                .debugger
                .as_ref()
                .map(|d| d.try_recv().into_iter().collect::<Vec<_>>())
                .unwrap_or_default()
        };
        for event in &events {
            ui_clone.debug_panel.handle_event(event);
        }
        glib::ControlFlow::Continue
    });
}

/// Starts a build job and pipes it into the output panel.
///
/// Compile, Compile and Run, Rebuild All, Clean and Syntax Check share
/// this shape; they differ only in the run mode and the status line they
/// show while the job runs.
fn start_build(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>, mode: RunMode, running: &str) {
    let Some(project) = state.borrow().project.clone() else {
        panels::show_error(&ui.window, "No project", "Open or create a project first.");
        return;
    };
    ui.output_panel.clear();
    panels::set_status(&ui.statusbar, running);
    let job = match build::start(&project, mode) {
        Ok(job) => job,
        Err(e) => {
            panels::show_error(&ui.window, "Build failed", &e.to_string());
            return;
        }
    };
    state.borrow_mut().build_job = Some(job);
    poll_build(ui, state);
}

fn build_project_now(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    start_build(ui, state, RunMode::BuildOnly, "Compiling…");
}

fn rebuild_project_now(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    start_build(ui, state, RunMode::Rebuild, "Rebuilding…");
}

fn clean_project_now(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    start_build(ui, state, RunMode::Clean, "Cleaning…");
}

/// Checks the syntax of the active unit without linking, like Dev-C++'s
/// Syntax Check.
fn syntax_check_now(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    start_build(ui, state, RunMode::SyntaxCheck, "Checking syntax…");
}

fn poll_build(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let ui_clone = Rc::clone(ui);
    let state_clone = Rc::clone(state);
    glib::timeout_add_local(std::time::Duration::from_millis(60), move || {
        let job = state_clone.borrow_mut().build_job.take();
        let Some(job) = job else {
            return glib::ControlFlow::Break;
        };
        let mut finished = false;
        let mut success = false;
        while let Some(message) = job.try_recv() {
            match message {
                BuildMessage::Line(line) => ui_clone.output_panel.append(&line),
                BuildMessage::Diagnostic(diag) => ui_clone.output_panel.add_diagnostic(&diag),
                BuildMessage::Error(e) => ui_clone.output_panel.append(&format!("error: {e}")),
                BuildMessage::Finished(ok) => {
                    success = ok;
                    finished = true;
                }
                BuildMessage::Phase(phase) => match phase {
                    build::BuildPhase::Preparing => {}
                    build::BuildPhase::Compiling => {
                        panels::set_status(&ui_clone.statusbar, "Compiling…");
                    }
                    build::BuildPhase::Running => {
                        panels::set_status(&ui_clone.statusbar, "Running…");
                    }
                    build::BuildPhase::Finished => {}
                },
            }
        }
        if finished {
            let summary = ui_clone.output_panel.summary();
            let text = if success {
                match &summary {
                    Some(tally) => format!("Build succeeded — {tally}"),
                    None => "Build succeeded".to_string(),
                }
            } else {
                match &summary {
                    Some(tally) => format!("Build failed — {tally}"),
                    None => "Build failed".to_string(),
                }
            };
            panels::set_status(&ui_clone.statusbar, &text);
            ui_clone.output_panel.append(&text);
            return glib::ControlFlow::Break;
        }
        state_clone.borrow_mut().build_job = Some(job);
        glib::ControlFlow::Continue
    });
}

fn run_project_now(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    start_build(ui, state, RunMode::BuildAndRun, "Compiling…");
}

fn debug_project_now(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    match start_debugger(ui, state) {
        Ok(()) => {
            panels::set_status(&ui.statusbar, "Debugger ready");
            poll_debugger(ui, state);
        }
        Err(message) => panels::show_error(&ui.window, "Cannot start the debugger", &message),
    }
}

fn toggle_breakpoint(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(editor) = current_editor(ui, state) else {
        return;
    };
    let line = editor.cursor_line();
    let path = editor.path.borrow().clone();
    let app_state = state.borrow_mut();
    let Some(debugger) = app_state.debugger.as_ref() else {
        panels::set_status(&ui.statusbar, "Start the debugger first");
        return;
    };
    match debugger.set_breakpoint(&path, line) {
        Ok(number) => {
            ui.debug_panel
                .append(&format!("Breakpoint {number} at {}:{line}", path.display()));
            panels::set_status(&ui.statusbar, &format!("Breakpoint {number} set"));
        }
        Err(e) => panels::show_error(&ui.window, "Cannot set breakpoint", &e.to_string()),
    }
}

/// Shows a folder chooser that fills `entry`, since GTK4 has no inline
/// folder button widget.
fn choose_folder_for(entry: &gtk::Entry, parent: &gtk::ApplicationWindow) {
    let dialog = gtk::FileChooserNative::builder()
        .title("Choose the project folder")
        .action(gtk::FileChooserAction::SelectFolder)
        .accept_label("Choose")
        .transient_for(parent)
        .modal(true)
        .build();
    let entry = entry.clone();
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            if let Some(folder) = dialog.file().and_then(|f| f.path()) {
                if let Ok(text) = folder.into_os_string().into_string() {
                    entry.set_text(&text);
                }
            }
        }
        dialog.destroy();
    });
    dialog.show();
}

/// The "New Project" wizard: name, template and target folder, like the
/// Dev-C++ "New Project" dialog.
fn show_new_project_wizard(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let dialog = gtk::Window::builder()
        .title("New Project")
        .modal(true)
        .transient_for(&ui.window)
        .default_width(460)
        .resizable(false)
        .build();

    let grid = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();

    // Project name.
    grid.append(&gtk::Label::new(Some("Project name")));
    let name_entry = gtk::Entry::builder()
        .activates_default(true)
        .placeholder_text("my-project")
        .build();
    grid.append(&name_entry);

    // Template picker with live description.
    grid.append(&gtk::Label::new(Some("Project type")));
    let template_choice = gtk::ComboBoxText::new();
    for template in templates::TEMPLATES {
        template_choice.append_text(template.name);
    }
    template_choice.set_active(Some(0));
    grid.append(&template_choice);

    let description = gtk::Label::new(Some(templates::TEMPLATES[0].description));
    description.set_xalign(0.0);
    description.set_wrap(true);
    grid.append(&description);

    let label_for_description = description.clone();
    template_choice.connect_changed(move |choice| {
        if let Some(index) = choice.active() {
            if let Some(template) = templates::TEMPLATES.get(index as usize) {
                label_for_description.set_text(template.description);
            }
        }
    });

    // Target folder: an entry filled by a native folder chooser.
    grid.append(&gtk::Label::new(Some("Location")));
    // Prefilled with ~/projects: the folder Dev-C++ suggests for new work, so
    // "Create" works with the first keystroke instead of an empty-field error.
    let default_location = std::env::var("HOME")
        .map(|home| Path::new(&home).join("projects"))
        .unwrap_or_else(|_| PathBuf::from("projects"));
    let folder_entry = gtk::Entry::builder()
        .placeholder_text("~/projects")
        .text(default_location.display().to_string())
        .build();
    grid.append(&folder_entry);
    let folder_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(6)
        .build();
    folder_entry.set_hexpand(true);
    folder_row.append(&folder_entry);
    let browse = gtk::Button::with_label("Browse…");
    let entry_for_browse = folder_entry.clone();
    let window_for_browse = ui.window.clone();
    browse.connect_clicked(move |_| {
        choose_folder_for(&entry_for_browse, &window_for_browse);
    });
    folder_row.append(&browse);
    grid.append(&folder_row);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    let header = gtk::HeaderBar::builder().build();
    let cancel = gtk::Button::with_label("Cancel");
    let create = gtk::Button::with_label("Create");
    create.add_css_class("suggested-action");
    header.pack_start(&cancel);
    header.pack_end(&create);
    dialog.set_titlebar(Some(&header));
    content.append(&grid);
    dialog.set_child(Some(&content));

    // Escape closes the wizard, like any dialog.
    let dialog_escape = dialog.clone();
    let escape = gtk::EventControllerKey::new();
    escape.connect_key_pressed(move |_, keyval, _, _| {
        if keyval == gdk::Key::Escape {
            dialog_escape.close();
            gtk::glib::Propagation::Stop
        } else {
            gtk::glib::Propagation::Proceed
        }
    });
    dialog.add_controller(escape);

    let dialog_cancel = dialog.clone();
    cancel.connect_clicked(move |_| dialog_cancel.close());
    let dialog_create = dialog.clone();
    let name_create = name_entry.clone();
    let choice_create = template_choice.clone();
    let folder_create = folder_entry.clone();
    let ui_create = Rc::clone(ui);
    let state_create = Rc::clone(state);
    let create_trigger = {
        let ui_create = Rc::clone(&ui_create);
        let state_create = Rc::clone(&state_create);
        let dialog_create = dialog_create.clone();
        let name_create = name_create.clone();
        let choice_create = choice_create.clone();
        let folder_create = folder_create.clone();
        move || {
            create_project_from_wizard(
                &ui_create,
                &state_create,
                &dialog_create,
                &name_create,
                &choice_create,
                &folder_create,
            );
        }
    };
    create.connect_clicked({
        let trigger = create_trigger.clone();
        move |_| trigger()
    });
    name_entry.connect_activate(move |_| create_trigger());

    dialog.present();
}

/// Validates the wizard fields, creates the project and opens it.
fn create_project_from_wizard(
    ui: &Rc<Ui>,
    state: &Rc<RefCell<AppState>>,
    dialog: &gtk::Window,
    name_entry: &gtk::Entry,
    template_choice: &gtk::ComboBoxText,
    folder_entry: &gtk::Entry,
) {
    let name = name_entry.text().trim().to_string();
    if name.is_empty() {
        panels::show_error(&ui.window, "Invalid name", "The project name is empty.");
        return;
    }
    if name.contains('/') || name.contains('\\') {
        panels::show_error(
            &ui.window,
            "Invalid name",
            "The project name may not contain path separators.",
        );
        return;
    }
    let folder_text = folder_entry.text().trim().to_string();
    if folder_text.is_empty() {
        panels::show_error(
            &ui.window,
            "No location",
            "Choose a folder for the project.",
        );
        return;
    }
    let folder = PathBuf::from(folder_text);
    let index = template_choice.active().unwrap_or(0) as usize;
    let Some(template) = templates::TEMPLATES.get(index) else {
        panels::show_error(&ui.window, "No template", "The chosen template is unknown.");
        return;
    };
    match templates::create(template, &name, &folder) {
        Ok(dev_path) => match Project::load(&dev_path) {
            Ok(project) => {
                ui.project_panel.set_project(&project);
                let symbol_index = index_for(&project);
                ui.class_panel.set_index(&symbol_index);
                *state.borrow_mut().index.borrow_mut() = symbol_index;
                state.borrow_mut().project = Some(project);
                refresh_todo(ui, state);
                remember_project(ui, state, &dev_path);
                panels::set_status(&ui.statusbar, "Project created");
                dialog.close();
                open_project_sources(ui, state);
            }
            Err(e) => {
                panels::show_error(&ui.window, "Cannot open project", &e.to_string());
            }
        },
        Err(e) => {
            panels::show_error(&ui.window, "Cannot create project", &e.to_string());
        }
    }
}

/// Closes the still-empty startup tabs once real files take over.
///
/// The window starts with one untitled tab so typing always lands in an
/// editor; without this, opening a project would leave a dead tab behind.
fn discard_scratch_tabs(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let scratch: Vec<usize> = {
        let app_state = state.borrow();
        app_state
            .editors
            .iter()
            .enumerate()
            .filter(|(_, editor)| {
                editor.path.borrow().as_os_str().is_empty()
                    && !*editor.modified.borrow()
                    && editor.text().is_empty()
            })
            .map(|(index, _)| index)
            .collect()
    };
    // Highest index first, so the remaining indices stay valid.
    for index in scratch.into_iter().rev() {
        state.borrow_mut().editors.remove(index);
        ui.notebook.remove_page(Some(index as u32));
    }
}

/// Opens every source unit of the current project, like Dev-C++ does after
/// creating a project.
fn open_project_sources(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let units: Vec<PathBuf> = match state.borrow().project.as_ref() {
        Some(project) => project
            .units
            .iter()
            .map(|u| u.absolute_path(&project.directory()))
            .collect(),
        None => return,
    };
    for path in units {
        open_file(ui, state, &path);
    }
    // The startup tab exists only to catch typing before a project is open;
    // real files take its place now.
    discard_scratch_tabs(ui, state);
}

fn action_new_file_now(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    {
        let dialog = gtk::FileChooserNative::builder()
            .title("New file")
            .action(gtk::FileChooserAction::Save)
            .accept_label("Create")
            .transient_for(&ui.window)
            .modal(true)
            .build();
        let ui = Rc::clone(ui);
        let state = Rc::clone(state);
        dialog.connect_response(move |dialog, response| {
            if response == gtk::ResponseType::Accept {
                if let Some(path) = dialog.file().and_then(|f| f.path()) {
                    if !path.exists() {
                        if let Some(parent) = path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        if let Err(e) = std::fs::write(&path, "") {
                            panels::show_error(&ui.window, "Cannot create file", &e.to_string());
                            dialog.destroy();
                            return;
                        }
                    }
                    open_file(&ui, &state, &path);
                }
            }
            dialog.destroy();
        });
        dialog.show();
    }
}

fn action_open_now(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    {
        let dialog = gtk::FileChooserNative::builder()
            .title("Open project or file")
            .action(gtk::FileChooserAction::Open)
            .transient_for(&ui.window)
            .modal(true)
            .build();
        let ui = Rc::clone(ui);
        let state = Rc::clone(state);
        dialog.connect_response(move |dialog, response| {
            if response == gtk::ResponseType::Accept {
                if let Some(path) = dialog.file().and_then(|f| f.path()) {
                    if path.extension().is_some_and(|e| e == "dev") {
                        match Project::load(&path) {
                            Ok(project) => {
                                ui.project_panel.set_project(&project);
                                let index = index_for(&project);
                                ui.class_panel.set_index(&index);
                                *state.borrow_mut().index.borrow_mut() = index;
                                state.borrow_mut().project = Some(project);
                                refresh_todo(&ui, &state);
                                remember_project(&ui, &state, &path);
                                panels::set_status(&ui.statusbar, "Project opened");
                                open_project_sources(&ui, &state);
                            }
                            Err(e) => {
                                panels::show_error(
                                    &ui.window,
                                    "Cannot open project",
                                    &e.to_string(),
                                );
                            }
                        }
                    } else {
                        open_file(&ui, &state, &path);
                    }
                }
            }
            dialog.destroy();
        });
        dialog.show();
    }
}

fn action_save_now(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    {
        if let Some(editor) = current_editor(ui, state) {
            // An unnamed file (the startup tab, or Ctrl+N) needs a name first:
            // Dev-C++ prompts instead of failing, and so does devcpp.
            if editor.path.borrow().as_os_str().is_empty() {
                action_save_as_now(ui, state);
                return;
            }
            if let Err(e) = editor.save() {
                panels::show_error(&ui.window, "Cannot save", &e.to_string());
            } else {
                panels::set_status(&ui.statusbar, "File saved");
            }
            // The IDE's settings and tools live in the same config file the
            // user just edited, so a save flushes them too. Without this the
            // Tool Manager would silently drop registrations on exit.
            if let Err(e) = state.borrow().config.save() {
                panels::show_error(&ui.window, "Cannot save settings", &e.to_string());
            }
        }
        if let Some(project) = state.borrow().project.as_ref() {
            if let Err(e) = project.save() {
                panels::show_error(&ui.window, "Cannot save project", &e.to_string());
            }
        }
    }
}

fn action_save_as_now(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(page) = ui.notebook.current_page() else {
        return;
    };
    let existing = {
        let app_state = state.borrow();
        app_state
            .editors
            .get(page as usize)
            .map(|e| e.path.borrow().clone())
    };
    let dialog = gtk::FileChooserNative::builder()
        .title("Save as")
        .action(gtk::FileChooserAction::Save)
        .transient_for(&ui.window)
        .modal(true)
        .build();
    if let Some(existing) = existing.filter(|p| !p.as_os_str().is_empty()) {
        let _ = dialog.set_file(&gio::File::for_path(&existing));
    }
    let ui = Rc::clone(ui);
    let state = Rc::clone(state);
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            if let Some(path) = dialog.file().and_then(|f| f.path()) {
                let editor = {
                    let app_state = state.borrow();
                    app_state.editors.get(page as usize).cloned()
                };
                if let Some(editor) = editor {
                    match editor.save_to(&path) {
                        Ok(()) => {
                            let title = path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| "untitled".to_string());
                            ui.notebook.set_tab_label(
                                &editor.widget,
                                Some(&gtk::Label::new(Some(&title))),
                            );
                            editor.apply_language();
                            panels::set_status(&ui.statusbar, "File saved");
                        }
                        Err(e) => panels::show_error(&ui.window, "Cannot save", &e.to_string()),
                    }
                }
            }
        }
        dialog.destroy();
    });
    dialog.show();
}

fn index_for(project: &Project) -> SymbolIndex {
    let files: Vec<PathBuf> = project
        .units
        .iter()
        .map(|u| u.absolute_path(&project.directory()))
        .collect();
    SymbolIndex::build(&files)
}

/// Scans the project's units for to-do markers, in file order.
///
/// Dev-C++ refreshes this list when a project opens and on demand; a unit
/// that cannot be read is skipped — a missing permission must not blank the
/// whole list.
fn todo_entries(project: &Project) -> Vec<devcpp_core::todo::Entry> {
    project
        .units
        .iter()
        .flat_map(|unit| {
            let path = unit.absolute_path(&project.directory());
            let text = std::fs::read_to_string(&path).ok()?;
            Some(devcpp_core::todo::scan(&path, &text))
        })
        .flatten()
        .collect()
}

/// Rebuilds the To-Do panel from the current project.
fn refresh_todo(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let entries = state
        .borrow()
        .project
        .as_ref()
        .map(todo_entries)
        .unwrap_or_default();
    ui.todo_panel.set_entries(&entries);
    if entries.is_empty() {
        panels::set_status(&ui.statusbar, "No to-do markers in this project");
    } else {
        panels::set_status(&ui.statusbar, &format!("{} to-do marker(s)", entries.len()));
    }
}

/// Refreshes the Tool Manager list from the current tool set.
type ToolListRefresher = Rc<dyn Fn(&[devcpp_core::tools::ToolEntry])>;

/// Formats the active editor buffer with the configured formatter.
///
/// Dev-C++ ships AStyle and would fail the action when it is missing; here the
/// first installed formatter is used instead (`clang-format`, then `astyle`),
/// so the menu item works on stock Arch and Fedora alike. A buffer that the
/// formatter rejects (usually a syntax error) keeps its text — formatting must
/// never lose source.
fn format_current_file(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(editor) = current_editor(ui, state) else {
        return;
    };
    let preferred = state.borrow().config.build.formatter.clone();
    let Some(style) = devcpp_core::format::detect(&preferred) else {
        panels::show_error(
            &ui.window,
            "No formatter",
            "Install clang-format or astyle to format source.",
        );
        return;
    };
    let source = editor.text();
    match devcpp_core::format::format_source(&source, style) {
        Ok(formatted) if formatted != source => {
            editor.set_text(&formatted);
            editor.save().ok();
            panels::set_status(
                &ui.statusbar,
                &format!("Formatted with {}", style.command()),
            );
        }
        Ok(_) => panels::set_status(&ui.statusbar, "Already formatted"),
        Err(devcpp_core::format::FormatError::NotFound(tool)) => {
            panels::show_error(&ui.window, "Formatter missing", &tool)
        }
        Err(devcpp_core::format::FormatError::Failed(message)) => {
            panels::show_error(&ui.window, "Formatter rejected the source", &message)
        }
        Err(e) => panels::show_error(&ui.window, "Format failed", &e.to_string()),
    }
}

/// Increases / decreases the editor font, or resets it to the default.
///
/// Dev-C++ `Source/TDevCustomMainForm.pas` exposes "insert font", "delete
/// font" and "reset font" in the editor options; the clone keeps the same
/// step (1 pt per press, floor 6, ceiling 48) and persists via config save.
fn adjust_font(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>, delta: Option<i16>) {
    let editors = {
        let mut app_state = state.borrow_mut();
        let current = app_state.config.editor.font_size;
        let next = match delta {
            Some(delta) => (current as i16 + delta).clamp(6, 48) as u16,
            None => devcpp_core::config::EditorConfig::default().font_size,
        };
        app_state.config.editor.font_size = next;
        app_state.editors.clone()
    };
    let cfg = state.borrow().config.editor.clone();
    for editor in &editors {
        editor.apply_editor_config(&cfg);
    }
    if let Err(e) = state.borrow().config.save() {
        panels::show_error(&ui.window, "Cannot save settings", &e.to_string());
        return;
    }
    panels::set_status(&ui.statusbar, &format!("Font {} pt", cfg.font_size));
}

/// Runs a registered external tool against the current project and editor.
///
/// Output goes to the Compiler Output panel, like Dev-C++ pipes the tool
/// output into the log; a tool that writes to a terminal is expected to have
/// `show_console` set, in which case Dev-C++ opens a console window.
fn run_tool(name: &str, ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let (tool, ctx) = {
        let app_state = state.borrow();
        let Some(tool) = app_state
            .config
            .tools
            .iter()
            .find(|t| t.name == name)
            .cloned()
        else {
            panels::show_error(&ui.window, "Unknown tool", name);
            return;
        };
        let ctx = tool_context(&app_state);
        (tool, ctx)
    };
    if tool.show_console {
        // Dev-C++ opens a console window for such tools; the clone launches
        // a terminal so the user sees interactive output.
        let cmd = format!("{} {}", tool.command, tool.expand_args(&ctx));
        let child = std::process::Command::new("x-terminal-emulator")
            .arg("-e")
            .arg(cmd)
            .spawn();
        if let Err(e) = child {
            panels::show_error(&ui.window, "Cannot open a console", &e.to_string());
            return;
        }
        return;
    }
    panels::set_status(&ui.statusbar, &format!("Running {name}…"));
    ui.output_panel.clear();
    ui.output_panel
        .append(&format!("$ {} {}\n", tool.command, tool.expand_args(&ctx)));
    let manager = devcpp_core::tools::ToolManager {
        tools: vec![tool.clone()],
    };
    match manager.run(name, &ctx) {
        Ok(out) => {
            if !out.stdout.is_empty() {
                ui.output_panel.append(&out.stdout);
            }
            if !out.stderr.is_empty() {
                ui.output_panel.append(&out.stderr);
            }
            let status = if out.success { "done" } else { "failed" };
            panels::set_status(&ui.statusbar, &format!("Tool {name} {status}"));
        }
        Err(e) => panels::show_error(&ui.window, "Tool failed", &e.to_string()),
    }
}

/// Builds the placeholder context from the live app state.
fn tool_context(state: &AppState) -> devcpp_core::tools::ToolContext {
    let project = state.project.as_ref();
    let active_file = state
        .editors
        .first()
        .map(|e| e.path.borrow().clone())
        .unwrap_or_default();
    devcpp_core::tools::ToolContext {
        project_dir: project
            .map(|p| p.directory())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default()),
        project_file: project.map(|p| p.file_name.clone()).unwrap_or_default(),
        active_file,
        compiler: state.config.build.c_compiler.clone(),
        cpp_compiler: state.config.build.cpp_compiler.clone(),
        debugger: state.config.build.debugger.clone(),
    }
}

/// The Tool Manager editor: add, edit and remove tools, then save to config.
///
/// Dev-C++ `Source/ToolEditFrm.pas` is the reference UI; this is the same
/// data model (name, executable, arguments, working directory, console)
/// driven through a compact GTK4 form.
fn show_tool_configurator(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .build();
    let add_button = gtk::Button::with_label("Add");
    let edit_button = gtk::Button::with_label("Edit");
    let remove_button = gtk::Button::with_label("Remove");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(6)
        .build();
    buttons.append(&add_button);
    buttons.append(&edit_button);
    buttons.append(&remove_button);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(8)
        .margin_end(8)
        .build();
    content.append(&list);
    content.append(&buttons);

    let dialog = gtk::Dialog::builder()
        .title("Configure Tools")
        .transient_for(&ui.window)
        .modal(true)
        .child(&content)
        .build();
    dialog.add_button("Close", gtk::ResponseType::Close);

    // Shared list refiller: every handler rebuilds the list after a change.
    let refresh: ToolListRefresher = {
        let list = list.clone();
        Rc::new(move |tools: &[devcpp_core::tools::ToolEntry]| {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            for tool in tools {
                let label = gtk::Label::new(Some(&format!(
                    "{} — {} {}",
                    tool.name, tool.command, tool.args
                )));
                label.set_xalign(0.0);
                list.append(&label);
            }
        })
    };
    refresh(&state.borrow().config.tools);

    let state_add = state.clone();
    let ui_add = ui.clone();
    let dialog_add = dialog.clone();
    let refresh_add = Rc::clone(&refresh);
    add_button.connect_clicked(move |_| {
        show_tool_editor(None, &ui_add, &state_add, &dialog_add, refresh_add.clone());
    });

    let ui_edit = ui.clone();
    let state_edit = state.clone();
    let dialog_edit = dialog.clone();
    let list_edit = list.clone();
    let refresh_edit = Rc::clone(&refresh);
    edit_button.connect_clicked(move |_| {
        let Some(row) = list_edit.selected_row() else {
            return;
        };
        let tools = state_edit.borrow().config.tools.clone();
        let Some(tool) = tools.get(row.index().max(0) as usize).cloned() else {
            return;
        };
        show_tool_editor(
            Some(tool),
            &ui_edit,
            &state_edit,
            &dialog_edit,
            refresh_edit.clone(),
        );
    });

    let ui_remove = ui.clone();
    let state_remove = state.clone();
    let list_remove = list.clone();
    let refresh_remove = Rc::clone(&refresh);
    remove_button.connect_clicked(move |_| {
        let Some(row) = list_remove.selected_row() else {
            return;
        };
        let tools = state_remove.borrow().config.tools.clone();
        let Some(tool) = tools.get(row.index().max(0) as usize).cloned() else {
            return;
        };
        state_remove
            .borrow_mut()
            .config
            .tools
            .retain(|t| t.name != tool.name);
        if let Err(e) = state_remove.borrow().config.save() {
            panels::show_error(&ui_remove.window, "Cannot save settings", &e.to_string());
            return;
        }
        refresh_remove(&state_remove.borrow().config.tools);
        // The Tools menu lists the config, so it is rebuilt after a change.
        install_menu(&ui_remove, &state_remove);
    });

    dialog.connect_response(move |dialog, _| dialog.destroy());
    dialog.show();
}

/// Field-level editor for one tool; `None` means "new tool".
fn show_tool_editor(
    existing: Option<devcpp_core::tools::ToolEntry>,
    ui: &Rc<Ui>,
    state: &Rc<RefCell<AppState>>,
    parent: &gtk::Dialog,
    refresh: ToolListRefresher,
) {
    let name_entry = gtk::Entry::builder().placeholder_text("Tool name").build();
    let command_entry = gtk::Entry::builder().placeholder_text("executable").build();
    let args_entry = gtk::Entry::builder()
        .placeholder_text("arguments, e.g. -i %FILE%")
        .build();
    let dir_entry = gtk::Entry::builder()
        .placeholder_text("working directory (blank = project dir)")
        .build();
    let console_check = gtk::CheckButton::with_label("Show console window");
    if let Some(tool) = &existing {
        name_entry.set_text(&tool.name);
        command_entry.set_text(&tool.command);
        args_entry.set_text(&tool.args);
        dir_entry.set_text(&tool.working_dir);
        console_check.set_active(tool.show_console);
    }
    let grid = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(8)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(8)
        .margin_end(8)
        .build();
    let labels = ["Name", "Command", "Arguments", "Directory"];
    for (i, label) in labels.iter().enumerate() {
        grid.attach(&gtk::Label::new(Some(label)), 0, i as i32, 1, 1);
    }
    grid.attach(&name_entry, 1, 0, 1, 1);
    grid.attach(&command_entry, 1, 1, 1, 1);
    grid.attach(&args_entry, 1, 2, 1, 1);
    grid.attach(&dir_entry, 1, 3, 1, 1);
    grid.attach(&console_check, 1, 4, 1, 1);

    let form = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .build();
    form.append(&grid);
    let hint = gtk::Label::new(Some(
        "Placeholders: %FILE% %PROJECT% %PROJECTFILE% %COMPILER% %CPPCOMPILER% %DEBUGGER%",
    ));
    hint.set_xalign(0.0);
    form.append(&hint);

    let editor_dialog = gtk::Dialog::builder()
        .title("Tool")
        .transient_for(&ui.window)
        .modal(true)
        .child(&form)
        .build();
    editor_dialog.add_button("Cancel", gtk::ResponseType::Cancel);
    editor_dialog.add_button("Save", gtk::ResponseType::Ok);

    let state_save = state.clone();
    let ui_save = ui.clone();
    let parent_rebuild = parent.clone();
    editor_dialog.connect_response(move |editor_dialog, response| {
        if response == gtk::ResponseType::Ok {
            let tool = devcpp_core::tools::ToolEntry {
                name: name_entry.text().to_string(),
                command: command_entry.text().to_string(),
                args: args_entry.text().to_string(),
                working_dir: dir_entry.text().to_string(),
                show_console: console_check.is_active(),
            };
            if tool.name.is_empty() {
                panels::show_error(&ui_save.window, "Name required", "A tool needs a name.");
                return;
            }
            {
                let mut app_state = state_save.borrow_mut();
                if let Some(slot) = app_state
                    .config
                    .tools
                    .iter_mut()
                    .find(|t| t.name == tool.name)
                {
                    *slot = tool;
                } else {
                    app_state.config.tools.push(tool);
                }
                if let Err(e) = app_state.config.save() {
                    panels::show_error(&ui_save.window, "Cannot save settings", &e.to_string());
                    return;
                }
            }
            refresh(&state_save.borrow().config.tools);
            install_menu(&ui_save, &state_save);
            parent_rebuild.present();
        }
        editor_dialog.destroy();
    });
    editor_dialog.show();
}

fn show_tools(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let tc = &state.borrow().toolchain;
    let mut text = String::new();
    text.push_str("C compiler:     ");
    text.push_str(&format!("{:?}\n", tc.c_compiler.path));
    text.push_str("C++ compiler:   ");
    text.push_str(&format!("{:?}\n", tc.cpp_compiler.path));
    text.push_str("Debugger:       ");
    text.push_str(&format!("{:?}\n", tc.debugger.path));
    text.push_str("Make:           ");
    text.push_str(&format!("{:?}\n", tc.make.path));
    text.push_str("Formatter:      ");
    text.push_str(&format!("{:?}\n", tc.astyle.path));
    text.push_str("Profiler:       ");
    text.push_str(&format!("{:?}\n", tc.gprof.path));
    panels::show_info(&ui.window, "Toolchain", &text);
}

/// Shows the editor context menu at the last right-click position, like the
/// Dev-C++ right-click menu.
fn show_context_menu(ui: &Rc<Ui>, x: f64, y: f64) {
    let menu = gio::Menu::new();
    menu.append(Some("Compile"), Some("win.build"));
    menu.append(Some("Compile and Run"), Some("win.run"));
    menu.append(Some("Rebuild All"), Some("win.rebuild"));
    menu.append(Some("Clean"), Some("win.clean"));
    menu.append(Some("Syntax Check"), Some("win.check"));
    menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    menu.append(Some("Toggle Breakpoint"), Some("win.toggle-breakpoint"));
    menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    menu.append(Some("Complete Code"), Some("win.complete"));

    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_parent(&ui.window);
    popover.set_has_arrow(false);
    // GTK requires unparenting before the widget is dropped.
    popover.connect_closed(|popover| popover.unparent());
    popover.set_pointing_to(Some(&gdk::Rectangle::new(
        x.max(0.0) as i32,
        y.max(0.0) as i32,
        1,
        1,
    )));
    popover.popup();
}

/// Closes tab `page`, discarding unsaved changes after confirmation.
///
/// Dev-C++ prompts for modified buffers; the clone does the same, one tab at
/// a time, because the last tab keeps the app alive.
fn close_tab(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>, page: u32) {
    let editor = {
        let app_state = state.borrow();
        app_state.editors.get(page as usize).cloned()
    };
    let Some(editor) = editor else {
        return;
    };
    if *editor.modified.borrow() {
        let name = editor
            .path
            .borrow()
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "untitled".to_string());
        let confirmed = panels::confirm(
            &ui.window,
            "Unsaved changes",
            &format!("{name} has unsaved changes. Close anyway?"),
        );
        if !confirmed {
            return;
        }
    }
    ui.notebook.remove_page(Some(page));
    state
        .borrow_mut()
        .editors
        .retain(|e| !Rc::ptr_eq(e, &editor));
    if ui.notebook.n_pages() == 0 {
        // An empty window must not disappear with the tab.
        open_new_editor(ui, state);
    }
}

/// Shows the editor configuration dialog (Dev-C++'s Editor Options).
/// Adds an existing file to the open project (Project → Add File to Project).
///
/// Dev-C++'s "New Unit" opens the same chooser; on Linux both items do the
/// only thing that makes sense — add the file to the project tree, then open
/// it in the editor.
pub fn add_project_file(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    if state.borrow().project.is_none() {
        show_info(&ui.window, "No project", "Open a project first.");
        return;
    }
    let dialog = gtk::FileChooserNative::builder()
        .title("Add file to project")
        .action(gtk::FileChooserAction::Open)
        .accept_label("Add")
        .transient_for(&ui.window)
        .modal(true)
        .build();
    let ui_add = ui.clone();
    let state_add = state.clone();
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            if let Some(path) = dialog.file().and_then(|f| f.path()) {
                let mut app_state = state_add.borrow_mut();
                let Some(project) = app_state.project.as_mut() else {
                    return;
                };
                // The stored path is relative to the project, like the `.dev`
                // file's entries.
                let stored = relative_to(&path, &project.file_name);
                if !project.units.iter().any(|u| u.file_name == stored) {
                    project.add_unit(devcpp_core::project::Unit {
                        file_name: stored,
                        ..devcpp_core::project::Unit::default()
                    });
                    let project = app_state.project.clone().expect("project exists");
                    ui_add.project_panel.set_project(&project);
                    if let Err(e) = project.save() {
                        show_error(&ui_add.window, "Cannot save project", &e.to_string());
                    }
                }
                drop(app_state);
                open_file(&ui_add, &state_add, &path);
            }
        }
        dialog.destroy();
    });
    dialog.show();
}

/// Removes the current file from the project (Project → Remove File).
pub fn remove_project_file(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let path = current_editor(ui, state).map(|e| e.path.borrow().clone());
    let Some(path) = path else {
        show_info(
            &ui.window,
            "Nothing to remove",
            "Open a project file first.",
        );
        return;
    };
    let mut app_state = state.borrow_mut();
    let Some(project) = app_state.project.as_mut() else {
        return;
    };
    let stored = relative_to(&path, &project.file_name);
    let before = project.units.len();
    project.units.retain(|u| u.file_name != stored);
    if project.units.len() == before {
        return;
    }
    let project = app_state.project.clone().expect("project exists");
    ui.project_panel.set_project(&project);
    if let Err(e) = project.save() {
        show_error(&ui.window, "Cannot save project", &e.to_string());
    }
}

/// Stores `path` relative to the project directory when possible.
fn relative_to(path: &Path, project_file: &Path) -> String {
    let Some(folder) = project_file.parent() else {
        return path.display().to_string();
    };
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        folder.join(path)
    };
    full.strip_prefix(folder)
        .unwrap_or(&full)
        .display()
        .to_string()
}

/// Dev-C++'s Editor Options, reduced to the settings this editor honours.
///
/// The original has 11 tabs of behaviour we do not model; a toggle nothing
/// reads is worse than a missing one, so every checkbox here maps to a
/// field `Editor::apply_editor_config` consumes.
fn show_editor_config_dialog(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let cfg = state.borrow().config.editor.clone();
    let dialog = gtk::Window::builder()
        .title("Editor options")
        .transient_for(&ui.window)
        .modal(true)
        .default_width(420)
        .build();
    let grid = gtk::Grid::builder()
        .row_spacing(8)
        .column_spacing(12)
        .build();
    let tab = gtk::CheckButton::with_label("Insert spaces instead of tabs");
    tab.set_active(cfg.insert_spaces);
    let wrap = gtk::CheckButton::with_label("Word wrap");
    wrap.set_active(cfg.word_wrap);
    let ws = gtk::CheckButton::with_label("Show whitespace");
    ws.set_active(cfg.show_whitespace);
    let numbers = gtk::CheckButton::with_label("Show line numbers");
    numbers.set_active(cfg.show_line_numbers);
    let auto = gtk::CheckButton::with_label("Auto save");
    auto.set_active(cfg.autosave_enabled);
    let margin = gtk::CheckButton::with_label("Show right margin");
    margin.set_active(cfg.right_margin_visible);
    let smart = gtk::CheckButton::with_label("Smart home/end");
    smart.set_active(cfg.smart_home_end);
    let braces = gtk::CheckButton::with_label("Highlight matching braces");
    braces.set_active(cfg.brace_matching);
    let trim = gtk::CheckButton::with_label("Trim trailing whitespace on save");
    trim.set_active(cfg.trailing_ws_trim);
    let autosave = gtk::SpinButton::with_range(1.0, 3600.0, 1.0);
    autosave.set_value(cfg.autosave_interval as f64);
    let margin_column = gtk::SpinButton::with_range(0.0, 500.0, 1.0);
    margin_column.set_value(cfg.right_margin_position as f64);
    for (row, w) in [
        &tab, &wrap, &ws, &numbers, &auto, &margin, &smart, &braces, &trim,
    ]
    .iter()
    .enumerate()
    {
        grid.attach(*w, 0, row as i32, 1, 1);
    }
    // Dev-C++ labels these two "Auto save interval (seconds)" and "Margin
    // position", right of the toggles they belong to.
    grid.attach(
        &gtk::Label::new(Some("Auto save interval (s) =")),
        1,
        4,
        1,
        1,
    );
    grid.attach(&autosave, 2, 4, 1, 1);
    grid.attach(&gtk::Label::new(Some("Right margin column =")), 1, 5, 1, 1);
    grid.attach(&margin_column, 2, 5, 1, 1);

    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .build();
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::with_label("OK");
    buttons.append(&cancel);
    buttons.append(&ok);
    let state_save = Rc::clone(state);
    let vertical = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    vertical.append(&grid);
    vertical.append(&buttons);
    dialog.set_child(Some(&vertical));

    let weak = dialog.clone();
    cancel.connect_clicked(move |_| weak.destroy());
    let weak = dialog.clone();
    ok.connect_clicked(move |_| {
        let mut config = state_save.borrow().config.clone();
        config.editor.insert_spaces = tab.is_active();
        config.editor.word_wrap = wrap.is_active();
        config.editor.show_whitespace = ws.is_active();
        config.editor.show_line_numbers = numbers.is_active();
        config.editor.autosave_enabled = auto.is_active();
        config.editor.right_margin_visible = margin.is_active();
        config.editor.smart_home_end = smart.is_active();
        config.editor.brace_matching = braces.is_active();
        config.editor.trailing_ws_trim = trim.is_active();
        config.editor.autosave_interval = autosave.value() as u16;
        config.editor.right_margin_position = margin_column.value() as u16;
        weak.destroy();
        state_save
            .borrow_mut()
            .apply_editor_settings(&config.editor);
    });
    dialog.present();
}

/// Asks for a variable to watch and evaluates it once the debugger answers.
fn show_watch_dialog(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let entry = gtk::Entry::builder()
        .placeholder_text("variable or expression")
        .build();
    let dialog = gtk::Dialog::with_buttons(
        Some("Watch"),
        Some(&ui.window),
        gtk::DialogFlags::MODAL,
        &[
            ("Cancel", gtk::ResponseType::Cancel),
            ("Watch", gtk::ResponseType::Accept),
        ],
    );
    dialog.content_area().append(&entry);
    let state_watch = state.clone();
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            let expr = entry.text().to_string();
            if !expr.is_empty() {
                if let Some(d) = state_watch.borrow().debugger.as_ref() {
                    let _ = d.evaluate(&expr);
                }
            }
        }
        dialog.close();
    });
    dialog.present();
}

/// "Find in files" (Dev-C++ Search → Find in files): searches every unit of
/// the open project, not just the current buffer. The original stops at the
/// current file's matches when its find bar is active; this one always covers
/// the project, because that is what the item name promises.
fn show_find_in_files(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let project_files = state
        .borrow()
        .project
        .as_ref()
        .map(|p| {
            p.units
                .iter()
                .map(|unit| resolve_unit_path(p, &unit.file_name))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if project_files.is_empty() {
        show_info(&ui.window, "No project", "Open a project first.");
        return;
    }
    let dialog = gtk::Window::builder()
        .title("Find in files")
        .transient_for(&ui.window)
        .modal(true)
        .default_width(620)
        .default_height(480)
        .build();
    let entry = gtk::Entry::builder()
        .placeholder_text("Search for")
        .hexpand(true)
        .build();
    let case = gtk::CheckButton::with_label("Match case");
    let whole = gtk::CheckButton::with_label("Whole words only");
    let results = gtk::ListBox::builder().build();
    let status = gtk::Label::new(None);
    status.set_xalign(0.0);
    let scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&results)
        .build();
    let bar = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(8)
        .margin_end(8)
        .build();
    bar.append(&entry);
    bar.append(&case);
    bar.append(&whole);
    bar.append(&scroll);
    bar.append(&status);
    dialog.set_child(Some(&bar));

    /// The stored project directory, so relative unit names resolve like the
    /// build does.
    fn resolve_unit_path(
        project: &devcpp_core::project::Project,
        name: &str,
    ) -> std::path::PathBuf {
        let path = std::path::Path::new(name);
        if path.is_absolute() {
            return path.to_path_buf();
        }
        project
            .file_name
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join(path)
    }

    let results_run = results.clone();
    let status_run = status.clone();
    let files_run = project_files.clone();
    let entry_run = entry.clone();
    let case_run = case.clone();
    let whole_run = whole.clone();
    let run = move || {
        while let Some(child) = results_run.first_child() {
            results_run.remove(&child);
        }
        let needle = entry_run.text().to_string();
        if needle.is_empty() {
            status_run.set_text("");
            return;
        }
        let options = devcpp_core::search::Options {
            case_sensitive: case_run.is_active(),
            whole_word: whole_run.is_active(),
        };
        let mut total = 0usize;
        for file in &files_run {
            let Ok(text) = std::fs::read_to_string(file) else {
                continue;
            };
            for hit in devcpp_core::search::find_all(&text, &needle, &options) {
                total += 1;
                let row = gtk::ListBoxRow::new();
                row.set_child(Some(&gtk::Label::new(Some(&format!(
                    "{}:{} {}",
                    file.display(),
                    hit.line + 1,
                    hit.text.trim()
                )))));
                // The name carries the target as `path:line:column`, so the
                // click handler needs no parallel vector to mirror it.
                row.set_widget_name(&format!(
                    "{}:{}:{}",
                    file.display(),
                    hit.line + 1,
                    hit.column
                ));
                results_run.append(&row);
            }
        }
        status_run.set_text(&format!("{total} hit(s) in {} file(s)", files_run.len()));
    };

    let run_entry = run.clone();
    entry.connect_activate(move |_| run_entry());
    let run_click = run.clone();
    let search = gtk::Button::with_label("Find");
    search.connect_clicked(move |_| run_click());
    bar.append(&search);

    let ui_go = ui.clone();
    let state_go = state.clone();
    let dialog_go = dialog.clone();
    results.connect_row_activated(move |_list, row| {
        let target = row.widget_name().to_string();
        let mut parts = target.rsplitn(3, ':');
        let Some(column) = parts.next() else {
            return;
        };
        let Some(line) = parts.next() else {
            return;
        };
        let Some(path) = parts.next() else {
            return;
        };
        let Ok(line) = line.parse::<u32>() else {
            return;
        };
        let column = column.parse::<u32>().unwrap_or(1);
        open_file(&ui_go, &state_go, std::path::Path::new(path));
        if let Some(editor) = current_editor(&ui_go, &state_go) {
            editor.goto_line(line);
            editor.goto_column(line, column);
        }
        dialog_go.close();
    });

    dialog.present();
}

/// "Go to function" (Dev-C++ Search → Goto function): a filterable list of
/// every function and class of the indexed project, jumping to the chosen
/// symbol's line. Unlike the original it searches the whole project, because
/// the index is cheap to keep and scanning the disk per keystroke is not.
fn show_goto_function_dialog(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    // Cloned into owned data: the symbol index outlives the dialog only as a
    // borrow, and the closure in `connect_changed` would trap it.
    let symbols = state
        .borrow()
        .index
        .borrow()
        .functions()
        .into_iter()
        .map(|s| (s.name.clone(), s.signature.clone(), s.file.clone(), s.line))
        .collect::<Vec<_>>();
    if symbols.is_empty() {
        show_info(
            &ui.window,
            "No functions indexed",
            "Open a project file first so the index has something to list.",
        );
        return;
    }
    let dialog = gtk::Window::builder()
        .title("Go to function")
        .transient_for(&ui.window)
        .modal(true)
        .default_width(420)
        .default_height(480)
        .build();
    let entry = gtk::Entry::builder().placeholder_text("Filter").build();
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .build();
    let scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&list)
        .build();
    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(8)
        .margin_end(8)
        .build();
    root.append(&entry);
    root.append(&scroll);
    dialog.set_child(Some(&root));

    /// One row per matching symbol. The row's name carries `file:line` so the
    /// click handler can read the target back without keeping a parallel list.
    fn fill(list: &gtk::ListBox, symbols: &[(String, Option<String>, PathBuf, u32)], needle: &str) {
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        let needle = needle.to_lowercase();
        for (name, signature, file, line) in symbols {
            let label = match signature {
                Some(sig) => format!("{name} - {sig}"),
                None => name.clone(),
            };
            if !needle.is_empty() && !label.to_lowercase().contains(&needle) {
                continue;
            }
            let row = gtk::ListBoxRow::new();
            row.set_child(Some(&gtk::Label::new(Some(&label))));
            row.set_widget_name(&format!("{}:{}", file.display(), line));
            list.append(&row);
        }
    }

    let list_filter = list.clone();
    let symbols_filter = symbols.clone();
    entry.connect_changed(move |entry| {
        let needle = entry.text().to_string();
        fill(&list_filter, &symbols_filter, &needle);
    });
    fill(&list, &symbols, "");

    let ui_go = ui.clone();
    let state_go = state.clone();
    let dialog_go = dialog.clone();
    list.connect_row_activated(move |_list, row| {
        let target = row.widget_name().to_string();
        let Some((file, line)) = target.rsplit_once(':') else {
            return;
        };
        let Ok(line) = line.parse::<u32>() else {
            return;
        };
        open_file(&ui_go, &state_go, std::path::Path::new(file));
        if let Some(editor) = current_editor(&ui_go, &state_go) {
            editor.goto_line(line);
        }
        dialog_go.close();
    });

    dialog.present();
}

/// Asks for an expression, evaluates it and shows the result.
fn show_evaluate_dialog(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let entry = gtk::Entry::builder().placeholder_text("expression").build();
    let out = gtk::Label::new(None);
    let dialog = gtk::Dialog::with_buttons(
        Some("Evaluate"),
        Some(&ui.window),
        gtk::DialogFlags::MODAL,
        &[
            ("Close", gtk::ResponseType::Close),
            ("Evaluate", gtk::ResponseType::Accept),
        ],
    );
    let box_ = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    box_.append(&entry);
    box_.append(&out);
    dialog.content_area().append(&box_);
    let state_eval = state.clone();
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            if let Some(d) = state_eval.borrow().debugger.as_ref() {
                let _ = d.evaluate(&entry.text());
            }
        } else {
            dialog.close();
        }
    });
    dialog.present();
}

/// Edits the command line the built program is run with.
///
/// The field is `ProjectOptions::cmd_line_args`, which the build pipeline
/// already passes to the executable.
fn show_arguments_dialog(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>, current: String) {
    let entry = gtk::Entry::builder().text(&current).build();
    let dialog = gtk::Dialog::with_buttons(
        Some("Program parameters"),
        Some(&ui.window),
        gtk::DialogFlags::MODAL,
        &[
            ("Cancel", gtk::ResponseType::Cancel),
            ("OK", gtk::ResponseType::Accept),
        ],
    );
    dialog.content_area().append(&entry);
    let state_set = state.clone();
    let entry_clone = entry.clone();
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            let text = entry_clone.text().to_string();
            {
                let mut app_state = state_set.borrow_mut();
                if let Some(project) = app_state.project.as_mut() {
                    project.options.cmd_line_args = text;
                }
            }
        }
        dialog.close();
    });
    dialog.present();
}
