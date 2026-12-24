//! Themes: the Embarcadero Dev-C++ 6.3 dark style.
//!
//! The original ships 25 VCL style sets; the GTK4 clone reproduces the
//! default dark look with a bundled CSS palette (chrome, panels, editor) and
//! a bundled GtkSourceView syntax scheme. Both files are embedded with
//! `include_str!` so the binary is self-contained; the scheme is copied into
//! the config directory at startup because `StyleSchemeManager` can only load
//! from the file system.

use std::cell::RefCell;
use std::path::PathBuf;

use gtk::prelude::*;

thread_local! {
    /// The palette currently attached, so switching back to light can remove
    /// it again. `apply` is called at startup and on every theme change; the
    /// window-scoped provider alone did not paint (see below), so the
    /// display-scoped copy is the one that gets removed.
    static ACTIVE_PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
}

/// The dark window/panel palette, applied with application priority.
pub const DARK_CSS: &str = include_str!("../data/devcpp-dark.css");

/// The dark editor syntax scheme (`devcpp-dark`).
const DARK_SCHEME: &str = include_str!("../data/schemes/devcpp-dark.xml");

/// Directory where the bundled scheme file is materialised.
pub(crate) fn scheme_dir() -> PathBuf {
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

/// The bundled dark scheme source, for the Colors tab that starts from it.
pub fn bundled_scheme() -> &'static str {
    DARK_SCHEME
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
    // Detach whatever palette is attached first, so switching to light
    // actually reverts the chrome instead of leaving the dark one in place.
    ACTIVE_PROVIDER.with(|slot| {
        if let Some(old) = slot.borrow_mut().take() {
            if let Some(display) = gtk::gdk::Display::default() {
                gtk::style_context_remove_provider_for_display(&display, &old);
            }
            window.style_context().remove_provider(&old);
        }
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
        *slot.borrow_mut() = Some(provider);
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    /// `apply` must be reversible: light detaches the palette dark attached
    /// and dark re-attaches it. Runs on the `#[gtk::test]` worker so the
    /// display exists; a plain `#[test]` would race the worker's own init.
    #[gtk::test]
    fn apply_is_reversible() {
        let window = gtk::ApplicationWindow::builder().build();
        apply(&window, "dark");
        assert!(
            ACTIVE_PROVIDER
                .try_with(|slot| slot.borrow().is_some())
                .unwrap_or(false),
            "dark theme must attach the palette"
        );
        apply(&window, "light");
        assert!(
            ACTIVE_PROVIDER
                .try_with(|slot| slot.borrow().is_none())
                .unwrap_or(true),
            "light theme must detach the palette"
        );
        apply(&window, "dark");
        assert!(
            ACTIVE_PROVIDER
                .try_with(|slot| slot.borrow().is_some())
                .unwrap_or(false),
            "switching back to dark must re-attach the palette"
        );
    }
}
