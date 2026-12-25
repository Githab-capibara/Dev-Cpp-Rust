//! The CPU window: registers and disassembly around the program counter.
//!
//! Dev-C++'s assembly debugging view (report P2: «Ассемблерная отладка: окно
//! CPU»). The window is fed by the debugger event stream: `RegisterNames` +
//! `RegisterValues` fill the top pane, `Disassembly` fills the bottom one.
//! The app refreshes both whenever the program stops.
//!
//! The step buttons call back into the app's `AppState` (the window itself
//! never touches GDB), which keeps the debugger session private to `app`.

use devcpp_core::debugger::DebugEvent;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// Steps the program one instruction; `over` picks nexti instead of stepi.
type StepFn = Rc<dyn Fn(bool)>;
/// Requests a fresh register + disassembly snapshot.
type RefreshFn = Rc<dyn Fn()>;

/// The CPU window widget pair: a register list over a disassembly list.
#[derive(Clone)]
pub struct CpuWindow {
    window: gtk::Window,
    reg_store: gtk::ListStore,
    dis_store: gtk::ListStore,
    /// The last `RegisterNames` payload, paired positionally with values.
    names: Rc<RefCell<Vec<String>>>,
}

impl CpuWindow {
    /// Builds the window. `step`/`refresh` are the app-side callbacks for
    /// the toolbar buttons.
    #[must_use]
    pub fn new(parent: &impl IsA<gtk::Window>, step: StepFn, refresh: RefreshFn) -> Self {
        let window = gtk::Window::builder()
            .title("CPU Window")
            .transient_for(parent)
            .default_width(640)
            .default_height(560)
            .build();

        let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        toolbar.set_margin_start(8);
        toolbar.set_margin_end(8);
        toolbar.set_margin_top(6);
        toolbar.set_margin_bottom(6);
        let step_into = gtk::Button::with_label("Step Into Instruction");
        let step_over = gtk::Button::with_label("Step Over Instruction");
        let refresh_button = gtk::Button::with_label("Refresh");
        step_into.connect_clicked({
            let step = Rc::clone(&step);
            move |_| step(false)
        });
        step_over.connect_clicked({
            let step = Rc::clone(&step);
            move |_| step(true)
        });
        refresh_button.connect_clicked(move |_| refresh());
        toolbar.append(&step_into);
        toolbar.append(&step_over);
        toolbar.append(&refresh_button);

        let reg_store =
            gtk::ListStore::new(&[glib::GString::static_type(), glib::GString::static_type()]);
        let reg_view = gtk::TreeView::with_model(&reg_store);
        reg_view.set_headers_visible(true);
        let reg_name_col = gtk::TreeViewColumn::new();
        let reg_name = gtk::CellRendererText::new();
        reg_name_col.pack_start(&reg_name, true);
        reg_name_col.add_attribute(&reg_name, "text", 0);
        reg_name_col.set_title("Register");
        reg_view.append_column(&reg_name_col);
        let reg_val_col = gtk::TreeViewColumn::new();
        let reg_val = gtk::CellRendererText::new();
        reg_val_col.pack_start(&reg_val, true);
        reg_val_col.add_attribute(&reg_val, "text", 1);
        reg_val_col.set_title("Value");
        reg_view.append_column(&reg_val_col);
        let reg_scroll = gtk::ScrolledWindow::new();
        reg_scroll.set_child(Some(&reg_view));
        reg_scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        reg_scroll.set_vexpand(true);

        let dis_store = gtk::ListStore::new(&[
            glib::GString::static_type(),
            glib::GString::static_type(),
            glib::GString::static_type(),
        ]);
        let dis_view = gtk::TreeView::with_model(&dis_store);
        dis_view.set_headers_visible(true);
        for (index, title) in ["Address", "Function", "Instruction"]
            .into_iter()
            .enumerate()
        {
            let column = gtk::TreeViewColumn::new();
            let renderer = gtk::CellRendererText::new();
            // Monospace like Dev-C++'s disassembly pane.
            renderer.set_property("font", "Monospace 10");
            column.pack_start(&renderer, true);
            column.add_attribute(&renderer, "text", index as i32);
            column.set_title(title);
            dis_view.append_column(&column);
        }
        let dis_scroll = gtk::ScrolledWindow::new();
        dis_scroll.set_child(Some(&dis_view));
        dis_scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        dis_scroll.set_vexpand(true);

        let paned = gtk::Paned::new(gtk::Orientation::Vertical);
        paned.set_start_child(Some(&reg_scroll));
        paned.set_end_child(Some(&dis_scroll));
        paned.set_resize_start_child(true);
        paned.set_resize_end_child(true);
        paned.set_shrink_start_child(false);
        paned.set_shrink_end_child(false);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&toolbar);
        root.append(&paned);
        window.set_child(Some(&root));

        Self {
            window,
            reg_store,
            dis_store,
            names: Rc::new(RefCell::new(Vec::new())),
        }
    }

    /// Shows the window.
    pub fn show(&self) {
        self.window.present();
    }

    /// Folds one debugger event into the views.
    pub fn handle_event(&self, event: &DebugEvent) {
        match event {
            DebugEvent::RegisterNames(names) => {
                *self.names.borrow_mut() = names.clone();
            }
            DebugEvent::RegisterValues(values) => {
                let names = self.names.borrow();
                self.reg_store.clear();
                for (index, (number, value)) in values.iter().enumerate() {
                    // GDB numbers registers positionally; the names list is
                    // indexed the same way. Empty names stay as the number.
                    let name = names
                        .get(index)
                        .filter(|n| !n.is_empty())
                        .unwrap_or(number)
                        .clone();
                    self.reg_store.set(
                        &self.reg_store.append(),
                        &[(0, &name), (1, &value.replace('\n', " "))],
                    );
                }
            }
            DebugEvent::Disassembly(lines) => {
                self.dis_store.clear();
                for line in lines {
                    self.dis_store.set(
                        &self.dis_store.append(),
                        &[(0, &line.addr), (1, &line.func), (2, &line.inst)],
                    );
                }
            }
            _ => {}
        }
    }
}
