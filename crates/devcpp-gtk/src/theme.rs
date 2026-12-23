//! Themes: the Embarcadero Dev-C++ 6.3 dark style.
//!
//! The original ships 25 VCL style sets; the GTK4 clone reproduces the
//! default dark look with a bundled CSS palette (chrome, panels, editor) and
//! a bundled GtkSourceView syntax scheme. Both files are embedded with
//! `include_str!` so the binary is self-contained; the scheme is copied into
//! the config directory at startup because `StyleSchemeManager` can only load
//! from the file system.

use std::path::PathBuf;

use gtk::prelude::*;

/// The dark window/panel palette, applied with application priority.
pub const DARK_CSS: &str = include_str!("../data/devcpp-dark.css");

/// The dark editor syntax scheme (`devcpp-dark`).
const DARK_SCHEME: &str = include_str!("../data/schemes/devcpp-dark.xml");

/// Directory where the bundled scheme file is materialised.
fn scheme_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map_or_else(
        || {
            std::env::var_os("HOME").map_or_else(
                || PathBuf::from("."),
                |home| PathBuf::from(home).join(".config"),
            )
        },
        PathBuf::from,
    );
    base.join("devcpp").join("schemes")
}

/// Registers the bundled `devcpp-dark` scheme with GtkSourceView.
///
/// Idempotent: the file is rewritten only when its content changed, so a
/// fresh release replaces an older palette without manual cleanup.
pub fn register_dark_scheme() {
    let dir = scheme_dir();
    let path = dir.join("devcpp-dark.xml");
    let stale = std::fs::read(&path)
        .map(|data| data != DARK_SCHEME.as_bytes())
        .unwrap_or(true);
    if stale {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(&path, DARK_SCHEME);
    }
    sourceview::StyleSchemeManager::default().append_search_path(dir.to_string_lossy().as_ref());
}

/// Applies the selected theme to the window.
///
/// `"dark"` installs the bundled palette; any other value (including the
/// empty default of older configs) leaves the system theme untouched, which
/// is the light fallback.
pub fn apply(window: &gtk::ApplicationWindow, theme: &str) {
    if theme != "dark" {
        return;
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_data(DARK_CSS);
    // User priority: GtkSourceView attaches the buffer's scheme CSS to the
    // view's style context at application priority *after* this provider, so
    // an application-level provider loses the tie and the editor stays white.
    window
        .style_context()
        .add_provider(&provider, gtk::STYLE_PROVIDER_PRIORITY_USER);
    // The display-scoped copy is what actually paints: with only the
    // window-scoped provider the palette never reached the widgets (the
    // window's style context is replaced while the first layout runs), and
    // the chrome stayed on the system theme. Display scope also styles the
    // dialogs, which the original themes too.
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER,
        );
    }
}

/// The theme name a config selects, with the parity default applied.
#[must_use]
pub fn selected(config_theme: &str) -> &str {
    if config_theme.is_empty() {
        "dark"
    } else {
        config_theme
    }
}
