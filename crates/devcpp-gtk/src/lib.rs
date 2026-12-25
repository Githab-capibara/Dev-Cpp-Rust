//! The GTK4 front-end as a library.
//!
//! The crate ships both a binary (`devcpp-gtk`, see `main.rs`) and this
//! library. The library exposes the [`editor::Editor`] so integration tests
//! and the
//! `find_probe` example can drive it without spawning a window, which the
//! Wayland keyboard path does not allow (see the example's docs).

#![allow(deprecated, missing_docs)]

pub mod bookmark_gutter;
pub mod editor;
pub mod panels;
#[path = "shortcuts.rs"]
pub mod shortcuts;
#[path = "theme.rs"]
pub mod theme;
