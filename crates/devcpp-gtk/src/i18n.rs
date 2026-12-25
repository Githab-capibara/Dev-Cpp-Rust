//! Translation scaffold (report P2: «Локализация: каркас переводов»).
//!
//! Dev-C++ ships its UI strings in `.po`/`.mo` catalogs. The clone keeps the
//! same shape: every user-visible string gets a stable key, and [`t`] looks
//! the key up in the catalog for the active locale. Full gettext needs
//! libgettext plus generated `.mo` files, which the build environment does
//! not guarantee, so the scaffold is a bundled table instead: keys resolve
//! through [`catalogs`], and a locale table (e.g. Russian) slots in behind
//! the same API without touching call sites.
//!
//! Wiring is incremental — replace a literal with `t("menu.file.print")`
//! and add the translation when a catalog for that locale exists. Unknown
//! keys and unknown locales fall back to the key itself, so an unwired
//! string still renders exactly as before.

// Scaffold: strings migrate to `t()` one at a time as catalogs land, so the
// unused helpers are intentional until the first translation ships.
#![allow(dead_code)]

use std::collections::HashMap;
use std::env;
use std::sync::OnceLock;

/// Bundled catalogs, keyed by locale code. English is the source language:
/// its "catalog" is the key itself, so only non-English locales need entries.
fn catalogs() -> &'static HashMap<&'static str, HashMap<&'static str, &'static str>> {
    static CATALOGS: OnceLock<HashMap<&'static str, HashMap<&'static str, &'static str>>> =
        OnceLock::new();
    CATALOGS.get_or_init(HashMap::new)
}

/// The locale code of `raw` (e.g. `ru_RU.UTF-8` → `ru`), the part gettext
/// treats as the language before territory and encoding.
fn locale_code(raw: &str) -> String {
    raw.split(['.', '@', '_'])
        .next()
        .unwrap_or("C")
        .to_ascii_lowercase()
}

/// The active locale code, from `LC_ALL`/`LANG`, defaulting to `C`.
#[must_use]
pub fn locale() -> String {
    let raw = env::var("LC_ALL")
        .or_else(|_| env::var("LANG"))
        .unwrap_or_else(|_| "C".to_string());
    locale_code(&raw)
}

/// Translates `key` for the active locale; unknown keys fall back to the
/// key itself.
#[must_use]
pub fn t(key: &str) -> String {
    catalogs()
        .get(locale().as_str())
        .and_then(|table| table.get(key))
        .map_or_else(|| key.to_string(), |s| (*s).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_code_strips_territory_and_encoding() {
        assert_eq!(locale_code("ru_RU.UTF-8"), "ru");
        assert_eq!(locale_code("en_US"), "en");
        assert_eq!(locale_code("C"), "c");
        assert_eq!(locale_code(""), "");
    }

    #[test]
    fn unknown_keys_fall_back_to_the_key() {
        assert_eq!(t("menu.file.print"), "menu.file.print");
    }
}
