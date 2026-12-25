//! The main application window.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};
use sourceview::prelude::*;

use devcpp_core::build::{self, BuildJob, BuildMessage, RunMode};
use devcpp_core::config::Config;
use devcpp_core::debugger::{DebugEvent, DebugState, Debugger};
use devcpp_core::project::{Project, Unit};
use devcpp_core::symbols::SymbolIndex;
use devcpp_core::templates;
use devcpp_core::toolchain::Toolchain;

use crate::compiler_options_dialog::show_compiler_options;
use crate::cpu;
use crate::editor::Editor;
use crate::panels::{
    self, ClassPanel, DebugPanel, FindResultsPanel, OutputPanel, ProjectPanel, TodoPanel,
};
use crate::panels::{show_error, show_info};
use crate::project_options::show_project_options;
#[path = "shortcuts.rs"]
mod shortcuts;
use shortcuts::ACCELERATORS;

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
    /// The CPU window, when opened from the Debug menu.
    cpu: Option<cpu::CpuWindow>,
    /// User configuration.
    pub(crate) config: Config,
    /// The detected toolchain. Programs overrides land here so launch paths
    /// (debugger, make, profiler) honour the edited commands.
    pub(crate) toolchain: Toolchain,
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
                let symbol_index = parse_project_status(ui, &project);
                ui.class_panel.set_index(&symbol_index);
                *state.borrow_mut().index.borrow_mut() = symbol_index;
                state.borrow_mut().project = Some(project);
                refresh_todo(ui, state);
                remember_project(ui, state, path);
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
    sync_recent_actions(ui, state);
    install_menu(ui, state);
}

fn build_ui(app: &gtk::Application) {
    let config = Config::load();
    // The bundled dark scheme must be registered before the first editor is
    // built, and the dark palette before the first widget is realised.
    crate::theme::register_dark_scheme();
    let theme_name = crate::theme::selected(&config.theme).to_string();
    let toolchain = Toolchain::detect();

    let state = Rc::new(RefCell::new(AppState {
        project: None,
        editors: Vec::new(),
        index: Rc::new(RefCell::new(SymbolIndex::default())),
        build_job: None,
        debugger: None,
        cpu: None,
        config,
        toolchain,
    }));

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Embarcadero Dev-C++")
        .default_width(1285)
        .default_height(689)
        .build();

    crate::theme::apply(&window, &theme_name);

    let notebook = gtk::Notebook::builder().hexpand(true).vexpand(true).build();
    notebook.set_tab_pos(gtk::PositionType::Top);

    let project_panel = Rc::new(ProjectPanel::new());
    let class_panel = Rc::new(ClassPanel::new());
    let todo_panel = Rc::new(TodoPanel::new());
    let output_panel = Rc::new(OutputPanel::new());
    let debug_panel = Rc::new(DebugPanel::new());
    let console_panel = Rc::new(OutputPanel::new());
    let find_results_panel = Rc::new(FindResultsPanel::new());

    // Left side: project tree, class browser, debug information and To-Do.
    let side_notebook = gtk::Notebook::builder().vexpand(true).build();
    side_notebook.append_page(
        &project_panel.widget,
        Some(&gtk::Label::new(Some("Project"))),
    );
    side_notebook.append_page(&class_panel.widget, Some(&gtk::Label::new(Some("Classes"))));
    side_notebook.append_page(&debug_panel.widget, Some(&gtk::Label::new(Some("Debug"))));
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
    bottom_box.set_size_request(-1, 169);

    let paned = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .build();
    paned.set_start_child(Some(&side_box));
    paned.set_end_child(Some(&notebook));
    paned.set_position(209);

    // Bottom: compiler output, debug information, find results and console.
    // Tab order and names follow Dev-C++ 6.3: Compiler, Resources, Compile
    // log, Debug, Find results, Console.
    let bottom_notebook = gtk::Notebook::builder().hexpand(true).build();
    bottom_notebook.append_page(
        &output_panel.widget,
        Some(&gtk::Label::new(Some("Compiler"))),
    );
    // Resource and compile-log tabs mirror Dev-C++'s bottom panel; they are
    // plain log views wired up by the build/debug pipeline as the project
    // grows, and they keep the tab count at parity with the original.
    let resource_panel = Rc::new(OutputPanel::new());
    bottom_notebook.append_page(
        &resource_panel.widget,
        Some(&gtk::Label::new(Some("Resources"))),
    );
    let compile_log_panel = Rc::new(OutputPanel::new());
    bottom_notebook.append_page(
        &compile_log_panel.widget,
        Some(&gtk::Label::new(Some("Compile log"))),
    );
    bottom_notebook.append_page(&debug_panel.widget, Some(&gtk::Label::new(Some("Debug"))));
    bottom_notebook.append_page(
        &find_results_panel.widget,
        Some(&gtk::Label::new(Some("Find results"))),
    );
    bottom_notebook.append_page(
        &console_panel.widget,
        Some(&gtk::Label::new(Some("Console"))),
    );
    bottom_notebook.set_size_request(-1, 169);
    // MessagePopup parity: right-click on any output panel copies or clears it.
    install_message_popup(&output_panel);
    install_message_popup(&compile_log_panel);
    install_message_popup(&console_panel);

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

    // Dev-C++'s status bar: message panel, then the Sel/Lines/Length/encoding
    // fields, the caret position, the Insert/Overwrite mode and the
    // compilation progress bar (`pbCompilation`), which pulses during builds.
    let statusbar = gtk::Label::new(Some("Ready"));
    statusbar.set_xalign(0.0);
    statusbar.set_margin_start(6);
    statusbar.set_margin_end(6);
    statusbar.set_hexpand(true);
    let field = |text: &str, width: i32| {
        let label = gtk::Label::new(Some(text));
        label.set_xalign(0.0);
        label.set_size_request(width, -1);
        label.set_margin_start(6);
        label
    };
    let sel_field = field("Sel: 0", 72);
    let lines_field = field("Lines: 1", 80);
    let length_field = field("Length: 0", 92);
    let enc_field = field("UTF-8", 110);
    let cursor_field = gtk::Label::new(None);
    cursor_field.set_xalign(1.0);
    cursor_field.set_margin_end(6);
    let mode_field = gtk::Label::new(Some("Insert"));
    mode_field.set_xalign(0.5);
    mode_field.set_size_request(80, -1);
    let compile_progress = gtk::ProgressBar::new();
    // A negative fraction is GTK4's indeterminate mode: the bar pulses while
    // the build job runs and is hidden the moment it finishes.
    compile_progress.set_fraction(-1.0);
    compile_progress.set_visible(false);
    compile_progress.set_valign(gtk::Align::Center);
    compile_progress.set_size_request(140, -1);
    compile_progress.set_margin_start(6);
    compile_progress.set_margin_end(6);
    let status_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .build();
    status_row.append(&statusbar);
    status_row.append(&sel_field);
    status_row.append(&lines_field);
    status_row.append(&length_field);
    status_row.append(&enc_field);
    status_row.append(&cursor_field);
    status_row.append(&mode_field);
    status_row.append(&compile_progress);
    // Eight grouped panels plus the compiler combo; the panel boxes are kept
    // for the View → Toolbars checkboxes.
    let (toolbar, toolbar_panels) = build_toolbar(&state);
    let menu_bar = gtk::PopoverMenuBar::from_model(None::<&gio::Menu>);
    let vbox = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    vbox.append(&menu_bar);
    // The eight grouped panels make the toolbar the widest widget in the
    // window: ~1300px of minimum width. Unscrolled it forced the whole
    // window that wide, so a narrower window (Hyprland tiles at ~940) laid
    // out against the phantom minimum, clipped the right side and centred
    // widgets against it. A scrolled window fixes that, but the policy
    // matters: *never* still propagates the child's minimum width (the
    // child never scrolls, so it has to fit), while *automatic* lets the
    // scroller shrink below the toolbar and scroll it instead — minimum
    // width ~0, and the toolbar degrades to a horizontal scroll on narrow
    // windows exactly like the original TToolBar overflow.
    let tool_scroll = gtk::ScrolledWindow::new();
    tool_scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
    tool_scroll.set_child(Some(&toolbar));
    vbox.append(&tool_scroll);
    vbox.append(&main_paned);
    vbox.append(&status_row);
    window.set_child(Some(&vbox));

    let ui = Rc::new(Ui {
        window,
        action_group: gio::SimpleActionGroup::new(),
        menu_bar,
        notebook,
        side_notebook,
        bottom_notebook,
        project_panel,
        class_panel,
        todo_panel,
        output_panel,
        debug_panel,
        find_results_panel,
        statusbar,
        cursor_field,
        sel_field,
        lines_field,
        length_field,
        enc_field,
        compile_progress,
        profile_output: RefCell::new(String::new()),
        welcome_page: RefCell::new(None),
        welcome_position: std::cell::Cell::new(-1),
        toolbar_panels,
        mode_field,
        status_row,
        side_box,
        bottom_box,
    });

    // Find results: a click in the bottom "Find results" panel jumps to the
    // hit, like Dev-C++'s Find results tab.
    let ui_find = Rc::clone(&ui);
    let state_find = Rc::clone(&state);
    ui.find_results_panel
        .view
        .connect_row_activated(move |_, path, _| {
            let Some(index) = path.indices().first().map(|index| *index as usize) else {
                return;
            };
            let Some((file, line)) = ui_find.find_results_panel.target(index) else {
                return;
            };
            open_file(&ui_find, &state_find, &file);
            if let Some(editor) = current_editor(&ui_find, &state_find) {
                editor.goto_line(line);
            }
        });

    install_actions(app, &ui, &state);
    install_menu(&ui, &state);
    install_mouse_gestures(&ui, &state);
    install_project_tree(&ui, &state);
    install_project_popup(&ui, &state);

    panels::set_status(&ui.statusbar, "Ready");
    // Dev-C++ 6.3 opens on its WELCOME page; the first editor tab appears
    // only once the user starts real work (New Document, Open, launch target).
    crate::welcome::show(&ui, &state);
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

    // Dev hook: `DEVCP_OPEN_ACTION=editor-config` activates a `win.` action
    // once right after startup, so dialogs can be verified by screenshot
    // without a pointer — Hyprland has no click injection and GTK 4.24 does
    // not export window actions over D-Bus in this environment. A `::n`
    // suffix feeds the action an i32 parameter, as the bookmark slots need.
    // Comma-separated names activate in order, which lets one launch open a
    // window *and* drive it (e.g. `cpu-window,debug`).
    if let Ok(action) = std::env::var("DEVCP_OPEN_ACTION") {
        for (order, name) in action.split(',').enumerate() {
            if name.is_empty() {
                continue;
            }
            let (name, parameter) = match name.split_once("::") {
                Some((name, parameter)) => (name.to_string(), parameter),
                None => (name.to_string(), ""),
            };
            let value = parameter.parse::<i32>().ok().map(glib::Variant::from);
            let window = ui.window.clone();
            // Step interval; verification scripts widen it (`DEVCP_HOOK_STEP_MS`)
            // so they can type into a dialog the chain opened mid-way.
            let step_ms: u64 = std::env::var("DEVCP_HOOK_STEP_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(400);
            let delay = std::time::Duration::from_millis(step_ms * (order as u64 + 1));
            glib::timeout_add_local_once(delay, move || {
                gtk::prelude::WidgetExt::activate_action(
                    &window,
                    &format!("win.{name}"),
                    value.as_ref(),
                )
                .ok();
            });
        }
    }

    // Dev-C++ shows TipOfTheDayFrm on start while its checkbox is on; the dev
    // action hook takes precedence so verification dialogs stay unstacked.
    if std::env::var("DEVCP_OPEN_ACTION").map_or(true, |a| a.is_empty())
        && std::env::var("DEVCP_CONTEXT_MENU").is_err()
        && state.borrow().config.tips_at_startup
    {
        let ui_tips = Rc::clone(&ui);
        let state_tips = Rc::clone(&state);
        glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
            show_tip_of_the_day(&ui_tips.window, &state_tips);
        });
    }

    // Dev hook (companion to `DEVCP_OPEN_ACTION`): `DEVCP_CONTEXT_MENU=1`
    // shows the editor context menu over the first tab, `=panel` the output
    // panel's MessagePopup, `=tree` the project tree's UnitPopup over its
    // first file row and `=tree-act=remove|props` fires that menu's action
    // programmatically, so every popup can be verified by screenshot
    // without a pointer.
    if let Ok(kind) = std::env::var("DEVCP_CONTEXT_MENU") {
        let ui_menu = Rc::clone(&ui);
        let state_menu = Rc::clone(&state);
        glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
            if kind == "panel" {
                show_message_popup(&ui_menu.output_panel, 300.0, 40.0);
            } else if kind == "tree" {
                if let Some(path) = first_file_row(&ui_menu.project_panel.store) {
                    project_popup(&ui_menu, &state_menu, &path, 60.0, 40.0);
                }
            } else if let Some(act) = kind.strip_prefix("tree-act") {
                // Show the UnitPopup, then fire its action programmatically:
                // verifies the action-group wiring without a pointer.
                if let Some(path) = first_file_row(&ui_menu.project_panel.store) {
                    project_popup(&ui_menu, &state_menu, &path, 60.0, 40.0);
                    let name = if act.contains("props") {
                        "unit.props"
                    } else {
                        "unit.remove"
                    };
                    let ui_act = Rc::clone(&ui_menu);
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(300),
                        move || {
                            let _ = ui_act.project_panel.view.activate_action(name, None);
                        },
                    );
                }
            } else if let Some(editor) = current_editor(&ui_menu, &state_menu) {
                show_context_menu(
                    &ui_menu,
                    &state_menu,
                    editor.view.upcast_ref::<gtk::TextView>(),
                    360.0,
                    240.0,
                );
            }
        });
    }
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
    /// Shared action group; dynamic menu rows are synchronized into it.
    action_group: gio::SimpleActionGroup,
    /// Permanent menu row under the title bar.
    menu_bar: gtk::PopoverMenuBar,
    pub(crate) notebook: gtk::Notebook,
    /// Side notebook (Project / Classes / Debug / To-Do), for the class
    /// browser button on the tool bar.
    side_notebook: gtk::Notebook,
    /// Bottom notebook (Compiler Output / Debugging / Console / Find results / …).
    bottom_notebook: gtk::Notebook,
    pub(crate) project_panel: Rc<ProjectPanel>,
    class_panel: Rc<ClassPanel>,
    /// The To-Do list of the project (View → To-Do).
    todo_panel: Rc<TodoPanel>,
    output_panel: Rc<OutputPanel>,
    debug_panel: Rc<DebugPanel>,
    /// Search results mirrored into the bottom "Find results" panel.
    find_results_panel: Rc<FindResultsPanel>,
    statusbar: gtk::Label,
    /// `Line: X Col: Y`, updated on every caret move.
    cursor_field: gtk::Label,
    /// `Sel: N`, the selection length in characters.
    sel_field: gtk::Label,
    /// `Lines: N`, the line count of the current editor.
    lines_field: gtk::Label,
    /// `Length: N`, the character count of the current file.
    length_field: gtk::Label,
    /// `<encoding> · <EOL>` of the current document, e.g. `UTF-8 · CRLF`.
    enc_field: gtk::Label,
    /// `pbCompilation`: pulses while a build job runs.
    compile_progress: gtk::ProgressBar,
    /// Last `gprof` report, shown by the Profiling Info button.
    profile_output: RefCell<String>,
    /// The WELCOME start page, while it is in front of the editor.
    pub(crate) welcome_page: RefCell<Option<gtk::Box>>,
    /// Notebook position of `welcome_page`, or -1 once `dismiss` removed it.
    /// Notebook page indices map 1:1 onto `AppState::editors`, so the page
    /// must leave the notebook entirely, not merely hide.
    pub(crate) welcome_position: std::cell::Cell<i32>,
    /// Toolbar panel boxes by name, for the View → Toolbars checkboxes.
    toolbar_panels: Vec<(String, gtk::Box)>,
    /// Insert/Overwrite indicator.
    #[allow(dead_code, reason = "kept for the status-bar parity layout")]
    mode_field: gtk::Label,
    /// The row holding both status fields; View → Status Bar hides it whole.
    status_row: gtk::Box,
    /// Side column (project manager + class browser), toggled by the View menu.
    side_box: gtk::Box,
    /// Bottom column (compiler output + debug), toggled by the View menu.
    bottom_box: gtk::Box,
}

fn install_actions(app: &gtk::Application, ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    // Accelerators are registered on the application, which routes "win."
    // actions to the active window. This replaces per-key shortcut
    // controllers and is the standard GTK4 mechanism.
    for (action, accelerator) in ACCELERATORS {
        app.set_accels_for_action(&format!("win.{action}"), &[accelerator]);
    }

    let group = ui.action_group.clone();

    let add = |name: &str, handler: Box<dyn Fn()>| {
        let action = gio::SimpleAction::new(name, None);
        action.connect_activate(move |_, _| handler());
        group.add_action(&action);
    };
    // Numbered bookmarks (0–9) arrive as `i32` parameters from the submenus.
    let add_param = |name: &str, handler: Box<dyn Fn(i32)>| {
        let action = gio::SimpleAction::new(name, Some(glib::VariantTy::INT32));
        action.connect_activate(move |_, parameter| {
            let slot = parameter.and_then(|p| p.get::<i32>()).unwrap_or_default();
            handler(slot);
        });
        group.add_action(&action);
    };

    // Tool Manager actions are synchronized separately after every config
    // change, so additions, renames and removals cannot leave dead rows.
    sync_tool_actions(ui, state);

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
        Box::new(move || run_existing_project_now(&ui_run, &state_run)),
    );

    let ui_compile_run = ui.clone();
    let state_compile_run = state.clone();
    add(
        "compile-run",
        Box::new(move || compile_and_run_project_now(&ui_compile_run, &state_compile_run)),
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

    let ui_print = ui.clone();
    let state_print = state.clone();
    add(
        "print",
        Box::new(move || print_active_editor(&ui_print, &state_print)),
    );

    // File → Printer Setup. GTK4 has no standalone printer-properties dialog
    // (the print dialog's Properties button covers it), so this opens the
    // same print preview — a documented deviation from `TPrinterSetup`.
    let ui_setup = ui.clone();
    let state_setup = state.clone();
    add(
        "printer-setup",
        Box::new(move || print_active_editor(&ui_setup, &state_setup)),
    );

    // File → Save Project As / Close Project.
    let ui_spas = ui.clone();
    let state_spas = state.clone();
    add(
        "save-project-as",
        Box::new(move || save_project_as(&ui_spas, &state_spas)),
    );
    let ui_cproj = ui.clone();
    let state_cproj = state.clone();
    add(
        "close-project",
        Box::new(move || close_project(&ui_cproj, &state_cproj)),
    );

    // File → New → Template: one action per built-in template.
    for index in 0..templates::TEMPLATES.len() {
        let ui_t = ui.clone();
        let state_t = state.clone();
        add(
            &format!("new-template.{index}"),
            Box::new(move || create_project_from_template(&ui_t, &state_t, index)),
        );
    }

    // File → New → Class.
    let ui_class = ui.clone();
    let state_class = state.clone();
    add(
        "new-class",
        Box::new(move || create_class_pair(&ui_class, &state_class)),
    );
    // File → New → Function/Variable: stubs inserted at the caret.
    let ui_func = ui.clone();
    let state_func = state.clone();
    add(
        "new-function",
        Box::new(move || new_function_dialog(&ui_func, &state_func)),
    );
    let ui_var = ui.clone();
    let state_var = state.clone();
    add(
        "new-var",
        Box::new(move || new_variable_dialog(&ui_var, &state_var)),
    );

    // File → Import/Export.
    let ui_exhtml = ui.clone();
    let state_exhtml = state.clone();
    add(
        "export-html",
        Box::new(move || export_selection(&ui_exhtml, &state_exhtml, ExportFormat::Html)),
    );
    let ui_exrtf = ui.clone();
    let state_exrtf = state.clone();
    add(
        "export-rtf",
        Box::new(move || export_selection(&ui_exrtf, &state_exrtf, ExportFormat::Rtf)),
    );
    let ui_exlatex = ui.clone();
    let state_exlatex = state.clone();
    add(
        "export-latex",
        Box::new(move || export_selection(&ui_exlatex, &state_exlatex, ExportFormat::Latex)),
    );
    let ui_exproj = ui.clone();
    let state_exproj = state.clone();
    add(
        "export-project-html",
        Box::new(move || export_project_html(&ui_exproj, &state_exproj)),
    );
    let ui_impmsvc = ui.clone();
    add(
        "import-msvc",
        Box::new(move || show_import_planned(&ui_impmsvc, "MSVC")),
    );
    let ui_imp_cb = ui.clone();
    add(
        "import-cb",
        Box::new(move || show_import_planned(&ui_imp_cb, "Code::Blocks")),
    );

    let ui_add_todo = ui.clone();
    let state_add_todo = state.clone();
    add(
        "add-todo",
        Box::new(move || add_todo_at_cursor(&ui_add_todo, &state_add_todo)),
    );

    let ui_swap = ui.clone();
    let state_swap = state.clone();
    add(
        "swap-header-source",
        Box::new(move || swap_header_source(&ui_swap, &state_swap)),
    );

    let ui_move_view = ui.clone();
    add(
        "move-to-other-view",
        Box::new(move || {
            let fullscreen = ui_move_view.window.is_fullscreen();
            ui_move_view.window.set_fullscreened(!fullscreen);
        }),
    );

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

    let ui_goto_break = ui.clone();
    let state_goto_break = state.clone();
    add(
        "goto-breakpoint",
        Box::new(move || goto_next_breakpoint(&ui_goto_break, &state_goto_break)),
    );

    // --- View: refresh the to-do list -------------------------------------
    let ui_todo = ui.clone();
    let state_todo = state.clone();
    add(
        "refresh-todo",
        Box::new(move || {
            refresh_todo(&ui_todo, &state_todo);
            todo_status(&ui_todo, &state_todo);
        }),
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
    let ui_tslot = ui.clone();
    let state_tslot = state.clone();
    add_param(
        "toggle-bookmark-slot",
        Box::new(move |slot| {
            if let Some(editor) = current_editor(&ui_tslot, &state_tslot) {
                let line = editor.cursor_line();
                let message = editor.toggle_bookmark_slot(line, slot as u8);
                let total = editor.bookmarks().len();
                panels::set_status(
                    &ui_tslot.statusbar,
                    &format!("{message} — {total} bookmark(s) in this file"),
                );
            }
        }),
    );
    let ui_gslot = ui.clone();
    let state_gslot = state.clone();
    add_param(
        "goto-bookmark-slot",
        Box::new(move |slot| {
            if let Some(editor) = current_editor(&ui_gslot, &state_gslot) {
                match editor.goto_bookmark_slot(slot as u8) {
                    Some(line) => editor.goto_line(line),
                    None => panels::set_status(
                        &ui_gslot.statusbar,
                        &format!("Bookmark {slot} is empty"),
                    ),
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

    let ui_replace_all = ui.clone();
    let state_replace_all = state.clone();
    add(
        "replace-all",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_replace_all, &state_replace_all) {
                editor.show_find(true);
                editor.replace_all();
            }
        }),
    );

    let ui_incremental = ui.clone();
    let state_incremental = state.clone();
    add(
        "incremental-search",
        Box::new(move || {
            if let Some(editor) = current_editor(&ui_incremental, &state_incremental) {
                editor.show_find(false);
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
        Box::new(move || show_about_dialog(&ui_about.window)),
    );

    let ui_help = ui.clone();
    add("help", Box::new(move || show_help_dialog(&ui_help.window)));

    let ui_tips = ui.clone();
    let state_tips = state.clone();
    add(
        "tips",
        Box::new(move || show_tip_of_the_day(&ui_tips.window, &state_tips)),
    );

    let ui_format_options = ui.clone();
    let state_format_options = state.clone();
    add(
        "format-options",
        Box::new(move || show_format_options_dialog(&ui_format_options, &state_format_options)),
    );

    let ui_window_list = ui.clone();
    let state_window_list = state.clone();
    add(
        "window-list",
        Box::new(move || show_window_list(&ui_window_list, &state_window_list)),
    );

    let ui_next_window = ui.clone();
    add(
        "next-window",
        Box::new(move || switch_editor_tab(&ui_next_window, true)),
    );

    let ui_previous_window = ui.clone();
    add(
        "previous-window",
        Box::new(move || switch_editor_tab(&ui_previous_window, false)),
    );

    let ui_fullscreen = ui.clone();
    add(
        "fullscreen",
        Box::new(move || {
            let fullscreen = ui_fullscreen.window.is_fullscreen();
            ui_fullscreen.window.set_fullscreened(!fullscreen);
        }),
    );

    let ui_tools = ui.clone();
    let state_tools = state.clone();
    add(
        "tools",
        Box::new(move || show_tools(&ui_tools, &state_tools)),
    );

    let ui_env = ui.clone();
    let state_env = state.clone();
    add(
        "env-options",
        Box::new(move || show_env_options_dialog(&ui_env, &state_env)),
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

    // --- Search: go to line (interactive prompt) ---------------------------
    let ui_gline = ui.clone();
    let state_gline = state.clone();
    add(
        "goto-line",
        Box::new(move || show_goto_line_dialog(&ui_gline, &state_gline)),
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

    let ui_cpu = ui.clone();
    let state_cpu = state.clone();
    add(
        "cpu-window",
        Box::new(move || open_cpu_window(&ui_cpu, &state_cpu)),
    );

    let ui_attach = ui.clone();
    let state_attach = state.clone();
    add(
        "attach",
        Box::new(move || attach_process_dialog(&ui_attach, &state_attach)),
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
        ("toggle-inline-comment", |e| e.toggle_inline_comment()),
        ("indent", |e| e.indent_selection()),
        ("unindent", |e| e.unindent_selection()),
        ("insert-date", |e| e.insert_date()),
        ("insert-comment-header", |e| e.insert_comment_header("")),
        ("select-line", |e| e.select_line()),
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
                } else {
                    refresh_tab_label(&ui_save_all, &editor);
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

    // --- Context menu: Close All Except This, folder, properties -------------
    let ui_cae = ui.clone();
    let state_cae = state.clone();
    add(
        "close-all-except-this",
        Box::new(move || close_all_except(&ui_cae, &state_cae)),
    );
    let ui_ocf = ui.clone();
    let state_ocf = state.clone();
    add(
        "open-containing-folder",
        Box::new(move || open_containing_folder(&ui_ocf, &state_ocf)),
    );
    let ui_fprop = ui.clone();
    let state_fprop = state.clone();
    add(
        "file-properties",
        Box::new(move || show_file_properties(&ui_fprop, &state_fprop)),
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

    // View/Edit menu toggles: (action name, current value of the field). The
    // field is flipped, persisted and re-applied to every editor.
    let macro_view: &[(&str, bool)] = &[
        ("toggle-word-wrap", state.borrow().config.editor.word_wrap),
        (
            "toggle-whitespace",
            state.borrow().config.editor.show_whitespace,
        ),
        ("toggle-utf8", state.borrow().config.editor.utf8),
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
            } else if name_owned == "toggle-utf8" {
                cfg.utf8 = next;
            }
            state_v.borrow_mut().config.editor = cfg.clone();
            let _ = state_v.borrow().config.save();
            for editor in state_v.borrow().editors.clone() {
                editor.apply_editor_config(&cfg);
                // The encoding option re-labels open documents too: their next
                // save encodes with the new choice, like the original's check
                // box applying to the current file.
                if name_owned == "toggle-utf8" {
                    editor.doc_utf8.replace(next);
                }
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

    // --- Execute: Stop, Profile, Profiling Info ----------------------------
    // The original's Compile and Run panel carries Stop, Profile and
    // Profiling Info beside Compile/Run/Rebuild/Debug; without them the panel
    // showed six of the original's eight buttons.
    let ui_stop = ui.clone();
    let state_stop = state.clone();
    add(
        "stop-build",
        Box::new(move || match state_stop.borrow_mut().build_job.take() {
            Some(job) => {
                job.cancel();
                ui_stop.compile_progress.set_visible(false);
                panels::set_status(&ui_stop.statusbar, "Build cancelled");
            }
            None => panels::set_status(&ui_stop.statusbar, "No build running"),
        }),
    );

    let ui_prof = ui.clone();
    let state_prof = state.clone();
    add(
        "profile",
        Box::new(move || {
            let exe = state_prof
                .borrow()
                .project
                .as_ref()
                .map(|p| p.executable_path());
            let Some(exe) = exe else {
                panels::show_info(&ui_prof.window, "Profile", "Open a project first.");
                return;
            };
            let dir = exe
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            match std::process::Command::new("gprof")
                .arg(exe.file_name().unwrap_or_default())
                .current_dir(&dir)
                .output()
            {
                Ok(out) => {
                    let text = String::from_utf8_lossy(&out.stdout).to_string();
                    *ui_prof.profile_output.borrow_mut() = text.clone();
                    ui_prof.output_panel.append("gprof profile analysis:");
                    for line in text.lines() {
                        ui_prof.output_panel.append(line);
                    }
                    panels::set_status(&ui_prof.statusbar, "Profiling done");
                }
                Err(e) => panels::show_error(&ui_prof.window, "Profile", &format!("gprof: {e}")),
            }
        }),
    );

    let ui_pinfo = ui.clone();
    add(
        "profiling-info",
        Box::new(move || {
            let text = ui_pinfo.profile_output.borrow().clone();
            if text.is_empty() {
                panels::show_info(
                    &ui_pinfo.window,
                    "Profiling Info",
                    "No profiling information yet. Run Profile first.",
                );
            } else {
                panels::show_info(&ui_pinfo.window, "Profiling Info", &text);
            }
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

    // Tool bar class-browser button: focus the Classes page of the side
    // notebook, like the original's class panel shortcut.
    let ui_classes = ui.clone();
    add(
        "show-classes",
        Box::new(move || {
            ui_classes.side_notebook.set_current_page(Some(1));
            ui_classes.side_box.set_visible(true);
        }),
    );

    // --- File: Reopen (recent projects) ------------------------------------
    // Dynamic rows are synchronized after every config/menu change, so the
    // action group and the menu model cannot drift apart.
    sync_recent_actions(ui, state);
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
            sync_recent_actions(&ui_reopen_menu, &state_reopen_menu);
            install_menu(&ui_reopen_menu, &state_reopen_menu);
        }),
    );

    ui.window.insert_action_group("win", Some(&group));
}

/// Synchronizes `open-recent.<n>` actions with the current recent-project
/// list. The menu model carries only an action name, so each row still needs
/// a stable positional action.
fn sync_recent_actions(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let recent = state.borrow().config.recent_projects.clone();
    RECENT_SLOTS.with(|slot| {
        *slot.borrow_mut() = recent.clone();
    });
    let group = &ui.action_group;
    RECENT_ACTION_COUNT.with(|count| {
        let previous = count.get();
        for index in 0..previous {
            group.remove_action(&format!("open-recent.{index}"));
        }
        for index in 0..recent.len() {
            let action = gio::SimpleAction::new(&format!("open-recent.{index}"), None);
            let ui_row = ui.clone();
            let state_row = state.clone();
            action.connect_activate(move |_, _| {
                open_recent_at(&ui_row, &state_row, index);
            });
            group.add_action(&action);
        }
        count.set(recent.len());
    });
}

/// Synchronizes `tool.<name>` actions with the configured external tools.
fn sync_tool_actions(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let tools = state.borrow().config.tools.clone();
    let group = &ui.action_group;
    for name in group.list_actions() {
        if name.starts_with("tool.") {
            group.remove_action(&name);
        }
    }
    for tool in tools {
        let name = tool.name.clone();
        let action = gio::SimpleAction::new(&format!("tool.{name}"), None);
        let ui_tool = ui.clone();
        let state_tool = state.clone();
        action.connect_activate(move |_, _| run_tool(&name, &ui_tool, &state_tool));
        group.add_action(&action);
    }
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
    // New ▸: Dev-C++'s File → New submenu. The Template submenu lists every
    // built-in template and creates the project through the same path as the
    // wizard; Class generates a header/source pair.
    let new_menu = gio::Menu::new();
    new_menu.append(Some("_Source File"), Some("win.new-file"));
    new_menu.append(Some("_Project…"), Some("win.new-project"));
    let template_menu = gio::Menu::new();
    for (index, template) in templates::TEMPLATES.iter().enumerate() {
        template_menu.append(
            Some(template.name),
            Some(&format!("win.new-template.{index}")),
        );
    }
    new_menu.append_submenu(Some("_Template"), &template_menu);
    new_menu.append(Some("_Class…"), Some("win.new-class"));
    new_menu.append(Some("_Function…"), Some("win.new-function"));
    new_menu.append(Some("_Variable…"), Some("win.new-var"));
    file_menu.append_submenu(Some("_New"), &new_menu);
    file_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    file_menu.append(Some("_Open…"), Some("win.open"));
    file_menu.append(Some("_Save"), Some("win.save"));
    file_menu.append(Some("Save _As…"), Some("win.save-as"));
    file_menu.append(Some("Save A_ll"), Some("win.save-all"));
    file_menu.append(Some("_Close"), Some("win.close-tab"));
    file_menu.append(Some("Close All"), Some("win.close-all-tabs"));
    file_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    file_menu.append(Some("Save _Project As…"), Some("win.save-project-as"));
    file_menu.append(Some("_Close Project"), Some("win.close-project"));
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
        recent_menu.append(Some("Clear _History"), Some("win.clear-recent"));
        file_menu.append_submenu(Some("Re_open"), &recent_menu);
    }
    file_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    file_menu.append(Some("Printer _Setup…"), Some("win.printer-setup"));
    let importexport_menu = gio::Menu::new();
    importexport_menu.append(Some("Export Selection to _HTML…"), Some("win.export-html"));
    importexport_menu.append(Some("Export Selection to _RTF…"), Some("win.export-rtf"));
    importexport_menu.append(Some("Export Selection to T_eX…"), Some("win.export-latex"));
    importexport_menu.append(
        Some("Export _Project to HTML…"),
        Some("win.export-project-html"),
    );
    importexport_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    importexport_menu.append(Some("_Import MSVC Project…"), Some("win.import-msvc"));
    importexport_menu.append(Some("_Import Code::Blocks Project…"), Some("win.import-cb"));
    file_menu.append_submenu(Some("_Import/Export"), &importexport_menu);
    file_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    file_menu.append(Some("_Print"), Some("win.print"));
    file_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    file_menu.append(Some("E_xit Dev-C++"), Some("win.quit"));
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
    edit_menu.append(
        Some("Toggle Inline Comme_nt"),
        Some("win.toggle-inline-comment"),
    );
    edit_menu.append(Some("_Indent"), Some("win.indent"));
    edit_menu.append(Some("Uninde_nt"), Some("win.unindent"));
    edit_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    edit_menu.append(Some("Insert _Date"), Some("win.insert-date"));
    edit_menu.append(
        Some("Insert Comment _Header"),
        Some("win.insert-comment-header"),
    );
    append_snippet_menu(&edit_menu, ui, state);
    edit_menu.append(Some("Complete _Code"), Some("win.complete"));
    edit_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    // Dev-C++ numbers the bookmarks 0–9 and offers both operations as
    // submenus; the unnumbered toggle/next stay on Ctrl+B / Ctrl+Shift+B and
    // on the toolbar, and keep the breakpoint in the Debug menu only.
    let toggle_sub = gio::Menu::new();
    let goto_sub = gio::Menu::new();
    for slot in 0..=9 {
        let label = slot.to_string();
        toggle_sub.append(
            Some(&label),
            Some(&format!("win.toggle-bookmark-slot::{slot}")),
        );
        goto_sub.append(
            Some(&label),
            Some(&format!("win.goto-bookmark-slot::{slot}")),
        );
    }
    edit_menu.append_submenu(Some("Toggle _Bookmark"), &toggle_sub);
    edit_menu.append_submenu(Some("Goto _Bookmark"), &goto_sub);
    edit_menu.append(Some("Add _To-Do"), Some("win.add-todo"));
    edit_menu.append(Some("_Swap Header/Source"), Some("win.swap-header-source"));
    edit_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    edit_menu.append(Some("Use _UTF-8 Encoding"), Some("win.toggle-utf8"));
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
    search_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    search_menu.append(Some("_Incremental Search"), Some("win.incremental-search"));
    search_menu.append(Some("Replace _All"), Some("win.replace-all"));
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
    // View → Toolbars: one checkbox per tool-bar panel, like the original's
    // `View → Tool Bars` submenu; the state mirrors the current visibility so
    // a menu rebuild after a recent-project change keeps the checks honest.
    let toolbars_menu = gio::Menu::new();
    for (name, panel_box) in &ui.toolbar_panels {
        let slug = name.to_lowercase().replace(' ', "-");
        let action =
            gio::SimpleAction::new_stateful(&slug, None, &panel_box.get_visible().to_variant());
        let panel = panel_box.clone();
        action.connect_activate(move |a, _| {
            let next = !a.state().and_then(|v| v.get::<bool>()).unwrap_or(true);
            a.set_state(&next.to_variant());
            panel.set_visible(next);
        });
        ui.action_group.add_action(&action);
        toolbars_menu.append(Some(name), Some(&format!("win.toolbar-{slug}")));
    }
    view_menu.append_submenu(Some("_Toolbars"), &toolbars_menu);
    view_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    // Dev-C++'s View → To-Do opens the panel; the list itself refreshes on
    // demand, because no file watcher tells us a TODO was typed.
    view_menu.append(Some("Refresh _To-Do List"), Some("win.refresh-todo"));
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
    build_menu.append(Some("_Run"), Some("win.run"));
    build_menu.append(Some("Compile and _Run"), Some("win.compile-run"));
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
    debug_menu.append(Some("_Attach to Process…"), Some("win.attach"));
    debug_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    debug_menu.append(Some("_Run"), Some("win.debug-run"));
    debug_menu.append(Some("_Continue"), Some("win.debug-continue"));
    debug_menu.append(Some("_Step"), Some("win.debug-step"));
    debug_menu.append(Some("Ne_xt"), Some("win.debug-next"));
    debug_menu.append(Some("_Finish"), Some("win.debug-finish"));
    debug_menu.append(Some("Sto_p"), Some("win.debug-stop"));
    debug_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    debug_menu.append(Some("_CPU Window…"), Some("win.cpu-window"));
    debug_menu.append(Some("Toggle _Breakpoint"), Some("win.toggle-breakpoint"));
    debug_menu.append(Some("_Watch Variable…"), Some("win.add-watch"));
    debug_menu.append(Some("_Evaluate…"), Some("win.evaluate"));
    debug_menu.append(Some("_Goto Breakpoint"), Some("win.goto-breakpoint"));
    menu.append_submenu(Some("De_bug"), &debug_menu);

    // --- Formatting --------------------------------------------------------
    // Dev-C++ has a dedicated AStyle menu with the current file and the
    // formatter options.
    let formatting_menu = gio::Menu::new();
    formatting_menu.append(Some("Format _Current File"), Some("win.format"));
    formatting_menu.append(Some("Formatting _Options…"), Some("win.format-options"));
    menu.append_submenu(Some("F_ormatting"), &formatting_menu);

    // --- Window ------------------------------------------------------------
    let window_menu = gio::Menu::new();
    window_menu.append(Some("_List…"), Some("win.window-list"));
    window_menu.append(Some("_Next"), Some("win.next-window"));
    window_menu.append(Some("_Previous"), Some("win.previous-window"));
    window_menu.append(Some("_Full Screen"), Some("win.fullscreen"));
    menu.append_submenu(Some("_Window"), &window_menu);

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
    tools_menu.append(Some("_Environment Options…"), Some("win.env-options"));
    // The original keeps the editor settings under Tools → Editor Options;
    // the clone had parked it in View as "Editor Configuration…".
    tools_menu.append(Some("_Editor Options…"), Some("win.editor-config"));
    tools_menu.append(Some("_Format Source"), Some("win.format"));
    tools_menu.append(Some("_Toolchain…"), Some("win.tools"));
    tools_menu.append(Some("_Configure Tools…"), Some("win.configure-tools"));
    menu.append_submenu(Some("_Tools"), &tools_menu);

    // --- Help --------------------------------------------------------------
    let help_menu = gio::Menu::new();
    help_menu.append(Some("_Help"), Some("win.help"));
    help_menu.append(Some("_Tips of the Day"), Some("win.tips"));
    help_menu.append_item(&gio::MenuItem::new(None, Some("separator")));
    help_menu.append(Some("_About"), Some("win.about"));
    menu.append_submenu(Some("_Help"), &help_menu);

    // GTK4 has no classic `TMainMenu` widget. `PopoverMenuBar` is the GTK
    // equivalent: it renders a permanent row of menu buttons. Dev-C++ places
    // that row under the title bar, not inside it, so the bar is a child of
    // the main vertical box.
    ui.menu_bar.set_menu_model(Some(&menu));

    let _ = state;
}

/// Builds the tool bar: eight grouped panels separated by vertical
/// separators, mirroring Dev-C++ 6.3's `MainToolBtn`, `RunToolBtn`,
/// `ProjectToolBtn`, `EditToolBtn`, `SearchToolBtn`, `SpecialToolBtn`,
/// the compiler combo and the class-browser button.
///
/// Returns the tool bar plus the panel boxes by name so the View → Toolbars
/// checkboxes can hide individual groups.
fn build_toolbar(state: &Rc<RefCell<AppState>>) -> (gtk::Box, Vec<(String, gtk::Box)>) {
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

    let mut panels: Vec<(String, gtk::Box)> = Vec::new();
    let mut group = |name: &str, buttons: Vec<gtk::Button>| {
        let box_ = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        box_.set_margin_end(4);
        for b in buttons {
            box_.append(&b);
        }
        toolbar.append(&box_);
        toolbar.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        panels.push((name.to_string(), box_));
    };

    group(
        "Main",
        vec![
            button("document-new", "New source file", "win.new-file"),
            button("document-open", "Open project", "win.open"),
            button("document-save", "Save", "win.save"),
            button("document-save-all", "Save all", "win.save-all"),
            button("window-close", "Close", "win.close-tab"),
            button("edit-clear-all-symbolic", "Close all", "win.close-all-tabs"),
            button("document-print-symbolic", "Print", "win.print"),
        ],
    );
    group(
        "Compile and Run",
        vec![
            button("emblem-system-symbolic", "Compile", "win.build"),
            button("media-playback-start-symbolic", "Run", "win.run"),
            button(
                "media-playback-start-symbolic",
                "Compile and run",
                "win.compile-run",
            ),
            button("view-refresh", "Rebuild all", "win.rebuild"),
            button("debug-run", "Debug", "win.debug"),
            button("media-playback-stop-symbolic", "Stop", "win.stop-build"),
            button("applications-system-symbolic", "Profile", "win.profile"),
            button(
                "dialog-information-symbolic",
                "Profiling Info",
                "win.profiling-info",
            ),
        ],
    );
    group(
        "Project",
        vec![
            button("document-new-symbolic", "New unit", "win.new-unit"),
            button("list-add-symbolic", "Add file to project", "win.add-file"),
            button(
                "list-remove-symbolic",
                "Remove file from project",
                "win.remove-file",
            ),
            button(
                "preferences-system-symbolic",
                "Project options",
                "win.project-options",
            ),
        ],
    );
    group(
        "Edit",
        vec![
            button("edit-undo", "Undo", "win.undo"),
            button("edit-redo", "Redo", "win.redo"),
        ],
    );
    group(
        "Search",
        vec![
            button("edit-find", "Find", "win.find"),
            button("edit-replace", "Replace", "win.replace"),
            button("go-next-symbolic", "Find next", "win.find-next"),
            button("go-jump", "Go to line", "win.goto-line"),
        ],
    );

    // The Specials panel mixes plain buttons with a menu button (the
    // original's Insert button opens a snippet menu), so it is assembled by
    // hand instead of through the `group` helper.
    let insert = gtk::MenuButton::new();
    insert.set_tooltip_text(Some("Insert"));
    insert.set_icon_name("insert-link-symbolic");
    let insert_menu = gio::Menu::new();
    insert_menu.append(Some("Insert _Date"), Some("win.insert-date"));
    insert_menu.append(
        Some("Insert Comment _Header"),
        Some("win.insert-comment-header"),
    );
    insert.set_menu_model(Some(&insert_menu));
    let specials = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    specials.set_margin_end(4);
    specials.append(&insert);
    specials.append(&button(
        "starred-symbolic",
        "Toggle bookmark",
        "win.toggle-bookmark",
    ));
    specials.append(&button(
        "bookmark-new-symbolic",
        "Go to bookmark",
        "win.edit-goto-bookmark",
    ));
    toolbar.append(&specials);
    toolbar.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    panels.push(("Specials".to_string(), specials));

    // Compiler combo: the toolchain sets found on PATH, like the original's
    // compiler-set dropdown. Switching writes the choice into the config.
    let sets: [(&str, &str); 2] = [("g++", "GNU G++ (g++)"), ("clang++", "Clang (clang++)")];
    let mut labels: Vec<&'static str> = Vec::new();
    let mut commands: Vec<&'static str> = Vec::new();
    for (command, label) in sets {
        let found = std::process::Command::new(command)
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if found {
            labels.push(label);
            commands.push(command);
        }
    }
    if commands.is_empty() {
        labels.push("No compiler found");
        commands.push("g++");
    }
    let combo = gtk::DropDown::new(
        Some(gtk::StringList::new(&labels)),
        None::<&gtk::ClosureExpression>,
    );
    combo.set_selected(0);
    combo.set_tooltip_text(Some("Compiler set"));
    let combo_state = Rc::clone(state);
    let combo_commands = commands;
    combo.connect_selected_notify(move |combo| {
        let command = combo_commands[combo.selected() as usize];
        let mut app_state = combo_state.borrow_mut();
        app_state.config.build.cpp_compiler = command.to_string();
        app_state.config.build.linker = command.to_string();
        let _ = app_state.config.save();
    });
    let compilers = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    compilers.set_margin_end(4);
    compilers.set_valign(gtk::Align::Center);
    compilers.append(&combo);
    toolbar.append(&compilers);
    toolbar.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    panels.push(("Compilers".to_string(), compilers));

    // The Classes panel is appended without the `group` helper: the helper
    // still borrows `panels`, and this is the last panel of the bar.
    let classes = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    classes.set_margin_end(4);
    classes.append(&button(
        "folder-symbolic",
        "Class browser",
        "win.show-classes",
    ));
    toolbar.append(&classes);
    toolbar.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    panels.push(("Classes".to_string(), classes));

    (toolbar, panels)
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

/// Right-click on the project tree: Dev-C++'s `UnitPopup` — open, remove or
/// inspect a unit; folders and the project root offer "Add File to Project…".
fn install_project_popup(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let controller = gtk::GestureClick::new();
    controller.set_button(gdk::BUTTON_SECONDARY);
    let ui_popup = Rc::clone(ui);
    let state_popup = Rc::clone(state);
    controller.connect_pressed(move |gesture, _, x, y| {
        let hit = ui_popup.project_panel.view.path_at_pos(x as i32, y as i32);
        if let Some((Some(path), _, _, _)) = hit {
            project_popup(&ui_popup, &state_popup, &path, x, y);
        }
        gesture.set_state(gtk::EventSequenceState::Claimed);
    });
    ui.project_panel.view.add_controller(controller);
}

/// Resolves a tree row to a path and shows the `UnitPopup` menu for it.
fn project_popup(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>, path: &gtk::TreePath, x: f64, y: f64) {
    let Some(name) = panels::row_path(&ui.project_panel.view, path) else {
        return;
    };
    let base = state
        .borrow()
        .project
        .as_ref()
        .map_or_else(|| PathBuf::from("."), |p| p.directory());
    let candidate = if name.is_absolute() {
        name
    } else {
        base.join(name)
    };
    let menu = gio::Menu::new();
    // `gio::MenuItem` carries no callback, so the per-row closures live in a
    // throwaway action group on the tree view, named like the `win.*` menus.
    let group = gio::SimpleActionGroup::new();
    if candidate.is_file() {
        let ui_open = Rc::clone(ui);
        let state_open = Rc::clone(state);
        let open_path = candidate.clone();
        let open = gio::SimpleAction::new("open", None);
        open.connect_activate(move |_, _| {
            open_file(&ui_open, &state_open, &open_path);
        });
        group.add_action(&open);
        menu.append(Some("_Open"), Some("unit.open"));
        let ui_remove = Rc::clone(ui);
        let state_remove = Rc::clone(state);
        let remove_path = candidate.clone();
        let remove = gio::SimpleAction::new("remove", None);
        remove.connect_activate(move |_, _| {
            remove_project_unit(&ui_remove, &state_remove, &remove_path);
        });
        group.add_action(&remove);
        menu.append(Some("_Remove from Project"), Some("unit.remove"));
        let ui_props = Rc::clone(ui);
        let props_path = candidate.clone();
        let props = gio::SimpleAction::new("props", None);
        props.connect_activate(move |_, _| {
            show_file_properties_at(&ui_props, &props_path);
        });
        group.add_action(&props);
        menu.append(Some("File _Properties…"), Some("unit.props"));
    } else {
        let ui_add = Rc::clone(ui);
        let state_add = Rc::clone(state);
        let add = gio::SimpleAction::new("add", None);
        add.connect_activate(move |_, _| {
            add_project_file(&ui_add, &state_add);
        });
        group.add_action(&add);
        menu.append(Some("_Add File to Project…"), Some("unit.add"));
    }
    ui.project_panel
        .view
        .insert_action_group("unit", Some(&group));
    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_parent(&ui.project_panel.view);
    popover.set_has_arrow(false);
    popover.connect_closed(|popover| popover.unparent());
    popover.set_pointing_to(Some(&gdk::Rectangle::new(
        x.max(0.0) as i32,
        y.max(0.0) as i32,
        1,
        1,
    )));
    popover.popup();
    // A manually popped menu does not inherit focus; take it so arrow keys
    // navigate the items (and the keyboard-only verification hook works).
    popover.grab_focus();
}

/// Tree path of the first file row, for the `DEVCP_CONTEXT_MENU=tree` hook:
/// descends to the deepest first child (project root → folder → unit).
fn first_file_row(store: &gtk::TreeStore) -> Option<gtk::TreePath> {
    let mut current = store.iter_nth_child(None, 0)?;
    let mut path = store.path(&current);
    while let Some(child) = store.iter_nth_child(Some(&current), 0) {
        current = child;
        path = store.path(&current);
    }
    Some(path)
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
    // The editor's context menu is not installed here: it lives on every
    // editor view (`install_editor_context_menu`) so that right-clicks on the
    // output panels reach the MessagePopup instead of stacking two menus.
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
    let sel_field = ui.sel_field.clone();
    let lines_field = ui.lines_field.clone();
    let length_field = ui.length_field.clone();
    let enc_field = ui.enc_field.clone();
    // Paint the position before the first caret move, otherwise a freshly
    // opened tab shows an empty field until the user types.
    let (line, column) = (editor.cursor_line(), editor.cursor_column());
    let update = {
        let editor = Rc::clone(editor);
        move |line: u32, column: u32| {
            field.set_text(&format!("Line: {line} Col: {column}"));
            lines_field.set_text(&format!("Lines: {}", editor.buffer.line_count()));
            // `char_count` counts the buffer's trailing newline too, which
            // makes an empty file read as 1; the original shows the text
            // length, so count characters of the text itself.
            length_field.set_text(&format!("Length: {}", editor.text().chars().count()));
            let sel = if editor.buffer.has_selection() {
                let (start, end) = editor.selection_bounds();
                (end.offset() - start.offset()).unsigned_abs()
            } else {
                0
            };
            sel_field.set_text(&format!("Sel: {sel}"));
            enc_field.set_text(&format!(
                "{} · {}",
                if *editor.doc_utf8.borrow() {
                    "UTF-8"
                } else {
                    "ANSI"
                },
                editor.doc_eol.borrow()
            ));
        }
    };
    update(line, column);
    editor.on_cursor_moved(update);
}

/// Wires the editor view's right-click to the Dev-C++ `EditorPopup`.
///
/// Each tab gets its own gesture so the menu opens over the editor that was
/// clicked, and output panels keep their own MessagePopup.
fn install_editor_context_menu(editor: &Rc<Editor>, ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let ui_click = Rc::clone(ui);
    let state_click = Rc::clone(state);
    let editor_gesture = Rc::clone(editor);
    let controller = gtk::GestureClick::new();
    controller.set_button(gdk::BUTTON_SECONDARY);
    controller.connect_pressed(move |_, _, x, y| {
        show_context_menu(
            &ui_click,
            &state_click,
            editor_gesture.view.upcast_ref::<gtk::TextView>(),
            x,
            y,
        );
    });
    editor.view.add_controller(controller);
}

/// Opens `path` in the editor, reusing an already open tab.
fn open_file(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>, path: &Path) {
    crate::welcome::dismiss(ui);
    let index = Rc::clone(&state.borrow().index);
    let cfg = state.borrow().config.editor.clone();
    let editor = Editor::new(path, index);
    install_editor_context_menu(&editor, ui, state);
    // The `utf8` option decides how the file is decoded; a document already
    // loaded as UTF-8 is re-read when the option is off.
    if !cfg.utf8 {
        editor.doc_utf8.replace(false);
        editor.load();
    }
    attach_cursor_field(&editor, ui);
    editor.apply_language();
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
    let title = tab_title(&editor);
    let page = ui
        .notebook
        .append_page(&editor.widget, Some(&gtk::Label::new(Some(&title))));
    ui.notebook.set_current_page(Some(page));
    watch_tab_modification(ui, &editor);
    state.borrow_mut().editors.push(editor);
    if let Some(editor) = current_editor(ui, state) {
        editor.view.grab_focus();
    }
}

/// Opens a new in-memory editor tab, like Dev-C++'s "New Source" before the
/// first save. The path is empty until Save As picks one.
fn open_new_editor(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    crate::welcome::dismiss(ui);
    let index = Rc::clone(&state.borrow().index);
    let editor = Editor::new(Path::new(""), index);
    install_editor_context_menu(&editor, ui, state);
    attach_cursor_field(&editor, ui);
    {
        let cfg = state.borrow().config.editor.clone();
        editor.apply_editor_config(&cfg);
        editor.doc_utf8.replace(cfg.utf8);
    }
    let page = ui.notebook.append_page(
        &editor.widget,
        Some(&gtk::Label::new(Some(&tab_title(&editor)))),
    );
    ui.notebook.set_current_page(Some(page));
    watch_tab_modification(ui, &editor);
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
    let Some(diag) = ui.output_panel.first_error() else {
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
            // The CPU window mirrors registers/disassembly events; on every
            // stop it asks for a fresh snapshot, like Dev-C++ does.
            if let Some(cpu) = state_clone.borrow().cpu.as_ref() {
                cpu.handle_event(event);
            }
            if matches!(event, DebugEvent::State(DebugState::Stopped)) {
                let app_state = state_clone.borrow();
                if app_state.cpu.is_some() {
                    if let Some(debugger) = app_state.debugger.as_ref() {
                        let _ = debugger.refresh_registers();
                        let _ = debugger.disassemble(32);
                    }
                }
            }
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
    ui.compile_progress.set_visible(true);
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
            ui_clone.compile_progress.set_visible(false);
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

fn run_existing_project_now(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    start_build(ui, state, RunMode::Run, "Running…");
}

fn compile_and_run_project_now(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    start_build(ui, state, RunMode::CompileAndRun, "Compiling…");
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

/// Opens (or re-focuses) the CPU window. The toolbar buttons call back into
/// the session held in `state`; the window itself never touches GDB.
fn open_cpu_window(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let mut app = state.borrow_mut();
    if app.cpu.is_none() {
        let step: Rc<dyn Fn(bool)> = {
            let state_step = Rc::clone(state);
            Rc::new(move |over: bool| {
                if let Some(debugger) = state_step.borrow().debugger.as_ref() {
                    let _ = if over {
                        debugger.next_instruction()
                    } else {
                        debugger.step_instruction()
                    };
                }
            })
        };
        let refresh: Rc<dyn Fn()> = {
            let state_refresh = Rc::clone(state);
            Rc::new(move || {
                if let Some(debugger) = state_refresh.borrow().debugger.as_ref() {
                    let _ = debugger.refresh_registers();
                    let _ = debugger.disassemble(32);
                }
            })
        };
        app.cpu = Some(cpu::CpuWindow::new(&ui.window, step, refresh));
    }
    if let Some(window) = app.cpu.as_ref() {
        window.show();
    }
}

/// Attaches GDB to a running process by PID (report P2: Attach to Process).
/// Dev-C++ has no GUI for this; the clone offers the minimal PID dialog.
fn attach_process_dialog(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let dialog = gtk::Window::builder()
        .title("Attach to Process")
        .transient_for(&ui.window)
        .modal(true)
        .resizable(false)
        .default_width(380)
        .build();
    let grid = gtk::Grid::new();
    grid.set_margin_start(12);
    grid.set_margin_end(12);
    grid.set_margin_top(12);
    grid.set_margin_bottom(12);
    grid.set_row_spacing(6);
    grid.set_column_spacing(8);
    let label = gtk::Label::builder()
        .label("Process ID:")
        .halign(gtk::Align::Start)
        .xalign(0.0)
        .build();
    grid.attach(&label, 0, 0, 1, 1);
    let entry = gtk::Entry::new();
    entry.set_width_chars(12);
    entry.set_activates_default(true);
    grid.attach(&entry, 1, 0, 1, 1);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    let attach_button = gtk::Button::with_label("Attach");
    attach_button.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&attach_button);
    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.append(&grid);
    root.append(&buttons);
    dialog.set_child(Some(&root));

    let dialog_cancel = dialog.clone();
    cancel.connect_clicked(move |_| dialog_cancel.close());
    let entry_attach = entry.clone();
    let dialog_attach = dialog.clone();
    let ui_attach = Rc::clone(ui);
    let state_attach = Rc::clone(state);
    attach_button.connect_clicked(move |_| {
        let pid: u32 = match entry_attach.text().trim().parse() {
            Ok(pid) => pid,
            Err(_) => {
                panels::show_error(
                    &ui_attach.window,
                    "Attach to Process",
                    "Enter a numeric PID.",
                );
                return;
            }
        };
        let gdb = state_attach.borrow().toolchain.debugger.command.clone();
        match Debugger::start(&gdb) {
            Ok(debugger) => {
                if let Err(e) = debugger.attach(pid) {
                    panels::show_error(&ui_attach.window, "Attach failed", &e.to_string());
                    return;
                }
                ui_attach
                    .debug_panel
                    .append(&format!("Attached to process {pid}"));
                state_attach.borrow_mut().debugger = Some(debugger);
                poll_debugger(&ui_attach, &state_attach);
                panels::set_status(&ui_attach.statusbar, &format!("Attached to PID {pid}"));
                dialog_attach.close();
            }
            Err(e) => panels::show_error(
                &ui_attach.window,
                "Cannot start the debugger",
                &e.to_string(),
            ),
        }
    });
    dialog.present();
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

/// Moves the caret to the next breakpoint known by the debugger.
fn goto_next_breakpoint(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let app_state = state.borrow();
    let Some(debugger) = app_state.debugger.as_ref() else {
        panels::set_status(&ui.statusbar, "Start the debugger first");
        return;
    };
    let breakpoints = debugger.breakpoints();
    drop(app_state);
    if breakpoints.is_empty() {
        panels::set_status(&ui.statusbar, "No breakpoints");
        return;
    }
    let current = current_editor(ui, state)
        .map(|editor| (editor.path.borrow().clone(), editor.cursor_line()))
        .unwrap_or_default();
    let next = breakpoints
        .iter()
        .find(|bp| (bp.location.file.clone(), bp.location.line) > current)
        .or_else(|| breakpoints.first());
    let Some(bp) = next else {
        return;
    };
    if bp.location.file.is_file() {
        open_file(ui, state, &bp.location.file);
    }
    if let Some(editor) = current_editor(ui, state) {
        editor.goto_line(bp.location.line);
    }
    panels::set_status(
        &ui.statusbar,
        &format!(
            "Breakpoint at {}:{}",
            bp.location.file.display(),
            bp.location.line
        ),
    );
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
    panels::esc_close(&dialog);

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

    // Template picker: one row per template (name + description), like the
    // original's icon list; the selected row drives the language radios.
    grid.append(&gtk::Label::new(Some("Project type")));
    let template_list = gtk::ListBox::new();
    template_list.set_selection_mode(gtk::SelectionMode::Browse);
    let mut template_rows: Vec<gtk::ListBoxRow> = Vec::new();
    for template in templates::TEMPLATES {
        let row = gtk::ListBoxRow::new();
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_top(4)
            .margin_bottom(4)
            .build();
        let name = gtk::Label::new(Some(template.name));
        name.set_xalign(0.0);
        name.add_css_class("heading");
        column.append(&name);
        let description = gtk::Label::new(Some(template.description));
        description.set_xalign(0.0);
        description.set_wrap(true);
        description.set_wrap_mode(gtk::pango::WrapMode::Word);
        description.add_css_class("dim-label");
        column.append(&description);
        row.set_child(Some(&column));
        template_list.append(&row);
        template_rows.push(row);
    }
    let list_scroller = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .propagate_natural_height(true)
        .min_content_height(220)
        .child(&template_list)
        .build();
    grid.append(&list_scroller);
    // The first template starts selected, like the original's list.
    template_list.select_row(template_rows.first());

    // Language radios: the original's "C++ project / C project" pair. The
    // template default selects one until the user overrides it.
    let language_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(12)
        .build();
    let cpp_radio = gtk::CheckButton::with_label("C++ project");
    let c_radio = gtk::CheckButton::with_label("C project");
    c_radio.set_group(Some(&cpp_radio));
    cpp_radio.set_active(templates::TEMPLATES[0].default_cpp);
    language_row.append(&cpp_radio);
    language_row.append(&c_radio);
    grid.append(&language_row);

    let make_default = gtk::CheckButton::with_label("Make default language");
    make_default.set_tooltip_text(Some(
        "Store the chosen language as the project default instead of the template's own.",
    ));
    grid.append(&make_default);

    let rows_for_selection = template_rows.clone();
    let cpp_radio_selection = cpp_radio.clone();
    let c_radio_selection = c_radio.clone();
    template_list.connect_selected_rows_changed(move |list| {
        let Some(selected) = list.selected_row() else {
            return;
        };
        let Some(index) = rows_for_selection
            .iter()
            .position(|row| row.downgrade() == selected.downgrade())
        else {
            return;
        };
        if let Some(template) = templates::TEMPLATES.get(index) {
            // Exactly one radio stays lit, mirroring the template language.
            cpp_radio_selection.set_active(template.default_cpp);
            c_radio_selection.set_active(!template.default_cpp);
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
    // The original carries a Help button beside Cancel.
    let help = gtk::Button::with_label("Help");
    header.pack_start(&help);
    let help_window = ui.window.clone();
    help.connect_clicked(move |_| {
        panels::show_info(
            &help_window,
            "New Project",
            "Pick a template, name the project and choose a folder.\n\
             The language radios override the template's own language when\n\
             \"Make default language\" is checked.",
        );
    });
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
    let list_create = template_list.clone();
    let rows_create = template_rows.clone();
    let cpp_create = cpp_radio.clone();
    let make_default_create = make_default.clone();
    let folder_create = folder_entry.clone();
    let ui_create = Rc::clone(ui);
    let state_create = Rc::clone(state);
    let create_trigger = {
        let ui_create = Rc::clone(&ui_create);
        let state_create = Rc::clone(&state_create);
        let dialog_create = dialog_create.clone();
        let name_create = name_create.clone();
        let list_create = list_create.clone();
        let rows_create = rows_create.clone();
        let cpp_create = cpp_create.clone();
        let make_default_create = make_default_create.clone();
        let folder_create = folder_create.clone();
        move || {
            let index = list_create
                .selected_row()
                .and_then(|selected| {
                    rows_create
                        .iter()
                        .position(|row| row.downgrade() == selected.downgrade())
                })
                .unwrap_or(0);
            create_project_from_wizard(
                &ui_create,
                &state_create,
                &dialog_create,
                &WizardFields {
                    name: &name_create,
                    template_index: index,
                    language_cpp: cpp_create.is_active(),
                    make_default: make_default_create.is_active(),
                    folder: &folder_create,
                },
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

/// The wizard's editable state, bundled so the create function stays
/// within the clippy argument limit.
struct WizardFields<'a> {
    name: &'a gtk::Entry,
    template_index: usize,
    language_cpp: bool,
    make_default: bool,
    folder: &'a gtk::Entry,
}

/// Validates the wizard fields, creates the project and opens it.
fn create_project_from_wizard(
    ui: &Rc<Ui>,
    state: &Rc<RefCell<AppState>>,
    dialog: &gtk::Window,
    fields: &WizardFields,
) {
    let name = fields.name.text().trim().to_string();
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
    let folder_text = fields.folder.text().trim().to_string();
    if folder_text.is_empty() {
        panels::show_error(
            &ui.window,
            "No location",
            "Choose a folder for the project.",
        );
        return;
    }
    let folder = PathBuf::from(folder_text);
    let Some(template) = templates::TEMPLATES.get(fields.template_index) else {
        panels::show_error(&ui.window, "No template", "The chosen template is unknown.");
        return;
    };
    let language_override = fields.make_default.then_some(fields.language_cpp);
    if adopt_project(ui, state, template, &name, &folder, language_override) {
        dialog.close();
    }
}

/// Creates `name.dev` from `template` under `folder`, loads it and adopts it
/// into the window — the shared tail of the wizard and File → New → Template.
///
/// Returns whether the project was adopted, so the caller knows whether to
/// close its dialog.
fn adopt_project(
    ui: &Rc<Ui>,
    state: &Rc<RefCell<AppState>>,
    template: &templates::Template,
    name: &str,
    folder: &Path,
    language_override: Option<bool>,
) -> bool {
    match templates::create(template, name, folder) {
        Ok(dev_path) => match Project::load(&dev_path) {
            Ok(mut project) => {
                // "Make default language" stores the radio choice as the
                // project default (and follows with the linker) instead of
                // the template's own language; per-unit flags keep the
                // template's values and stay editable per unit.
                if let Some(cpp) = language_override {
                    project.options.use_gpp = cpp;
                    project.options.linker_cmd = if cpp { "g++" } else { "gcc" }.to_string();
                    if let Err(e) = project.save() {
                        panels::show_error(
                            &ui.window,
                            "Cannot save project",
                            &format!("{e}\nThe language choice was not written to the .dev file."),
                        );
                    }
                }
                ui.project_panel.set_project(&project);
                let symbol_index = parse_project_status(ui, &project);
                ui.class_panel.set_index(&symbol_index);
                *state.borrow_mut().index.borrow_mut() = symbol_index;
                state.borrow_mut().project = Some(project);
                refresh_todo(ui, state);
                remember_project(ui, state, &dev_path);
                open_project_sources(ui, state);
                true
            }
            Err(e) => {
                panels::show_error(&ui.window, "Cannot open project", &e.to_string());
                false
            }
        },
        Err(e) => {
            panels::show_error(&ui.window, "Cannot create project", &e.to_string());
            false
        }
    }
}

/// File → New → Template: asks for the project name and folder, then creates
/// the project through the same path as the wizard.
fn create_project_from_template(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>, index: usize) {
    let Some(template) = templates::TEMPLATES.get(index) else {
        return;
    };
    let dialog = gtk::Window::builder()
        .title(format!("New project from “{}”", template.name))
        .modal(true)
        .transient_for(&ui.window)
        .default_width(440)
        .resizable(false)
        .build();
    panels::esc_close(&dialog);

    let grid = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    grid.append(&gtk::Label::new(Some("Project name")));
    let name_entry = gtk::Entry::builder()
        .activates_default(true)
        .placeholder_text("my-project")
        .build();
    grid.append(&name_entry);
    grid.append(&gtk::Label::new(Some("Location")));
    let default_location = std::env::var("HOME")
        .map(|home| Path::new(&home).join("projects"))
        .unwrap_or_else(|_| PathBuf::from("projects"));
    let folder_entry = gtk::Entry::builder()
        .placeholder_text("~/projects")
        .text(default_location.display().to_string())
        .build();
    grid.append(&folder_entry);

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

    let dialog_cancel = dialog.clone();
    cancel.connect_clicked(move |_| dialog_cancel.close());
    let dialog_create = dialog.clone();
    let name_create = name_entry.clone();
    let folder_create = folder_entry.clone();
    let ui_create = Rc::clone(ui);
    let state_create = Rc::clone(state);
    let create_trigger = {
        let ui_create = Rc::clone(&ui_create);
        let state_create = Rc::clone(&state_create);
        let dialog_create = dialog_create.clone();
        let name_create = name_create.clone();
        let folder_create = folder_create.clone();
        move || {
            let name = name_create.text().trim().to_string();
            if name.is_empty() || name.contains('/') || name.contains('\\') {
                panels::show_error(
                    &ui_create.window,
                    "Invalid name",
                    "The project name must be non-empty and free of path separators.",
                );
                return;
            }
            let folder_text = folder_create.text().trim().to_string();
            if folder_text.is_empty() {
                panels::show_error(&ui_create.window, "No location", "Choose a folder.");
                return;
            }
            if adopt_project(
                &ui_create,
                &state_create,
                template,
                &name,
                Path::new(&folder_text),
                // The Template dialog has no language radios; the template's
                // own default stands.
                None,
            ) {
                dialog_create.close();
            }
        }
    };
    create.connect_clicked({
        let trigger = create_trigger.clone();
        move |_| trigger()
    });
    name_entry.connect_activate(move |_| create_trigger());

    dialog.present();
}

/// The header Dev-C++'s "New → Class" generates for `name`.
#[must_use]
fn class_header(name: &str) -> String {
    let guard = name.to_ascii_uppercase();
    format!(
        "// {name}.h\n\
         #ifndef {guard}_H\n\
         #define {guard}_H\n\
         \n\
         class {name} {{\n\
         public:\n\
         \t{name}();\n\
         \t~{name}();\n\
         }};\n\
         \n\
         #endif // {guard}_H\n"
    )
}

/// The implementation file Dev-C++'s "New → Class" generates for `name`.
#[must_use]
fn class_source(name: &str) -> String {
    format!(
        "// {name}.cpp\n\
         #include \"{name}.h\"\n\
         \n\
         {name}::{name}() {{\n\
         }}\n\
         \n\
         {name}::~{name}() {{\n\
         }}\n"
    )
}

/// File → New → Class: writes a `Name.h`/`Name.cpp` pair into the project
/// folder (or the active file's folder), registers both units and opens them.
/// Shared chrome for the New Function/Variable dialogs: a name entry and a
/// type entry with Cancel/Create; `create` receives the trimmed values and
/// returns whether the dialog should close (invalid input keeps it open).
fn stub_dialog(
    ui: &Rc<Ui>,
    title: &str,
    name_label: &str,
    name_placeholder: &str,
    type_label: &str,
    type_placeholder: &str,
    create: impl Fn(&str, &str) -> bool + 'static,
) {
    let dialog = gtk::Window::builder()
        .title(title)
        .modal(true)
        .transient_for(&ui.window)
        .default_width(320)
        .resizable(false)
        .build();
    panels::esc_close(&dialog);

    let grid = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    grid.append(&gtk::Label::new(Some(name_label)));
    let name_entry = gtk::Entry::builder()
        .activates_default(true)
        .placeholder_text(name_placeholder)
        .build();
    grid.append(&name_entry);
    grid.append(&gtk::Label::new(Some(type_label)));
    let type_entry = gtk::Entry::builder()
        .activates_default(true)
        .placeholder_text(type_placeholder)
        .build();
    grid.append(&type_entry);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    let header = gtk::HeaderBar::builder().build();
    let cancel = gtk::Button::with_label("Cancel");
    let create_button = gtk::Button::with_label("Create");
    create_button.add_css_class("suggested-action");
    header.pack_start(&cancel);
    header.pack_end(&create_button);
    dialog.set_titlebar(Some(&header));
    content.append(&grid);
    dialog.set_child(Some(&content));

    let dialog_cancel = dialog.clone();
    cancel.connect_clicked(move |_| dialog_cancel.close());
    let name_create = name_entry.clone();
    let type_create = type_entry.clone();
    let dialog_create = dialog.clone();
    let do_create = Rc::new(move || {
        if create(name_create.text().trim(), type_create.text().trim()) {
            dialog_create.close();
        }
    });
    create_button.connect_clicked({
        let do_create = Rc::clone(&do_create);
        move |_| do_create()
    });
    // Enter in either entry confirms, like the original dialogs.
    name_entry.connect_activate({
        let do_create = Rc::clone(&do_create);
        move |_| do_create()
    });
    type_entry.connect_activate({
        let do_create = Rc::clone(&do_create);
        move |_| do_create()
    });
    dialog.present();
}

/// File → New → Function: asks for the name and return type and inserts the
/// stub at the caret of the active editor, like Dev-C++'s dialog.
fn new_function_dialog(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(editor) = current_editor(ui, state) else {
        show_info(&ui.window, "No file", "Open a file first.");
        return;
    };
    stub_dialog(
        ui,
        "New function",
        "Function name",
        "myFunction",
        "Return type",
        "int",
        move |name, ftype| {
            if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return false;
            }
            let ftype = if ftype.is_empty() { "void" } else { ftype };
            editor.insert_at_cursor(&format!("{ftype} {name}(void)\n{{\n}}\n"));
            true
        },
    );
}

/// File → New → Variable: asks for the name and type and inserts the
/// declaration at the caret of the active editor.
fn new_variable_dialog(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(editor) = current_editor(ui, state) else {
        show_info(&ui.window, "No file", "Open a file first.");
        return;
    };
    stub_dialog(
        ui,
        "New variable",
        "Variable name",
        "count",
        "Type",
        "int",
        move |name, ftype| {
            if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return false;
            }
            let ftype = if ftype.is_empty() { "int" } else { ftype };
            editor.insert_at_cursor(&format!("{ftype} {name};\n"));
            true
        },
    );
}

fn create_class_pair(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let dialog = gtk::Window::builder()
        .title("New class")
        .modal(true)
        .transient_for(&ui.window)
        .default_width(360)
        .resizable(false)
        .build();
    panels::esc_close(&dialog);

    let grid = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    grid.append(&gtk::Label::new(Some("Class name")));
    let name_entry = gtk::Entry::builder()
        .activates_default(true)
        .placeholder_text("MyClass")
        .build();
    grid.append(&name_entry);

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

    let dialog_cancel = dialog.clone();
    cancel.connect_clicked(move |_| dialog_cancel.close());
    let dialog_create = dialog.clone();
    let name_create = name_entry.clone();
    let ui_create = Rc::clone(ui);
    let state_create = Rc::clone(state);
    let create_trigger = {
        let ui_create = Rc::clone(&ui_create);
        let state_create = Rc::clone(&state_create);
        let dialog_create = dialog_create.clone();
        let name_create = name_create.clone();
        move || {
            let name = name_create.text().trim().to_string();
            if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                panels::show_error(
                    &ui_create.window,
                    "Invalid class name",
                    "The class name must be a non-empty identifier.",
                );
                return;
            }
            // Target folder: the open project's, else the active file's,
            // else the home directory.
            let folder = {
                let app_state = state_create.borrow();
                app_state
                    .project
                    .as_ref()
                    .map(|project| project.directory())
                    .or_else(|| {
                        current_editor(&ui_create, &state_create).map(|editor| {
                            editor
                                .path
                                .borrow()
                                .parent()
                                .filter(|p| !p.as_os_str().is_empty())
                                .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
                        })
                    })
                    .unwrap_or_else(|| PathBuf::from("."))
            };
            let header_path = folder.join(format!("{name}.h"));
            let source_path = folder.join(format!("{name}.cpp"));
            if header_path.exists() || source_path.exists() {
                panels::show_error(
                    &ui_create.window,
                    "Class exists",
                    &format!(
                        "{} or {} already exists.",
                        header_path.display(),
                        source_path.display()
                    ),
                );
                return;
            }
            if let Err(e) = std::fs::write(&header_path, class_header(&name)) {
                panels::show_error(&ui_create.window, "Cannot write class", &e.to_string());
                return;
            }
            if let Err(e) = std::fs::write(&source_path, class_source(&name)) {
                panels::show_error(&ui_create.window, "Cannot write class", &e.to_string());
                return;
            }
            // Register both units in the open project and rebuild the tree.
            {
                let mut app_state = state_create.borrow_mut();
                if let Some(project) = app_state.project.as_mut() {
                    project.add_unit(Unit {
                        file_name: format!("{name}.h"),
                        folder: String::new(),
                        compile: false,
                        compile_cpp: None,
                        link: false,
                        ..Unit::default()
                    });
                    project.add_unit(Unit {
                        file_name: format!("{name}.cpp"),
                        folder: String::new(),
                        compile: true,
                        compile_cpp: Some(true),
                        link: true,
                        ..Unit::default()
                    });
                    let _ = project.save();
                }
            }
            {
                let app_state = state_create.borrow();
                if let Some(project) = app_state.project.as_ref() {
                    ui_create.project_panel.set_project(project);
                }
            }
            dialog_create.close();
            open_file(&ui_create, &state_create, &header_path);
            open_file(&ui_create, &state_create, &source_path);
            panels::set_status(&ui_create.statusbar, "Class created");
        }
    };
    create.connect_clicked({
        let trigger = create_trigger.clone();
        move |_| trigger()
    });
    name_entry.connect_activate(move |_| create_trigger());

    dialog.present();
}

/// File → Save Project As: writes the `.dev` file to a new location and
/// adopts the new name, like `TProject::SaveAs` in the original.
fn save_project_as(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(project) = state.borrow().project.clone() else {
        panels::show_info(&ui.window, "No project", "Open or create a project first.");
        return;
    };
    let dialog = gtk::FileChooserNative::builder()
        .title("Save Project As")
        .action(gtk::FileChooserAction::Save)
        .transient_for(&ui.window)
        .modal(true)
        .build();
    let _ = dialog.set_file(&gio::File::for_path(&project.file_name));
    let ui_save = Rc::clone(ui);
    let state_save = Rc::clone(state);
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            if let (Some(path), Some(mut project)) = (
                dialog.file().and_then(|f| f.path()),
                state_save.borrow().project.clone(),
            ) {
                project.name = path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Untitled".to_string());
                project.file_name = path;
                match project.save() {
                    Ok(()) => {
                        let new_path = project.file_name.clone();
                        state_save.borrow_mut().project = Some(project);
                        ui_save
                            .project_panel
                            .set_project(state_save.borrow().project.as_ref().expect("just saved"));
                        remember_project(&ui_save, &state_save, &new_path);
                        panels::set_status(&ui_save.statusbar, "Project saved");
                    }
                    Err(e) => {
                        panels::show_error(&ui_save.window, "Cannot save project", &e.to_string())
                    }
                }
            }
        }
        dialog.destroy();
    });
    dialog.show();
}

/// File → Close Project: forgets the project model and empties the tree.
/// Open editors stay open, like in Dev-C++.
fn close_project(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    if state.borrow().project.is_none() {
        panels::show_info(
            &ui.window,
            "No project",
            "There is no open project to close.",
        );
        return;
    }
    state.borrow_mut().project = None;
    ui.project_panel.clear();
    panels::set_status(&ui.statusbar, "Project closed");
}

/// The three formats File → Import/Export offers for the selection.
enum ExportFormat {
    /// HTML with the selection in a `<pre>` block.
    Html,
    /// Monospaced RTF.
    Rtf,
    /// LaTeX `verbatim` environment.
    Latex,
}

/// Writes `body` to a file chosen through a save dialog, appending `extension`
/// when the picked name lacks it, and reports the outcome on the status bar.
fn write_exported_file(
    ui: &Rc<Ui>,
    dialog: &gtk::FileChooserNative,
    body: String,
    extension: &str,
) {
    let Some(path) = dialog.file().and_then(|f| f.path()) else {
        return;
    };
    let target = if path.extension().is_some_and(|e| e == extension) {
        path
    } else {
        path.with_extension(extension)
    };
    match std::fs::write(&target, body) {
        Ok(()) => panels::set_status(&ui.statusbar, &format!("Exported to {}", target.display())),
        Err(e) => panels::show_error(&ui.window, "Cannot export", &e.to_string()),
    }
}

/// File → Import/Export → Export selection to HTML/RTF/TeX. With no selection
/// the whole file is exported.
fn export_selection(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>, format: ExportFormat) {
    let Some(editor) = current_editor(ui, state) else {
        panels::show_info(&ui.window, "No editor", "Open a source file first.");
        return;
    };
    let (start, end) = editor.selection_bounds();
    let text = if start.offset() == end.offset() {
        editor.text()
    } else {
        editor.buffer().text(&start, &end, false).to_string()
    };
    let (title, extension, body) = match format {
        ExportFormat::Html => (
            "Export selection to HTML",
            "html",
            devcpp_core::export::selection_to_html(&text),
        ),
        ExportFormat::Rtf => (
            "Export selection to RTF",
            "rtf",
            devcpp_core::export::selection_to_rtf(&text),
        ),
        ExportFormat::Latex => (
            "Export selection to TeX",
            "tex",
            devcpp_core::export::selection_to_latex(&text),
        ),
    };
    let dialog = gtk::FileChooserNative::builder()
        .title(title)
        .action(gtk::FileChooserAction::Save)
        .transient_for(&ui.window)
        .modal(true)
        .build();
    let ui_export = Rc::clone(ui);
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            write_exported_file(&ui_export, dialog, body.clone(), extension);
        }
        dialog.destroy();
    });
    dialog.show();
}

/// File → Import/Export → Export Project to HTML: one page per project unit.
fn export_project_html(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(project) = state.borrow().project.clone() else {
        panels::show_info(&ui.window, "No project", "Open or create a project first.");
        return;
    };
    let mut units: Vec<(String, String)> = Vec::new();
    for unit in &project.units {
        let path = unit.absolute_path(&project.directory());
        let code = std::fs::read_to_string(&path).unwrap_or_default();
        units.push((unit.file_name.clone(), code));
    }
    let body = devcpp_core::export::project_to_html(&project.name, &units);
    let dialog = gtk::FileChooserNative::builder()
        .title("Export project to HTML")
        .action(gtk::FileChooserAction::Save)
        .transient_for(&ui.window)
        .modal(true)
        .build();
    let ui_export = Rc::clone(ui);
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            write_exported_file(&ui_export, dialog, body.clone(), "html");
        }
        dialog.destroy();
    });
    dialog.show();
}

/// File → Import/Export → Import MSVC / Code::Blocks: the menu entries match
/// Dev-C++ 6.3; the conversion itself is planned for a later phase (report
/// §11.2 defers it to P2), so the action explains that instead of failing
/// silently.
fn show_import_planned(ui: &Rc<Ui>, kind: &str) {
    panels::show_info(
        &ui.window,
        &format!("Import {kind}"),
        &format!(
            "Importing {kind} projects is planned for a later phase; \
             the menu entry matches Dev-C++ 6.3."
        ),
    );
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
                                let index = parse_project_status(&ui, &project);
                                ui.class_panel.set_index(&index);
                                *state.borrow_mut().index.borrow_mut() = index;
                                state.borrow_mut().project = Some(project);
                                refresh_todo(&ui, &state);
                                remember_project(&ui, &state, &path);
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
                refresh_tab_label(ui, &editor);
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
                            refresh_tab_label(&ui, &editor);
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

/// Indexes the project and reports the parse time in the status bar; the
/// original shows "Done parsing in N seconds" after loading a project, so the
/// clone reports the same instead of a generic "Project opened".
fn parse_project_status(ui: &Rc<Ui>, project: &Project) -> SymbolIndex {
    let started = std::time::Instant::now();
    let index = index_for(project);
    let secs = started.elapsed().as_secs();
    panels::set_status(
        &ui.statusbar,
        &format!(
            "Done parsing in {secs} second{}",
            if secs == 1 { "" } else { "s" }
        ),
    );
    index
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
}

/// Status-bar message for the explicit "Refresh To-Do List" action. Kept out
/// of `refresh_todo` so that opening a project — which also refreshes the
/// list — leaves the "Done parsing in N seconds" message the original shows.
fn todo_status(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let count = state
        .borrow()
        .project
        .as_ref()
        .map(|project| todo_entries(project).len())
        .unwrap_or(0);
    if count == 0 {
        panels::set_status(&ui.statusbar, "No to-do markers in this project");
    } else {
        panels::set_status(&ui.statusbar, &format!("{count} to-do marker(s)"));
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

/// Opens the counterpart of a C/C++ header/source pair.
fn swap_header_source(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(editor) = current_editor(ui, state) else {
        panels::show_info(&ui.window, "No editor", "Open a source file first.");
        return;
    };
    let path = editor.path.borrow().clone();
    let Some(counterpart) = header_source_counterpart(&path) else {
        panels::show_info(
            &ui.window,
            "No counterpart",
            "Open a .c/.cpp file or its matching header.",
        );
        return;
    };
    if !counterpart.is_file() {
        panels::show_info(
            &ui.window,
            "No counterpart",
            &format!("{} does not exist", counterpart.display()),
        );
        return;
    }
    open_file(ui, state, &counterpart);
}

/// Returns the header/source counterpart of a C or C++ file.
fn header_source_counterpart(path: &Path) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_string_lossy().to_string();
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let extension = path.extension()?.to_string_lossy().to_lowercase();
    let candidates: Vec<String> = match extension.as_str() {
        "c" => vec![format!("{stem}.h"), format!("{stem}.hpp")],
        "cpp" | "cxx" | "cc" => vec![format!("{stem}.h"), format!("{stem}.hpp")],
        "h" | "hpp" => vec![format!("{stem}.c"), format!("{stem}.cpp")],
        _ => Vec::new(),
    };
    candidates
        .into_iter()
        .map(|name| parent.join(name))
        .find(|candidate| candidate.is_file())
}

/// Prints the active editor with GTK's print dialog.
/// A4 portrait geometry in PostScript points, with the 0.78″ margins Dev-C++
/// prints with; the preview scales the page to the drawing area's width.
const PREVIEW_PAGE_W: f64 = 595.0;
const PREVIEW_PAGE_H: f64 = 842.0;
const PREVIEW_MARGIN: f64 = 56.0;
const PREVIEW_LINE_H: f64 = 14.0;
const PREVIEW_FONT_PT: f64 = 11.0;

/// File → Print: Dev-C++'s `TPrintForm` — a preview window with page
/// navigation and a Print button, instead of the bare GTK print dialog.
fn print_active_editor(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(editor) = current_editor(ui, state) else {
        panels::show_info(&ui.window, "No editor", "Open a source file first.");
        return;
    };
    let lines: Vec<String> = editor.text().lines().map(str::to_string).collect();
    let per_page = ((PREVIEW_PAGE_H - 2.0 * PREVIEW_MARGIN) / PREVIEW_LINE_H) as usize;
    let pages = lines.len().div_ceil(per_page).max(1);
    let page = Rc::new(RefCell::new(0usize));

    let window = gtk::Window::builder()
        .title("Print Preview")
        .transient_for(&ui.window)
        .default_width(640)
        .default_height(760)
        .build();

    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    toolbar.set_margin_start(8);
    toolbar.set_margin_end(8);
    toolbar.set_margin_top(6);
    toolbar.set_margin_bottom(6);
    let print_button = gtk::Button::with_label("Print");
    print_button.add_css_class("suggested-action");
    let prev = gtk::Button::with_label("◀");
    let next = gtk::Button::with_label("▶");
    let page_label = gtk::Label::new(Some(&format!("Page 1 / {pages}")));
    toolbar.append(&print_button);
    toolbar.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    toolbar.append(&prev);
    toolbar.append(&page_label);
    toolbar.append(&next);

    let area = gtk::DrawingArea::new();
    area.set_vexpand(true);
    area.set_draw_func({
        let lines = lines.clone();
        let page = Rc::clone(&page);
        move |_, cr, width, height| {
            let width = width as f64;
            let height = height as f64;
            let scale = width / PREVIEW_PAGE_W;
            let page_h = PREVIEW_PAGE_H * scale;
            let left = (width - PREVIEW_PAGE_W * scale).max(0.0) / 2.0;
            let top = (height - page_h).max(0.0) / 2.0;
            // Backdrop, page sheet, border.
            cr.set_source_rgb(0.33, 0.33, 0.35);
            cr.rectangle(0.0, 0.0, width, height);
            let _ = cr.fill();
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.rectangle(left, top, PREVIEW_PAGE_W * scale, page_h);
            let _ = cr.fill();
            cr.set_source_rgb(0.55, 0.55, 0.55);
            cr.set_line_width(1.0);
            cr.rectangle(left, top, PREVIEW_PAGE_W * scale, page_h);
            let _ = cr.stroke();
            // The current page's text, monospace like the editor.
            let start = *page.borrow() * per_page;
            let end = (start + per_page).min(lines.len());
            cr.set_source_rgb(0.08, 0.08, 0.08);
            cr.select_font_face(
                "Monospace",
                cairo::FontSlant::Normal,
                cairo::FontWeight::Normal,
            );
            cr.set_font_size(PREVIEW_FONT_PT * scale);
            let mut y = top + PREVIEW_MARGIN * scale + PREVIEW_FONT_PT * scale;
            for line in &lines[start..end] {
                cr.move_to(left + PREVIEW_MARGIN * scale, y);
                let _ = cr.show_text(line);
                y += PREVIEW_LINE_H * scale;
            }
        }
    });

    let redraw: Rc<dyn Fn()> = Rc::new({
        let area = area.clone();
        let page_label = page_label.clone();
        let page = Rc::clone(&page);
        move || {
            area.queue_draw();
            page_label.set_text(&format!("Page {} / {}", *page.borrow() + 1, pages));
        }
    });
    prev.connect_clicked({
        let page = Rc::clone(&page);
        let redraw = Rc::clone(&redraw);
        move |_| {
            if *page.borrow() > 0 {
                *page.borrow_mut() -= 1;
                redraw();
            }
        }
    });
    next.connect_clicked({
        let page = Rc::clone(&page);
        let redraw = Rc::clone(&redraw);
        move |_| {
            if *page.borrow() + 1 < pages {
                *page.borrow_mut() += 1;
                redraw();
            }
        }
    });
    let ui_print = Rc::clone(ui);
    let state_print = Rc::clone(state);
    print_button.connect_clicked(move |_| run_print_dialog(&ui_print, &state_print));

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&toolbar);
    root.append(&area);
    window.set_child(Some(&root));
    window.present();
}

/// Runs the real print operation (the PrintFrm "Print" button and the
/// pre-preview path share it).
fn run_print_dialog(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(editor) = current_editor(ui, state) else {
        return;
    };
    let compositor = sourceview::PrintCompositor::from_view(&editor.view);
    let operation = gtk::PrintOperation::new();
    operation.set_job_name("Dev-C++");
    let draw_compositor = compositor.clone();
    operation.connect_draw_page(move |_, context, page| {
        draw_compositor.draw_page(context, page);
    });
    if let Err(error) = operation.run(gtk::PrintOperationAction::PrintDialog, Some(&ui.window)) {
        panels::show_error(&ui.window, "Cannot print", &error.to_string());
    }
}

/// Adds a `TODO` marker at the caret, like Dev-C++'s Add To-Do action.
fn add_todo_at_cursor(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(editor) = current_editor(ui, state) else {
        panels::show_info(&ui.window, "No editor", "Open a source file first.");
        return;
    };
    editor.insert_at_cursor("TODO: ");
    refresh_todo(ui, state);
    panels::set_status(&ui.statusbar, "To-Do marker added");
}

/// Shows the About dialog with the real package version.
fn show_about_dialog(parent: &gtk::ApplicationWindow) {
    let dialog = gtk::AboutDialog::builder()
        .transient_for(parent)
        .modal(true)
        .program_name("Dev-C++")
        .version(env!("CARGO_PKG_VERSION"))
        .comments("A native Linux C/C++ IDE written in Rust, inspired by Embarcadero Dev-C++ 6.x.")
        .license_type(gtk::License::MitX11)
        .website("https://github.com/Githab-capibara/Dev-Cpp-Rust")
        .build();
    panels::esc_close(&dialog);
    dialog.set_authors(&["Dev-C++ Rust Contributors"]);
    dialog.present();
}

/// Opens the project documentation.
fn show_help_dialog(parent: &gtk::ApplicationWindow) {
    let url = "https://github.com/Githab-capibara/Dev-Cpp-Rust#readme";
    let callback_parent = parent.clone();
    gtk::UriLauncher::new(url).launch(Some(parent), None::<&gio::Cancellable>, move |result| {
        if result.is_err() {
            panels::show_info(
                &callback_parent,
                "Help",
                "Documentation: https://github.com/Githab-capibara/Dev-Cpp-Rust#readme",
            );
        }
    });
}

/// Shows a rotating tip, like Dev-C++'s TipOfTheDayFrm: the tip follows the
/// calendar day, and the dialog's checkbox controls the start-up appearance
/// (`Config::tips_at_startup`).
fn show_tip_of_the_day(parent: &gtk::ApplicationWindow, state: &Rc<RefCell<AppState>>) {
    const TIPS: &[&str] = &[
        "Press F9 to compile, F10 to run and F11 to compile and run.",
        "Press Ctrl+F11 to toggle full screen.",
        "Use Ctrl+Shift+A to format the current source file.",
        "Right-click a project file to open it in the editor.",
        "Bookmarks and breakpoints are shown in the editor gutter.",
        "Find in Files searches the whole project, not just the current file.",
    ];
    let day = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400);
    let tip = TIPS
        .get(usize::try_from(day).unwrap_or(0) % TIPS.len())
        .copied()
        .unwrap_or_default();
    let dialog = gtk::Window::builder()
        .title("Tip of the Day")
        .transient_for(parent)
        .modal(true)
        .default_width(460)
        .default_height(180)
        .build();
    panels::esc_close(&dialog);
    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(16)
        .margin_bottom(12)
        .margin_start(16)
        .margin_end(16)
        .build();
    root.append(
        &gtk::Label::builder()
            .label("Tip of the Day")
            .xalign(0.0)
            .css_classes(["heading"])
            .build(),
    );
    root.append(
        &gtk::Label::builder()
            .label(tip)
            .wrap(true)
            .xalign(0.0)
            .build(),
    );
    let check = gtk::CheckButton::with_label("Show tips at startup");
    check.set_active(state.borrow().config.tips_at_startup);
    root.append(&check);
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .halign(gtk::Align::End)
        .build();
    let close = gtk::Button::with_label("Close");
    let dialog_close = dialog.clone();
    close.connect_clicked(move |_| dialog_close.close());
    buttons.append(&close);
    root.append(&buttons);
    dialog.set_child(Some(&root));

    let state = Rc::clone(state);
    let check = check.clone();
    dialog.connect_close_request(move |_| {
        state.borrow_mut().config.tips_at_startup = check.is_active();
        let _ = state.borrow().config.save();
        glib::Propagation::Proceed
    });
    dialog.present();
}

/// Shows the formatter options: which formatter to use and its style.
fn show_format_options_dialog(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let current = state.borrow().config.build.formatter.clone();
    let dialog = gtk::Window::builder()
        .title("Formatting options")
        .transient_for(&ui.window)
        .modal(true)
        .default_width(420)
        .default_height(220)
        .build();
    panels::esc_close(&dialog);
    let grid = gtk::Grid::builder()
        .row_spacing(8)
        .column_spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    let formatter = gtk::ComboBoxText::new();
    for style in devcpp_core::format::FormatStyle::all() {
        formatter.append_text(style.command());
    }
    formatter.set_active(Some(if current.contains("astyle") { 1 } else { 0 }));
    grid.attach(&gtk::Label::new(Some("Formatter")), 0, 0, 1, 1);
    grid.attach(&formatter, 1, 0, 1, 1);
    let cancel = gtk::Button::with_label("Cancel");
    let apply = gtk::Button::with_label("Apply");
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
    root.append(&grid);
    root.append(&buttons);
    dialog.set_child(Some(&root));

    let dialog_cancel = dialog.clone();
    cancel.connect_clicked(move |_| dialog_cancel.close());
    let state_apply = state.clone();
    let ui_apply = ui.clone();
    let dialog_apply = dialog.clone();
    apply.connect_clicked(move |_| {
        let selected = formatter.active().unwrap_or(0);
        let command = devcpp_core::format::FormatStyle::all()
            .get(selected as usize)
            .map_or("astyle", |style| style.command());
        state_apply.borrow_mut().config.build.formatter = command.to_string();
        if let Err(e) = state_apply.borrow().config.save() {
            panels::show_error(&ui_apply.window, "Cannot save settings", &e.to_string());
        }
        dialog_apply.close();
    });
    dialog.present();
}

/// Switches to the next or previous editor tab.
fn switch_editor_tab(ui: &Rc<Ui>, forward: bool) {
    let pages = ui.notebook.n_pages();
    if pages == 0 {
        return;
    }
    let current = ui.notebook.current_page().unwrap_or(0) as i32;
    let next = if forward {
        (current + 1) % pages as i32
    } else {
        (current - 1).rem_euclid(pages as i32)
    };
    ui.notebook.set_current_page(Some(next as u32));
}

/// The notebook tab title of an editor: its file name, prefixed with the
/// modified-file marker when the buffer differs from the saved text, like
/// Dev-C++'s tab strip.
fn tab_title(editor: &Editor) -> String {
    let path = editor.path.borrow();
    let title = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "untitled".to_string());
    if *editor.modified.borrow() {
        format!("● {title}")
    } else {
        title
    }
}

/// Refreshes the tab label of one editor after its modified flag changes.
fn refresh_tab_label(ui: &Rc<Ui>, editor: &Rc<Editor>) {
    if ui.notebook.page_num(&editor.widget).is_none() {
        return;
    }
    let title = tab_title(editor);
    ui.notebook
        .set_tab_label(&editor.widget, Some(&gtk::Label::new(Some(&title))));
}

/// Keeps one editor's tab title in sync with its modified flag. The editor's
/// own change handler (connected first, inside `Editor::new`) refreshes the
/// flag, so the label sees the up-to-date value here.
fn watch_tab_modification(ui: &Rc<Ui>, editor: &Rc<Editor>) {
    let ui = Rc::clone(ui);
    let watched = Rc::clone(editor);
    editor
        .buffer
        .connect_changed(move |_| refresh_tab_label(&ui, &watched));
}

/// Lists the open editor tabs, like Dev-C++'s Window List dialog.
fn show_window_list(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let editors = state.borrow().editors.clone();
    let dialog = gtk::Window::builder()
        .title("Window list")
        .transient_for(&ui.window)
        .modal(true)
        .default_width(420)
        .default_height(320)
        .build();
    panels::esc_close(&dialog);
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .build();
    for (index, editor) in editors.iter().enumerate() {
        let path = editor.path.borrow().clone();
        let label = if path.as_os_str().is_empty() {
            "untitled".to_string()
        } else {
            path.display().to_string()
        };
        list.append(&gtk::Label::new(Some(&label)));
        let _ = index;
    }
    let scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&list)
        .build();
    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(8)
        .margin_end(8)
        .build();
    root.append(&scroll);
    dialog.set_child(Some(&root));

    let dialog_select = dialog.clone();
    let ui_select = ui.clone();
    list.connect_row_activated(move |_, row| {
        let index = row.index() as u32;
        ui_select.notebook.set_current_page(Some(index));
        dialog_select.close();
    });
    dialog.present();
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
    panels::esc_close(&dialog);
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
        sync_tool_actions(&ui_remove, &state_remove);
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
    panels::esc_close(&editor_dialog);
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
            sync_tool_actions(&ui_save, &state_save);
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

/// The file-type associations the IDE recognises, shown read-only on the
/// Files tab of Environment Options (the original's `EnviroFrm` lists the
/// same extension → role mapping).
const ASSOCIATIONS: [(&str, &str); 12] = [
    (".c", "C source"),
    (".cpp", "C++ source"),
    (".cxx", "C++ source"),
    (".h", "C/C++ header"),
    (".hpp", "C++ header"),
    (".dev", "Dev-C++ project"),
    (".rc", "Windows resource"),
    (".o", "Object file"),
    (".a", "Static library"),
    (".so", "Shared library"),
    (".dll", "Dynamic library"),
    (".txt", "Plain text"),
];

/// Tools → Environment Options…: the `EnviroFrm` equivalent. Three sections
/// cover the original's scope — General (language, style, behaviour),
/// Directories (tool paths) and Files (associations) — and OK writes the
/// whole set back to `config.toml`, re-applying the theme so the style
/// combo takes effect immediately.
fn show_env_options_dialog(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let config = state.borrow().config.clone();
    let dialog = gtk::Window::builder()
        .title("Environment options")
        .transient_for(&ui.window)
        .modal(true)
        .default_width(620)
        .default_height(460)
        .build();
    panels::esc_close(&dialog);

    let notebook = gtk::Notebook::new();

    // --- General: language, style, behaviour ------------------------------
    let general = gtk::Grid::builder()
        .row_spacing(10)
        .column_spacing(12)
        .margin_top(14)
        .margin_bottom(14)
        .margin_start(14)
        .margin_end(14)
        .build();
    let lang = gtk::DropDown::from_strings(&["System", "English", "Russian"]);
    lang.set_selected(match config.language.as_str() {
        "en" => 1,
        "ru" => 2,
        _ => 0,
    });
    let style = gtk::DropDown::from_strings(&["Dark", "Light"]);
    style.set_selected(if crate::theme::selected(&config.theme) == "dark" {
        0
    } else {
        1
    });
    let pause = gtk::CheckButton::with_label("Pause console programs after return");
    pause.set_active(config.build.pause_console);
    let remember = gtk::CheckButton::with_label("Restore window size on start");
    remember.set_active(config.remember_window_size);
    let jobs = gtk::SpinButton::with_range(0.0, 64.0, 1.0);
    jobs.set_value(config.build.parallel_jobs as f64);
    general.attach(&gtk::Label::new(Some("Interface language =")), 0, 0, 1, 1);
    general.attach(&lang, 1, 0, 1, 1);
    general.attach(&gtk::Label::new(Some("Style =")), 0, 1, 1, 1);
    general.attach(&style, 1, 1, 1, 1);
    general.attach(&pause, 0, 2, 2, 1);
    general.attach(&remember, 0, 3, 2, 1);
    general.attach(
        &gtk::Label::new(Some("Parallel jobs (0 = auto) =")),
        0,
        4,
        1,
        1,
    );
    general.attach(&jobs, 1, 4, 1, 1);
    notebook.append_page(&general, Some(&gtk::Label::new(Some("General"))));

    // --- Directories: tool paths ------------------------------------------
    let dirs = gtk::Grid::builder()
        .row_spacing(8)
        .column_spacing(12)
        .margin_top(14)
        .margin_bottom(14)
        .margin_start(14)
        .margin_end(14)
        .build();
    let mut rows = Vec::new();
    let mut entries = Vec::new();
    for (label, value) in [
        ("C compiler", config.build.c_compiler.clone()),
        ("C++ compiler", config.build.cpp_compiler.clone()),
        ("Linker", config.build.linker.clone()),
        ("Debugger", config.build.debugger.clone()),
        ("Make", config.build.make.clone()),
        ("Formatter", config.build.formatter.clone()),
        ("Profiler", config.build.profiler.clone()),
    ] {
        let entry = gtk::Entry::builder().text(&value).hexpand(true).build();
        dirs.attach(
            &gtk::Label::new(Some(&format!("{label} ="))),
            0,
            rows.len() as i32,
            1,
            1,
        );
        dirs.attach(&entry, 1, rows.len() as i32, 1, 1);
        rows.push(label);
        entries.push(entry);
    }
    notebook.append_page(&dirs, Some(&gtk::Label::new(Some("Directories"))));

    // --- Files: associations ----------------------------------------------
    let store = gtk::TreeStore::new(&[glib::GString::static_type(), glib::GString::static_type()]);
    for (ext, role) in ASSOCIATIONS {
        let row = store.append(None);
        store.set(&row, &[(0, &ext), (1, &role)]);
    }
    let view = gtk::TreeView::with_model(&store);
    for (i, title) in ["Extension", "Opens as"].iter().enumerate() {
        let renderer = gtk::CellRendererText::new();
        let column = gtk::TreeViewColumn::new();
        column.set_title(title);
        column.pack_start(&renderer, true);
        column.add_attribute(&renderer, "text", i as i32);
        view.append_column(&column);
    }
    let files_scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&view)
        .build();
    notebook.append_page(&files_scroll, Some(&gtk::Label::new(Some("Files"))));

    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .margin_top(10)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::with_label("OK");
    buttons.append(&cancel);
    buttons.append(&ok);

    let vertical = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    vertical.append(&notebook);
    vertical.append(&buttons);
    dialog.set_child(Some(&vertical));

    let weak = dialog.clone();
    cancel.connect_clicked(move |_| weak.destroy());
    let weak = dialog.clone();
    let ui_apply = Rc::clone(ui);
    let state_save = Rc::clone(state);
    ok.connect_clicked(move |_| {
        let mut config = state_save.borrow().config.clone();
        config.language = match lang.selected() {
            1 => "en",
            2 => "ru",
            _ => "",
        }
        .to_string();
        config.theme = if style.selected() == 1 {
            "light"
        } else {
            "dark"
        }
        .to_string();
        config.build.pause_console = pause.is_active();
        config.remember_window_size = remember.is_active();
        config.build.parallel_jobs = jobs.value() as usize;
        config.build.c_compiler = entries[0].text().to_string();
        config.build.cpp_compiler = entries[1].text().to_string();
        config.build.linker = entries[2].text().to_string();
        config.build.debugger = entries[3].text().to_string();
        config.build.make = entries[4].text().to_string();
        config.build.formatter = entries[5].text().to_string();
        config.build.profiler = entries[6].text().to_string();
        let _ = config.save();
        state_save.borrow_mut().config = config.clone();
        // Re-apply so the style combo takes effect without a restart.
        crate::theme::apply(&ui_apply.window, &config.theme);
        weak.destroy();
    });
    dialog.present();
}

/// Shows the editor context menu at the last right-click position, like the
/// Dev-C++ `EditorPopup`: editing, navigation, bookmarks, build, snippets and
/// file operations in one popover. `parent` is the editor view the click
/// landed on, so the coordinates are its local ones.
fn show_context_menu(
    ui: &Rc<Ui>,
    state: &Rc<RefCell<AppState>>,
    parent: &gtk::TextView,
    x: f64,
    y: f64,
) {
    let menu = gio::Menu::new();
    let separator = || gio::MenuItem::new(None, Some("separator"));
    menu.append(Some("Undo"), Some("win.undo"));
    menu.append(Some("Redo"), Some("win.redo"));
    menu.append_item(&separator());
    menu.append(Some("Cut"), Some("win.cut"));
    menu.append(Some("Copy"), Some("win.copy"));
    menu.append(Some("Paste"), Some("win.paste"));
    menu.append(Some("Delete"), Some("win.delete-selection"));
    menu.append(Some("Select All"), Some("win.select-all"));
    menu.append_item(&separator());
    menu.append(Some("Go to Line…"), Some("win.goto-line"));
    menu.append(Some("Go to Function…"), Some("win.goto-function"));
    menu.append(Some("Complete Code"), Some("win.complete"));
    menu.append_item(&separator());
    menu.append(Some("Toggle Bookmark"), Some("win.toggle-bookmark"));
    let bookmarks = gio::Menu::new();
    for slot in 0..=9 {
        bookmarks.append(
            Some(&slot.to_string()),
            Some(&format!("win.goto-bookmark-slot::{slot}")),
        );
    }
    menu.append_submenu(Some("Goto Bookmark"), &bookmarks);
    menu.append(Some("Toggle Breakpoint"), Some("win.toggle-breakpoint"));
    menu.append_item(&separator());
    menu.append(Some("Add To-Do"), Some("win.add-todo"));
    menu.append_item(&separator());
    menu.append(Some("Compile"), Some("win.build"));
    menu.append(Some("Compile and Run"), Some("win.compile-run"));
    menu.append(Some("Rebuild All"), Some("win.rebuild"));
    menu.append(Some("Clean"), Some("win.clean"));
    menu.append(Some("Syntax Check"), Some("win.check"));
    menu.append_item(&separator());
    append_snippet_menu(&menu, ui, state);
    menu.append_item(&separator());
    menu.append(Some("Close"), Some("win.close-tab"));
    menu.append(
        Some("Close All Except This"),
        Some("win.close-all-except-this"),
    );
    menu.append(
        Some("Open Containing Folder"),
        Some("win.open-containing-folder"),
    );
    menu.append(Some("File Properties…"), Some("win.file-properties"));

    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_parent(parent);
    popover.set_has_arrow(false);
    // GTK requires unparenting before the widget is dropped.
    popover.connect_closed(|popover| popover.unparent());
    // The menu is ~560 px tall (24 compact rows + 8 separators, see the
    // `popover` rules in devcpp-dark.css); an editor view shorter than that
    // would clip its tail, so the anchor slides up until the menu fits.
    const MENU_HEIGHT: f64 = 560.0;
    let avail = parent.height() as f64;
    let y = if avail > MENU_HEIGHT + 16.0 {
        y.clamp(8.0, avail - MENU_HEIGHT)
    } else {
        8.0
    };
    popover.set_pointing_to(Some(&gdk::Rectangle::new(
        x.max(0.0) as i32,
        y as i32,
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

/// Context menu: close every tab but the current one (`Close All Except
/// This`), confirming modified buffers one at a time like [`close_tab`].
fn close_all_except(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(current) = ui.notebook.current_page() else {
        return;
    };
    // From the end, so closing a page never shifts the one being kept.
    let mut page = ui.notebook.n_pages();
    while page > 0 {
        page -= 1;
        if page != current {
            close_tab(ui, state, page);
        }
    }
}

/// Context menu: reveal the current file's folder in the file manager, the
/// original's "Open Containing Folder".
fn open_containing_folder(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(editor) = current_editor(ui, state) else {
        show_info(&ui.window, "No file", "Open a file first.");
        return;
    };
    let dir = editor.path.borrow().parent().map(Path::to_path_buf);
    let Some(dir) = dir.filter(|d| d.is_dir()) else {
        show_info(&ui.window, "No folder", "The file has not been saved yet.");
        return;
    };
    if std::process::Command::new("xdg-open")
        .arg(&dir)
        .spawn()
        .is_err()
    {
        panels::show_error(&ui.window, "Cannot open folder", &dir.to_string_lossy());
    }
}

/// Context menu: "File Properties" — path, size, modification time and the
/// document's encoding/EOL record, in a small modal window.
fn show_file_properties(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(editor) = current_editor(ui, state) else {
        show_info(&ui.window, "No file", "Open a file first.");
        return;
    };
    let path = editor.path.borrow().clone();
    let mut rows = properties_rows(&path);
    // The live buffer owns the encoding/EOL record; a closed file does not.
    let encoding = if *editor.doc_utf8.borrow() {
        "UTF-8"
    } else {
        "ANSI"
    };
    rows.push(("Encoding".to_string(), encoding.to_string()));
    rows.push(("Line endings".to_string(), editor.doc_eol.borrow().clone()));
    rows.push(("Lines".to_string(), editor.buffer.line_count().to_string()));
    show_properties_dialog(ui, &rows);
}

/// "File Properties" for a path that is not open in an editor (project-tree
/// `UnitPopup`): the same rows, decoded from the file on disk.
fn show_file_properties_at(ui: &Rc<Ui>, path: &Path) {
    let mut rows = properties_rows(path);
    rows.extend(disk_doc_rows(path));
    show_properties_dialog(ui, &rows);
}

/// File-system rows shared by both properties dialogs.
fn properties_rows(path: &Path) -> Vec<(String, String)> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "untitled".to_string());
    let meta = std::fs::metadata(path).ok();
    let size = meta.as_ref().map_or(0, |m| m.len());
    let modified = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| {
            let secs = d.as_secs();
            // The codebase already shells out to `date`; reuse it instead of
            // pulling a time crate for one label.
            std::process::Command::new("date")
                .args(["-d", &format!("@{secs}"), "+%Y-%m-%d %H:%M"])
                .output()
                .ok()
                .map_or_else(
                    || format!("@{secs}"),
                    |o| String::from_utf8_lossy(&o.stdout).trim_end().to_string(),
                )
        })
        .unwrap_or_else(|| "unknown".to_string());
    vec![
        ("File name".to_string(), name),
        ("Full path".to_string(), path.to_string_lossy().to_string()),
        ("Size".to_string(), format!("{size} bytes")),
        ("Modified".to_string(), modified),
    ]
}

/// Encoding/EOL/line-count rows decoded from the file on disk, for files
/// without an open editor.
fn disk_doc_rows(path: &Path) -> Vec<(String, String)> {
    let bytes = std::fs::read(path).unwrap_or_default();
    let encoding = if std::str::from_utf8(&bytes).is_ok() {
        "UTF-8"
    } else {
        "ANSI"
    };
    let eol = if bytes.windows(2).any(|w| w == b"\r\n") {
        "CRLF"
    } else {
        "LF"
    };
    let lines = String::from_utf8_lossy(&bytes).lines().count();
    vec![
        ("Encoding".to_string(), encoding.to_string()),
        ("Line endings".to_string(), eol.to_string()),
        ("Lines".to_string(), lines.to_string()),
    ]
}

/// The modal properties window: key/value rows plus a Close button.
fn show_properties_dialog(ui: &Rc<Ui>, rows: &[(String, String)]) {
    let dialog = gtk::Window::builder()
        .title("File Properties")
        .transient_for(&ui.window)
        .modal(true)
        .default_width(420)
        .build();
    panels::esc_close(&dialog);
    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_top(16)
        .margin_bottom(12)
        .margin_start(16)
        .margin_end(16)
        .build();
    dialog.set_child(Some(&root));
    for (key, value) in rows {
        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .build();
        let key_label = gtk::Label::new(Some(key));
        key_label.set_xalign(0.0);
        key_label.set_width_chars(14);
        let value_label = gtk::Label::new(Some(value));
        value_label.set_xalign(0.0);
        value_label.set_wrap(true);
        value_label.set_selectable(true);
        row.append(&key_label);
        row.append(&value_label);
        root.append(&row);
    }
    let close = gtk::Button::with_label("Close");
    let dialog_close = dialog.clone();
    close.connect_clicked(move |_| dialog_close.close());
    root.append(&close);
    dialog.present();
}

/// Right-click on an output panel: Dev-C++'s `MessagePopup` — copy the whole
/// log or clear it. Installed for Compiler Output, Compile Log and Console.
fn install_message_popup(panel: &Rc<OutputPanel>) {
    let view = panel.view.clone();
    let controller = gtk::GestureClick::new();
    controller.set_button(gdk::BUTTON_SECONDARY);
    let panel_click = Rc::clone(panel);
    controller.connect_pressed(move |gesture, _, x, y| {
        show_message_popup(&panel_click, x, y);
        gesture.set_state(gtk::EventSequenceState::Claimed);
    });
    view.add_controller(controller);
}

/// The `MessagePopup` popover itself, anchored at the click position.
fn show_message_popup(panel: &Rc<OutputPanel>, x: f64, y: f64) {
    let popover = gtk::Popover::new();
    let box_ = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(8)
        .margin_end(8)
        .build();
    let copy_all = gtk::Button::with_label("Copy All");
    let panel_copy = Rc::clone(panel);
    copy_all.connect_clicked(move |_| {
        let buffer = panel_copy.view.buffer();
        let (start, end) = buffer.bounds();
        buffer.select_range(&start, &end);
        let clipboard = panel_copy.view.clipboard();
        buffer.copy_clipboard(&clipboard);
    });
    let clear = gtk::Button::with_label("Clear");
    let panel_clear = Rc::clone(panel);
    clear.connect_clicked(move |_| panel_clear.clear());
    box_.append(&copy_all);
    box_.append(&clear);
    popover.set_child(Some(&box_));
    popover.set_parent(&panel.view);
    popover.connect_closed(|popover| popover.unparent());
    popover.set_pointing_to(Some(&gdk::Rectangle::new(
        x.max(0.0) as i32,
        y.max(0.0) as i32,
        1,
        1,
    )));
    popover.popup();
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
/// The `remove-file` action: the unit to drop is the one in the active tab.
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
    remove_project_unit(ui, state, &path);
}

/// Removes `path` from the project units, refreshes the tree and saves the
/// `.dev` file; `false` when the unit was not part of the project. Shared by
/// the action and the project tree's `UnitPopup`.
fn remove_project_unit(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>, path: &Path) -> bool {
    let mut app_state = state.borrow_mut();
    let Some(project) = app_state.project.as_mut() else {
        return false;
    };
    let stored = relative_to(path, &project.file_name);
    let before = project.units.len();
    project.units.retain(|u| u.file_name != stored);
    if project.units.len() == before {
        return false;
    }
    let project = app_state.project.clone().expect("project exists");
    ui.project_panel.set_project(&project);
    if let Err(e) = project.save() {
        show_error(&ui.window, "Cannot save project", &e.to_string());
    }
    true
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

/// Dev-C++'s Editor Options.
///
/// Every control here maps to a field consumed by
/// `Editor::apply_editor_config` or by the save/autosave path.
/// Edit → Insert Snippet (and the toolbar Insert panel): one row per
/// configured snippet, backed by positional `insert-snippet.<n>` actions.
///
/// Called from `install_menu`, which re-runs after the Snippets tab saves, so
/// stale positional actions from a shorter list are removed first.
fn append_snippet_menu(menu: &gio::Menu, ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let snippets = state.borrow().config.editor.snippets.clone();
    if snippets.is_empty() {
        menu.append(Some("Insert Snippet"), None);
        return;
    }
    let sub = gio::Menu::new();
    for (index, snippet) in snippets.iter().enumerate() {
        sub.append(
            Some(&snippet.name),
            Some(&format!("win.insert-snippet.{index}")),
        );
    }
    menu.append_submenu(Some("Insert S_nippet"), &sub);
    for index in 0..64 {
        ui.action_group
            .remove_action(&format!("insert-snippet.{index}"));
    }
    for (index, snippet) in snippets.iter().enumerate() {
        let code = snippet.code.clone();
        let action = gio::SimpleAction::new(&format!("insert-snippet.{index}"), None);
        let ui_snip = ui.clone();
        let state_snip = state.clone();
        action.connect_activate(move |_, _| {
            if let Some(editor) = current_editor(&ui_snip, &state_snip) {
                editor.insert_snippet(&code);
            }
        });
        ui.action_group.add_action(&action);
    }
}

/// Parses `#rrggbb` into a `gdk::RGBA`; malformed colours fall back to grey.
fn hex_to_rgba(hex: &str) -> gdk::RGBA {
    let value = u64::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0xd4d4d4);
    gdk::RGBA::new(
        ((value >> 16) & 0xff) as f32 / 255.0,
        ((value >> 8) & 0xff) as f32 / 255.0,
        (value & 0xff) as f32 / 255.0,
        1.0,
    )
}

/// 12pt margins around every tab page of the options dialogs.
fn margins(widget: &impl gtk::prelude::WidgetExt) {
    widget.set_margin_top(12);
    widget.set_margin_bottom(12);
    widget.set_margin_start(12);
    widget.set_margin_end(12);
}

/// Tools → Editor Options: the six-tab settings dialog of the original
/// `TEditorOptFrm` — General, Fonts, Colors, Snippets, Completion, Autosave.
fn show_editor_config_dialog(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let cfg = state.borrow().config.editor.clone();
    let dialog = gtk::Window::builder()
        .title("Editor Options")
        .transient_for(&ui.window)
        .modal(true)
        .default_width(720)
        .default_height(560)
        .build();
    panels::esc_close(&dialog);
    let notebook = gtk::Notebook::new();
    notebook.set_vexpand(true);

    // --- General -------------------------------------------------------------
    let general = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(12)
        .build();
    margins(&general);
    let cb_insert_spaces = gtk::CheckButton::with_label("Insert spaces instead of tabs");
    cb_insert_spaces.set_active(cfg.insert_spaces);
    let cb_word_wrap = gtk::CheckButton::with_label("Word wrap");
    cb_word_wrap.set_active(cfg.word_wrap);
    let cb_whitespace = gtk::CheckButton::with_label("Show whitespace");
    cb_whitespace.set_active(cfg.show_whitespace);
    let cb_numbers = gtk::CheckButton::with_label("Show line numbers");
    cb_numbers.set_active(cfg.show_line_numbers);
    let cb_margin = gtk::CheckButton::with_label("Show right margin");
    cb_margin.set_active(cfg.right_margin_visible);
    let cb_smart = gtk::CheckButton::with_label("Smart home/end");
    cb_smart.set_active(cfg.smart_home_end);
    let cb_braces = gtk::CheckButton::with_label("Highlight matching braces");
    cb_braces.set_active(cfg.brace_matching);
    let cb_trim = gtk::CheckButton::with_label("Trim trailing whitespace on save");
    cb_trim.set_active(cfg.trailing_ws_trim);
    let cb_current_line = gtk::CheckButton::with_label("Highlight current line");
    cb_current_line.set_active(cfg.highlight_current_line);
    let cb_auto_indent = gtk::CheckButton::with_label("Auto indent");
    cb_auto_indent.set_active(cfg.auto_indent);
    let cb_matching_symbols = gtk::CheckButton::with_label("Highlight matching symbols");
    cb_matching_symbols.set_active(cfg.highlight_matching_symbols);
    let cb_caret_past_eol = gtk::CheckButton::with_label("Caret past end of line");
    cb_caret_past_eol.set_active(cfg.caret_past_eol);
    for (row, check) in [
        &cb_insert_spaces,
        &cb_word_wrap,
        &cb_whitespace,
        &cb_numbers,
        &cb_margin,
        &cb_smart,
        &cb_braces,
        &cb_trim,
        &cb_current_line,
        &cb_auto_indent,
        &cb_matching_symbols,
        &cb_caret_past_eol,
    ]
    .iter()
    .enumerate()
    {
        general.attach(*check, 0, row as i32, 1, 1);
    }
    let tab_width = gtk::SpinButton::with_range(1.0, 16.0, 1.0);
    tab_width.set_value(f64::from(cfg.tab_width));
    let indent_width = gtk::SpinButton::with_range(1.0, 16.0, 1.0);
    indent_width.set_value(f64::from(cfg.indent_width));
    let margin_column = gtk::SpinButton::with_range(0.0, 500.0, 1.0);
    margin_column.set_value(f64::from(cfg.right_margin_position));
    general.attach(
        &gtk::Label::builder()
            .xalign(0.0)
            .label("Tab width =")
            .build(),
        1,
        0,
        1,
        1,
    );
    general.attach(&tab_width, 2, 0, 1, 1);
    general.attach(
        &gtk::Label::builder()
            .xalign(0.0)
            .label("Indent width =")
            .build(),
        1,
        1,
        1,
        1,
    );
    general.attach(&indent_width, 2, 1, 1, 1);
    general.attach(
        &gtk::Label::builder()
            .xalign(0.0)
            .label("Right margin column =")
            .build(),
        1,
        2,
        1,
        1,
    );
    general.attach(&margin_column, 2, 2, 1, 1);
    notebook.append_page(&general, Some(&gtk::Label::new(Some("General"))));

    // --- Fonts -----------------------------------------------------------------
    let fonts = gtk::Grid::builder()
        .row_spacing(10)
        .column_spacing(12)
        .build();
    margins(&fonts);
    let font_family = gtk::Entry::builder().text(&cfg.font_family).build();
    let font_size = gtk::SpinButton::with_range(6.0, 48.0, 1.0);
    font_size.set_value(f64::from(cfg.font_size));
    let font_preview = gtk::Label::builder()
        .xalign(0.0)
        .selectable(false)
        .wrap(true)
        .build();
    fonts.attach(
        &gtk::Label::builder()
            .xalign(0.0)
            .label("Font family =")
            .build(),
        0,
        0,
        1,
        1,
    );
    fonts.attach(&font_family, 1, 0, 1, 1);
    fonts.attach(
        &gtk::Label::builder()
            .xalign(0.0)
            .label("Font size (pt) =")
            .build(),
        0,
        1,
        1,
        1,
    );
    fonts.attach(&font_size, 1, 1, 1, 1);
    fonts.attach(
        &gtk::Label::builder().xalign(0.0).label("Preview =").build(),
        0,
        2,
        1,
        1,
    );
    fonts.attach(&font_preview, 1, 2, 1, 1);
    let update_font_preview: Rc<dyn Fn()> = Rc::new({
        let label = font_preview.clone();
        let family = font_family.clone();
        let size = font_size.clone();
        move || {
            label.set_markup(&format!(
                "<span font=\"{} {}\">int main() {{ return 0; }}  // preview</span>",
                family.text(),
                size.value() as i32,
            ));
        }
    });
    update_font_preview();
    font_family.connect_changed({
        let update = Rc::clone(&update_font_preview);
        move |_| update()
    });
    font_size.connect_value_changed({
        let update = Rc::clone(&update_font_preview);
        move |_| update()
    });
    notebook.append_page(&fonts, Some(&gtk::Label::new(Some("Fonts"))));

    // --- Colors ------------------------------------------------------------------
    let colors_page = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(16)
        .build();
    margins(&colors_page);
    let bundled = devcpp_core::scheme::parse_style_colors(crate::theme::bundled_scheme());
    let color_grid = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(12)
        .build();
    let mut colors: Vec<String> = Vec::new();
    let mut color_buttons: Vec<gtk::ColorDialogButton> = Vec::new();
    for (row, (label, style)) in devcpp_core::scheme::SYNTAX_ELEMENTS.iter().enumerate() {
        color_grid.attach(
            &gtk::Label::builder().xalign(0.0).label(*label).build(),
            0,
            row as i32,
            1,
            1,
        );
        let initial = cfg
            .style_colors
            .get(*style)
            .cloned()
            .or_else(|| bundled.get(*style).cloned())
            .unwrap_or_else(|| "#d4d4d4".to_string());
        colors.push(initial.clone());
        let button = gtk::ColorDialogButton::new(None);
        button.set_rgba(&hex_to_rgba(&initial));
        color_grid.attach(&button, 1, row as i32, 1, 1);
        color_buttons.push(button);
    }
    let colors = Rc::new(RefCell::new(colors));
    let color_scroll = gtk::ScrolledWindow::new();
    color_scroll.set_child(Some(&color_grid));
    // Without a floor the box squeezes the scroller to a sliver and clips
    // the colour buttons out of sight (the preview's size request wins).
    color_scroll.set_propagate_natural_width(true);
    color_scroll.set_propagate_natural_height(true);
    color_scroll.set_min_content_width(260);
    color_scroll.set_vexpand(true);

    let preview_buffer = sourceview::Buffer::new(None);
    if let Some(language) = sourceview::LanguageManager::default().language("cpp") {
        preview_buffer.set_language(Some(&language));
    }
    preview_buffer.set_text(
        "// Live preview — pick a colour and watch this repaint.\n\
         #include <cstdio>\n\
         \n\
         int main() {\n\
         \tconst char* name = \"Dev-C++\";\n\
         \tint value = 42;\n\
         \tstd::printf(\"%s: %d\\n\", name, value);\n\
         \treturn 0;\n\
         }\n",
    );
    let preview = sourceview::View::with_buffer(&preview_buffer);
    preview.set_show_line_numbers(false);
    preview.set_size_request(340, 240);
    let preview_frame = gtk::Frame::new(Some("Preview"));
    preview_frame.set_child(Some(&preview));
    preview_frame.set_vexpand(true);

    let rebuild_preview: Rc<dyn Fn()> = Rc::new({
        let colors = Rc::clone(&colors);
        let buffer = preview_buffer.clone();
        move || {
            let mut overrides = std::collections::BTreeMap::new();
            for ((_, style), color) in devcpp_core::scheme::SYNTAX_ELEMENTS
                .iter()
                .zip(colors.borrow().iter())
            {
                overrides.insert((*style).to_string(), color.clone());
            }
            let xml = devcpp_core::scheme::scheme_with_overrides(
                crate::theme::bundled_scheme(),
                &overrides,
            );
            let dir = crate::theme::scheme_dir();
            if std::fs::create_dir_all(&dir).is_ok()
                && std::fs::write(dir.join("devcpp-custom.xml"), xml).is_ok()
            {
                let manager = sourceview::StyleSchemeManager::default();
                manager.force_rescan();
                if let Some(scheme) = manager.scheme("devcpp-custom") {
                    buffer.set_style_scheme(Some(&scheme));
                }
            }
        }
    });
    for (index, button) in color_buttons.iter().enumerate() {
        let colors = Rc::clone(&colors);
        let rebuild = Rc::clone(&rebuild_preview);
        button.connect_rgba_notify(move |button| {
            let color = button.rgba();
            colors.borrow_mut()[index] = format!(
                "#{:02x}{:02x}{:02x}",
                (color.red().clamp(0.0, 1.0) * 255.0).round() as u8,
                (color.green().clamp(0.0, 1.0) * 255.0).round() as u8,
                (color.blue().clamp(0.0, 1.0) * 255.0).round() as u8,
            );
            rebuild();
        });
    }
    let reset_colors = gtk::Button::with_label("Reset to defaults");
    reset_colors.connect_clicked({
        let colors = Rc::clone(&colors);
        let buttons = color_buttons.clone();
        move |_| {
            let bundled = devcpp_core::scheme::parse_style_colors(crate::theme::bundled_scheme());
            for (index, ((_, style), button)) in devcpp_core::scheme::SYNTAX_ELEMENTS
                .iter()
                .zip(buttons.iter())
                .enumerate()
            {
                let color = bundled
                    .get(*style)
                    .cloned()
                    .unwrap_or_else(|| "#d4d4d4".to_string());
                colors.borrow_mut()[index] = color.clone();
                button.set_rgba(&hex_to_rgba(&color));
            }
        }
    });
    let colors_column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .build();
    colors_column.append(&color_scroll);
    colors_column.append(&reset_colors);
    colors_page.append(&colors_column);
    colors_page.append(&preview_frame);
    notebook.append_page(&colors_page, Some(&gtk::Label::new(Some("Colors"))));

    // --- Snippets ----------------------------------------------------------------
    let snippets_page = gtk::Notebook::new();
    let snippets = Rc::new(RefCell::new(if cfg.snippets.is_empty() {
        devcpp_core::snippets::default_snippets()
    } else {
        cfg.snippets.clone()
    }));
    let snippets_list = gtk::ListBox::new();
    snippets_list.set_selection_mode(gtk::SelectionMode::Single);
    let snippet_rows: Rc<RefCell<Vec<gtk::ListBoxRow>>> = Rc::new(RefCell::new(Vec::new()));
    let rebuild_snippets: Rc<dyn Fn()> = Rc::new({
        let list = snippets_list.clone();
        let rows = Rc::clone(&snippet_rows);
        let snippets = Rc::clone(&snippets);
        move || {
            list.remove_all();
            rows.borrow_mut().clear();
            for snippet in snippets.borrow().iter() {
                let row = gtk::ListBoxRow::new();
                row.set_child(Some(
                    &gtk::Label::builder()
                        .xalign(0.0)
                        .label(&snippet.name)
                        .build(),
                ));
                list.append(&row);
                rows.borrow_mut().push(row);
            }
        }
    });
    rebuild_snippets();
    let snippets_scroll = gtk::ScrolledWindow::new();
    snippets_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    snippets_scroll.set_vexpand(true);
    snippets_scroll.set_child(Some(&snippets_list));
    let snippet_buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(6)
        .build();
    let add_snippet = gtk::Button::with_label("Add");
    add_snippet.connect_clicked({
        let parent = dialog.clone();
        let snippets = Rc::clone(&snippets);
        let rebuild = Rc::clone(&rebuild_snippets);
        move |_| {
            let snippets = Rc::clone(&snippets);
            let rebuild = Rc::clone(&rebuild);
            show_snippet_editor(
                &parent,
                "New snippet",
                "",
                "",
                Box::new(move |name, code| {
                    snippets
                        .borrow_mut()
                        .push(devcpp_core::snippets::Snippet { name, code });
                    rebuild();
                }),
            );
        }
    });
    let edit_snippet = gtk::Button::with_label("Edit");
    edit_snippet.connect_clicked({
        let parent = dialog.clone();
        let list = snippets_list.clone();
        let rows = Rc::clone(&snippet_rows);
        let snippets = Rc::clone(&snippets);
        let rebuild = Rc::clone(&rebuild_snippets);
        move |_| {
            let Some(selected) = list.selected_row() else {
                return;
            };
            let weak = selected.downgrade();
            let Some(index) = rows.borrow().iter().position(|row| row.downgrade() == weak) else {
                return;
            };
            let (name, code) = {
                let borrowed = snippets.borrow();
                let snippet = &borrowed[index];
                (snippet.name.clone(), snippet.code.clone())
            };
            let snippets = Rc::clone(&snippets);
            let rebuild = Rc::clone(&rebuild);
            show_snippet_editor(
                &parent,
                "Edit snippet",
                &name,
                &code,
                Box::new(move |name, code| {
                    if let Some(snippet) = snippets.borrow_mut().get_mut(index) {
                        snippet.name = name;
                        snippet.code = code;
                    }
                    rebuild();
                }),
            );
        }
    });
    let remove_snippet = gtk::Button::with_label("Remove");
    remove_snippet.connect_clicked({
        let list = snippets_list.clone();
        let rows = Rc::clone(&snippet_rows);
        let snippets = Rc::clone(&snippets);
        let rebuild = Rc::clone(&rebuild_snippets);
        move |_| {
            let Some(selected) = list.selected_row() else {
                return;
            };
            let weak = selected.downgrade();
            if let Some(index) = rows.borrow().iter().position(|row| row.downgrade() == weak) {
                snippets.borrow_mut().remove(index);
                rebuild();
            }
        }
    });
    snippet_buttons.append(&add_snippet);
    snippet_buttons.append(&edit_snippet);
    snippet_buttons.append(&remove_snippet);
    let inserts_page = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .build();
    margins(&inserts_page);
    inserts_page.append(&snippets_scroll);
    inserts_page.append(&snippet_buttons);
    snippets_page.append_page(&inserts_page, Some(&gtk::Label::new(Some("Inserts"))));

    let defaults_list = gtk::ListBox::new();
    defaults_list.set_selection_mode(gtk::SelectionMode::None);
    for snippet in devcpp_core::snippets::default_snippets() {
        let row = gtk::ListBoxRow::new();
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .build();
        column.append(
            &gtk::Label::builder()
                .xalign(0.0)
                .label(&snippet.name)
                .build(),
        );
        let code = gtk::Label::builder()
            .xalign(0.0)
            .label(&snippet.code)
            .build();
        code.add_css_class("monospace");
        column.append(&code);
        row.set_child(Some(&column));
        defaults_list.append(&row);
    }
    let defaults_scroll = gtk::ScrolledWindow::new();
    defaults_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    defaults_scroll.set_child(Some(&defaults_list));
    snippets_page.append_page(
        &defaults_scroll,
        Some(&gtk::Label::new(Some("Default Insert"))),
    );
    notebook.append_page(&snippets_page, Some(&gtk::Label::new(Some("Snippets"))));

    // --- Completion ----------------------------------------------------------------
    let completion_page = gtk::Notebook::new();
    let code_completion = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(12)
        .build();
    margins(&code_completion);
    let cb_completion = gtk::CheckButton::with_label("Enable code completion popups");
    cb_completion.set_active(cfg.completion_enabled);
    let cb_trigger_dot = gtk::CheckButton::with_label("Popup after '.' member access");
    cb_trigger_dot.set_active(cfg.completion_trigger_dot);
    let cb_trigger_arrow = gtk::CheckButton::with_label("Popup after '->' member access");
    cb_trigger_arrow.set_active(cfg.completion_trigger_arrow);
    let cb_min_chars = gtk::SpinButton::with_range(0.0, 16.0, 1.0);
    cb_min_chars.set_value(f64::from(cfg.completion_min_chars));
    code_completion.attach(&cb_completion, 0, 0, 2, 1);
    code_completion.attach(&cb_trigger_dot, 0, 1, 2, 1);
    code_completion.attach(&cb_trigger_arrow, 0, 2, 2, 1);
    code_completion.attach(
        &gtk::Label::builder()
            .xalign(0.0)
            .label("Minimum prefix characters =")
            .build(),
        0,
        3,
        1,
        1,
    );
    code_completion.attach(&cb_min_chars, 1, 3, 1, 1);
    completion_page.append_page(
        &code_completion,
        Some(&gtk::Label::new(Some("Code Completion"))),
    );
    let symbol_completion = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(12)
        .build();
    margins(&symbol_completion);
    let cb_symbol_index = gtk::CheckButton::with_label("Completion uses the project symbol index");
    cb_symbol_index.set_active(cfg.symbol_completion);
    let cb_case_sensitive = gtk::CheckButton::with_label("Case sensitive prefix matching");
    cb_case_sensitive.set_active(cfg.completion_case_sensitive);
    symbol_completion.attach(&cb_symbol_index, 0, 0, 2, 1);
    symbol_completion.attach(&cb_case_sensitive, 0, 1, 2, 1);
    completion_page.append_page(
        &symbol_completion,
        Some(&gtk::Label::new(Some("Symbol Completion"))),
    );
    notebook.append_page(&completion_page, Some(&gtk::Label::new(Some("Completion"))));

    // --- Autosave -------------------------------------------------------------------
    let autosave = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(12)
        .build();
    margins(&autosave);
    let cb_autosave = gtk::CheckButton::with_label("Auto save");
    cb_autosave.set_active(cfg.autosave_enabled);
    let cb_backups = gtk::CheckButton::with_label("Keep backups on save");
    cb_backups.set_active(cfg.backup_enabled);
    let autosave_interval = gtk::SpinButton::with_range(0.0, 3600.0, 1.0);
    autosave_interval.set_value(f64::from(cfg.autosave_interval));
    let backup_count = gtk::SpinButton::with_range(0.0, 20.0, 1.0);
    backup_count.set_value(f64::from(cfg.backup_count));
    autosave.attach(&cb_autosave, 0, 0, 1, 1);
    autosave.attach(
        &gtk::Label::builder()
            .xalign(0.0)
            .label("Auto save interval (s) =")
            .build(),
        1,
        0,
        1,
        1,
    );
    autosave.attach(&autosave_interval, 2, 0, 1, 1);
    autosave.attach(&cb_backups, 0, 1, 1, 1);
    autosave.attach(
        &gtk::Label::builder()
            .xalign(0.0)
            .label("Backup count =")
            .build(),
        1,
        1,
        1,
        1,
    );
    autosave.attach(&backup_count, 2, 1, 1, 1);
    notebook.append_page(&autosave, Some(&gtk::Label::new(Some("Autosave"))));

    // --- Buttons ----------------------------------------------------------------------
    let button_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .margin_top(10)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::with_label("OK");
    button_row.append(&cancel);
    button_row.append(&ok);
    let vertical = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    vertical.append(&notebook);
    vertical.append(&button_row);
    dialog.set_child(Some(&vertical));

    let weak = dialog.clone();
    cancel.connect_clicked(move |_| weak.destroy());
    let weak = dialog.clone();
    let state_save = Rc::clone(state);
    let ui_save = Rc::clone(ui);
    ok.connect_clicked(move |_| {
        let mut config = state_save.borrow().config.clone();
        config.editor.insert_spaces = cb_insert_spaces.is_active();
        config.editor.word_wrap = cb_word_wrap.is_active();
        config.editor.show_whitespace = cb_whitespace.is_active();
        config.editor.show_line_numbers = cb_numbers.is_active();
        config.editor.right_margin_visible = cb_margin.is_active();
        config.editor.smart_home_end = cb_smart.is_active();
        config.editor.brace_matching = cb_braces.is_active();
        config.editor.trailing_ws_trim = cb_trim.is_active();
        config.editor.highlight_current_line = cb_current_line.is_active();
        config.editor.auto_indent = cb_auto_indent.is_active();
        config.editor.highlight_matching_symbols = cb_matching_symbols.is_active();
        config.editor.caret_past_eol = cb_caret_past_eol.is_active();
        config.editor.tab_width = tab_width.value() as u16;
        config.editor.indent_width = indent_width.value() as u16;
        config.editor.right_margin_position = margin_column.value() as u16;
        config.editor.font_family = font_family.text().to_string();
        config.editor.font_size = font_size.value() as u16;
        config.editor.completion_enabled = cb_completion.is_active();
        config.editor.completion_trigger_dot = cb_trigger_dot.is_active();
        config.editor.completion_trigger_arrow = cb_trigger_arrow.is_active();
        config.editor.completion_min_chars = cb_min_chars.value() as u16;
        config.editor.symbol_completion = cb_symbol_index.is_active();
        config.editor.completion_case_sensitive = cb_case_sensitive.is_active();
        config.editor.autosave_enabled = cb_autosave.is_active();
        config.editor.autosave_interval = autosave_interval.value() as u16;
        config.editor.backup_enabled = cb_backups.is_active();
        config.editor.backup_count = backup_count.value() as u8;
        let new_snippets = snippets.borrow().clone();
        let snippets_changed = new_snippets != config.editor.snippets;
        config.editor.snippets = new_snippets;
        // Colours: only a deviation from the bundled scheme earns a custom
        // file; otherwise the config falls back to `devcpp-dark`.
        let bundled = devcpp_core::scheme::parse_style_colors(crate::theme::bundled_scheme());
        let mut overrides = std::collections::BTreeMap::new();
        for ((_, style), color) in devcpp_core::scheme::SYNTAX_ELEMENTS
            .iter()
            .zip(colors.borrow().iter())
        {
            overrides.insert((*style).to_string(), color.clone());
        }
        let differs = devcpp_core::scheme::SYNTAX_ELEMENTS
            .iter()
            .zip(colors.borrow().iter())
            .any(|((_, style), color)| bundled.get(*style).is_none_or(|base| base != color));
        config.editor.style_colors = if differs {
            overrides.clone()
        } else {
            std::collections::BTreeMap::new()
        };
        config.editor.style_scheme = if differs {
            "devcpp-custom".to_string()
        } else {
            String::new()
        };
        if differs {
            let xml = devcpp_core::scheme::scheme_with_overrides(
                crate::theme::bundled_scheme(),
                &overrides,
            );
            let dir = crate::theme::scheme_dir();
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("devcpp-custom.xml"), xml);
            sourceview::StyleSchemeManager::default().force_rescan();
        }
        weak.destroy();
        state_save
            .borrow_mut()
            .apply_editor_settings(&config.editor);
        if snippets_changed {
            install_menu(&ui_save, &state_save);
        }
    });

    // Dev hook (companion to `DEVCP_OPEN_ACTION`): `DEVCP_TAB=2` opens the
    // dialog on the given notebook page, so every tab can be verified by
    // screenshot without a pointer.
    if let Ok(page) = std::env::var("DEVCP_TAB") {
        if let Ok(page) = page.trim().parse::<u32>() {
            notebook.set_current_page(Some(page));
        }
    }

    dialog.present();
}

/// Modal name/code editor for one snippet; `save` receives the new values.
fn show_snippet_editor(
    parent: &gtk::Window,
    title: &str,
    name: &str,
    code: &str,
    save: Box<dyn Fn(String, String)>,
) {
    let dialog = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .default_width(480)
        .default_height(380)
        .build();
    panels::esc_close(&dialog);
    let name_entry = gtk::Entry::builder().text(name).build();
    let code_buffer = gtk::TextBuffer::new(None);
    code_buffer.set_text(code);
    let code_view = gtk::TextView::with_buffer(&code_buffer);
    code_view.set_monospace(true);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&code_view));
    scroll.set_vexpand(true);
    let grid = gtk::Grid::builder()
        .row_spacing(8)
        .column_spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    grid.attach(
        &gtk::Label::builder().xalign(0.0).label("Name =").build(),
        0,
        0,
        1,
        1,
    );
    grid.attach(&name_entry, 1, 0, 1, 1);
    grid.attach(&scroll, 0, 1, 2, 1);
    let button_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk::Align::End)
        .margin_top(8)
        .margin_end(12)
        .margin_bottom(12)
        .build();
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::with_label("OK");
    button_row.append(&cancel);
    button_row.append(&ok);
    let vertical = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    vertical.append(&grid);
    vertical.append(&button_row);
    dialog.set_child(Some(&vertical));
    let weak = dialog.clone();
    cancel.connect_clicked(move |_| weak.destroy());
    let weak = dialog.clone();
    let name_entry = name_entry.clone();
    let code_buffer = code_buffer.clone();
    ok.connect_clicked(move |_| {
        save(
            name_entry.text().to_string(),
            code_buffer
                .text(&code_buffer.start_iter(), &code_buffer.end_iter(), false)
                .to_string(),
        );
        weak.destroy();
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
    panels::esc_close(&dialog);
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
    panels::esc_close(&dialog);
    let entry = gtk::Entry::builder()
        .placeholder_text("Search for")
        .hexpand(true)
        .build();
    let case = gtk::CheckButton::with_label("Match case");
    let whole = gtk::CheckButton::with_label("Whole words only");
    let status = gtk::Label::new(None);
    status.set_xalign(0.0);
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

    let ui_run = Rc::clone(ui);
    let files_run = project_files.clone();
    let entry_run = entry.clone();
    let case_run = case.clone();
    let whole_run = whole.clone();
    let status_run = status.clone();
    let run = move || {
        let needle = entry_run.text().to_string();
        let mut hits: Vec<(std::path::PathBuf, u32, String)> = Vec::new();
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
                hits.push((
                    file.clone(),
                    (hit.line + 1) as u32,
                    hit.text.trim().to_string(),
                ));
            }
        }
        // Mirror the hits into the bottom "Find results" panel so a click
        // there jumps to the hit too.
        ui_run.find_results_panel.set_results(&hits);
        let page = ui_run
            .bottom_notebook
            .page(&ui_run.find_results_panel.widget);
        ui_run
            .bottom_notebook
            .set_current_page(Some(page.position() as u32));
        status_run.set_text(&format!("{total} hit(s) in {} file(s)", files_run.len()));
    };

    let run_entry = run.clone();
    entry.connect_activate(move |_| run_entry());
    let run_click = run.clone();
    let search = gtk::Button::with_label("Find");
    search.connect_clicked(move |_| run_click());
    bar.append(&search);

    dialog.present();
}

/// "Go to function" (Dev-C++ Search → Goto function): a filterable list of
/// every function and class of the indexed project, jumping to the chosen
/// symbol's line. Unlike the original it searches the whole project, because
/// Asks for a line number and moves the active editor there.
fn show_goto_line_dialog(ui: &Rc<Ui>, state: &Rc<RefCell<AppState>>) {
    let Some(editor) = current_editor(ui, state) else {
        panels::show_info(&ui.window, "No editor", "Open a source file first.");
        return;
    };
    let dialog = gtk::Window::builder()
        .title("Go to line")
        .transient_for(&ui.window)
        .modal(true)
        .default_width(320)
        .default_height(140)
        .build();
    panels::esc_close(&dialog);
    let entry = gtk::Entry::builder()
        .placeholder_text("Line number")
        .activates_default(true)
        .build();
    entry.set_text(&editor.cursor_line().to_string());
    let cancel = gtk::Button::with_label("Cancel");
    let go = gtk::Button::with_label("Go");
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
    buttons.append(&go);
    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(8)
        .margin_end(8)
        .build();
    root.append(&entry);
    root.append(&buttons);
    dialog.set_child(Some(&root));

    let dialog_cancel = dialog.clone();
    cancel.connect_clicked(move |_| dialog_cancel.close());
    let editor_go = editor.clone();
    let dialog_go = dialog.clone();
    go.connect_clicked(move |_| {
        let Ok(line) = entry.text().parse::<u32>() else {
            return;
        };
        editor_go.goto_line(line);
        dialog_go.close();
    });
    dialog.present();
}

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
    panels::esc_close(&dialog);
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
    panels::esc_close(&dialog);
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
    panels::esc_close(&dialog);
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
