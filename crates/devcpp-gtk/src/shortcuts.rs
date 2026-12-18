//! Dev-C++ keyboard shortcuts.
//!
//! Kept in a separate module so the complete map can be tested without
//! constructing a GTK window. Action names match the `win.*` actions
//! registered by the main application.
/// Global accelerators, in GTK4 accelerator syntax.
pub const ACCELERATORS: &[(&str, &str)] = &[
    // Execute menu and debugger. Dev-C++ reserves plain function keys for
    // these actions; Ctrl variants are not part of the original muscle
    // memory.
    ("build", "F9"),
    ("run", "F10"),
    ("compile-run", "F11"),
    ("rebuild", "F12"),
    ("debug", "F5"),
    ("toggle-breakpoint", "F4"),
    ("debug-stop", "F6"),
    ("debug-next", "F7"),
    ("debug-step", "F8"),
    // File.
    ("new-file", "<Control>n"),
    ("open", "<Control>o"),
    ("save", "<Control>s"),
    // The original leaves Save As unbound; Ctrl+Shift+A belongs to formatting.
    ("save-all", "<Shift><Control>s"),
    ("close-tab", "<Control>w"),
    ("close-all-tabs", "<Shift><Control>w"),
    ("print", "<Control>p"),
    ("quit", "<Alt>F4"),
    // Search.
    ("find", "<Control>f"),
    ("replace", "<Control>r"),
    ("find-next", "F3"),
    ("find-prev", "<Shift>F3"),
    ("find-in-files", "<Shift><Control>f"),
    ("goto-line", "<Control>g"),
    ("goto-function", "<Shift><Control>g"),
    ("project-options", "<Control>h"),
    ("incremental-search", "<Control>i"),
    // Editing.
    ("format", "<Shift><Control>a"),
    ("toggle-inline-comment", "<Control>semicolon"),
    ("duplicate-line", "<Control>e"),
    ("delete-line", "<Control>d"),
    ("move-line-up", "<Shift><Control>Up"),
    ("move-line-down", "<Shift><Control>Down"),
    ("add-todo", "<Control>t"),
    ("toggle-bookmark", "<Control>b"),
    ("edit-goto-bookmark", "<Control><Shift>b"),
    // View.
    ("swap-header-source", "<Control>q"),
    ("fullscreen", "<Control>F11"),
    ("next-window", "<Control>Tab"),
    ("previous-window", "<Control><Shift>Tab"),
    // Editor assistance.
    ("complete", "<Control>space"),
    ("cut", "<Control>x"),
    ("copy", "<Control>c"),
    ("paste", "<Control>v"),
    ("select-all", "<Control>a"),
    ("font-larger", "<Control>plus"),
    ("font-smaller", "<Control>minus"),
    ("font-reset", "<Control>0"),
    // Help.
    ("help", "F1"),
];
