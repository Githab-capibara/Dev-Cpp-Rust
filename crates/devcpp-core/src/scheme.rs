//! Syntax colour scheme helpers behind "Editor Options → Colors".
//!
//! Dev-C++ edits the syntax palette element by element (Comment, Keyword,
//! Number, …) with a live preview. The clone keeps the bundled `devcpp-dark`
//! scheme as the base, stores per-element overrides in the config and
//! regenerates a full scheme file from them, so GtkSourceView keeps being the
//! one place that paints the editor.

use std::collections::BTreeMap;

/// Rows of the Colors tab: (label, scheme style name), in Dev-C++ order.
pub const SYNTAX_ELEMENTS: &[(&str, &str)] = &[
    ("Default", "text"),
    ("Comment", "def:comment"),
    ("Keyword", "def:keyword"),
    ("String", "def:string"),
    ("Number", "def:number"),
    ("Identifier", "def:identifier"),
    ("Symbol", "def:operator"),
    ("Type", "def:type"),
    ("Function", "def:function"),
    ("Preprocessor", "def:preprocessor"),
    ("Whitespace", "draw-spaces"),
];

/// Extracts the style name of a `<style name="…">` line.
fn style_name(line: &str) -> Option<&str> {
    let rest = line.split_once("<style name=\"")?.1;
    rest.split_once('"').map(|(name, _)| name)
}

/// Extracts the colour attribute of a style line: `foreground` first, then
/// the plain `color` attribute `draw-spaces` uses.
fn color_attr(line: &str) -> Option<String> {
    for attr in ["foreground=\"", "color=\""] {
        if let Some((_, rest)) = line.split_once(attr) {
            let (value, _) = rest.split_once('"')?;
            if value.starts_with('#') {
                return Some(value.to_lowercase());
            }
        }
    }
    None
}

/// Parses every coloured `<style>` element of a scheme file.
#[must_use]
pub fn parse_style_colors(xml: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in xml.lines() {
        let trimmed = line.trim_start();
        if !trimmed.starts_with("<style ") {
            continue;
        }
        if let (Some(name), Some(color)) = (style_name(trimmed), color_attr(trimmed)) {
            map.insert(name.to_string(), color);
        }
    }
    map
}

/// Rewrites the colour attribute of every overridden style element.
///
/// Elements without a colour attribute gain a `foreground`; styles missing
/// from the file are ignored, so a base scheme may legitimately lack some.
#[must_use]
pub fn scheme_with_overrides(base: &str, overrides: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(base.len());
    for line in base.lines() {
        let trimmed = line.trim_start();
        let rewritten = if trimmed.starts_with("<style ") {
            match style_name(trimmed).and_then(|name| overrides.get(name)) {
                Some(color) => apply_color(line, color),
                None => line.to_string(),
            }
        } else {
            line.to_string()
        };
        out.push_str(&rewritten);
        out.push('\n');
    }
    out
}

/// Replaces the colour attribute inside one style line, inserting one when
/// the element only carries background colours.
fn apply_color(line: &str, color: &str) -> String {
    for attr in ["foreground=\"", "color=\""] {
        if let Some((head, rest)) = line.split_once(attr) {
            let Some((value, tail)) = rest.split_once('"') else {
                return line.to_string();
            };
            if value.starts_with('#') {
                // `tail` starts after the closing quote, so put it back.
                return format!("{head}{attr}{color}\"{tail}");
            }
        }
    }
    match line.rfind("/>") {
        Some(pos) => format!("{} foreground=\"{}\"{}", &line[..pos], color, &line[pos..]),
        None => line.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<style-scheme id=\"t\" _name=\"T\" version=\"1.0\">\n\
  <style name=\"text\" background=\"#1e1e1e\" foreground=\"#d4d4d4\"/>\n\
  <style name=\"comment\" foreground=\"#6a9955\"/>\n\
  <style name=\"current-line\" background=\"#262627\"/>\n\
  <style name=\"draw-spaces\" color=\"#3f3f46\"/>\n\
</style-scheme>\n";

    #[test]
    fn parse_finds_known_colors() {
        let map = parse_style_colors(BASE);
        assert_eq!(map["text"], "#d4d4d4");
        assert_eq!(map["comment"], "#6a9955");
        assert_eq!(map["draw-spaces"], "#3f3f46");
        // Elements without a colour attribute stay out of the map.
        assert!(!map.contains_key("current-line"));
    }

    #[test]
    fn override_replaces_existing_foreground() {
        let mut overrides = BTreeMap::new();
        overrides.insert("comment".to_string(), "#ff0000".to_string());
        let xml = scheme_with_overrides(BASE, &overrides);
        assert!(xml.contains("<style name=\"comment\" foreground=\"#ff0000\"/>"));
        assert!(!xml.contains("#6a9955"));
    }

    #[test]
    fn override_inserts_missing_foreground() {
        let mut overrides = BTreeMap::new();
        overrides.insert("current-line".to_string(), "#abcdef".to_string());
        let xml = scheme_with_overrides(BASE, &overrides);
        assert!(xml.contains("foreground=\"#abcdef\""));
        assert!(xml.contains("background=\"#262627\""));
    }

    #[test]
    fn override_draw_spaces_uses_color_attribute() {
        let mut overrides = BTreeMap::new();
        overrides.insert("draw-spaces".to_string(), "#112233".to_string());
        let xml = scheme_with_overrides(BASE, &overrides);
        assert!(xml.contains("<style name=\"draw-spaces\" color=\"#112233\"/>"));
    }

    #[test]
    fn unknown_style_is_ignored() {
        let mut overrides = BTreeMap::new();
        overrides.insert("nope".to_string(), "#000000".to_string());
        assert_eq!(scheme_with_overrides(BASE, &overrides), BASE);
    }

    #[test]
    fn overrides_round_trip_through_parse() {
        let mut base = String::from("<style-scheme id=\"t\" _name=\"T\" version=\"1.0\">\n");
        for (_, style) in SYNTAX_ELEMENTS {
            base.push_str(&format!(
                "  <style name=\"{style}\" foreground=\"#111111\"/>\n"
            ));
        }
        base.push_str("</style-scheme>\n");
        let mut overrides = BTreeMap::new();
        for (index, (_, style)) in SYNTAX_ELEMENTS.iter().enumerate() {
            overrides.insert(
                (*style).to_string(),
                format!("#{:06x}", 0xa0000 + index as u32),
            );
        }
        let xml = scheme_with_overrides(&base, &overrides);
        let parsed = parse_style_colors(&xml);
        for (style, color) in &overrides {
            assert_eq!(parsed.get(style), Some(color));
        }
    }
}
