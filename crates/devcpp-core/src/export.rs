//! Export of editor selections and whole projects to interchange formats.
//!
//! Dev-C++ files "Export selection to HTML/RTF/TeX" and "Export project to
//! HTML" under File → Import/Export. The formatting lives here as pure
//! functions so the GTK front-end only has to pick files and write bytes.

/// Escapes the three characters HTML markup cares about.
fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Wraps `text` in a minimal HTML document, the selection in a `<pre>` block.
///
/// # Examples
///
/// ```
/// let html = devcpp_core::export::selection_to_html("int main() {}");
/// assert!(html.contains("<pre>"));
/// assert!(html.contains("int main() {}"));
/// ```
#[must_use]
pub fn selection_to_html(text: &str) -> String {
    format!(
        "<!DOCTYPE html>\n\
         <html>\n\
         <head>\n\
         <meta charset=\"utf-8\">\n\
         <title>Dev-C++ export</title>\n\
         </head>\n\
         <body>\n\
         <pre>\n{}\n</pre>\n\
         </body>\n\
         </html>\n",
        escape_html(text)
    )
}

/// Escapes the characters RTF reserves for itself: `{`, `}` and `\`.
fn escape_rtf(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\n' => out.push_str("\\line\n"),
            _ => out.push(ch),
        }
    }
    out
}

/// Wraps `text` in a minimal monospaced RTF document.
#[must_use]
pub fn selection_to_rtf(text: &str) -> String {
    format!(
        "{{\\rtf1\\ansi\\ansicpg1252\\deff0\\nouiconos1\n\
         {{\\fonttbl{{\\f0\\froman Courier New;}}}}\n\
         \\f0\\fs20\n{}\n}}\n",
        escape_rtf(text)
    )
}

/// Wraps `text` in a LaTeX `verbatim` environment.
///
/// Inside `verbatim` LaTeX takes everything literally, so the only sequence
/// that must not appear in the body is the closing tag itself.
#[must_use]
pub fn selection_to_latex(text: &str) -> String {
    format!("\\begin{{verbatim}}\n{text}\n\\end{{verbatim}}\n")
}

/// Builds one HTML page listing the project and each unit's code.
///
/// `units` pairs a display name (the unit's file name) with its source.
#[must_use]
pub fn project_to_html(name: &str, units: &[(String, String)]) -> String {
    let mut body = String::new();
    for (unit_name, code) in units {
        body.push_str(&format!(
            "<h2>{}</h2>\n<pre>\n{}\n</pre>\n",
            escape_html(unit_name),
            escape_html(code)
        ));
    }
    format!(
        "<!DOCTYPE html>\n\
         <html>\n\
         <head>\n\
         <meta charset=\"utf-8\">\n\
         <title>{}</title>\n\
         </head>\n\
         <body>\n\
         <h1>{}</h1>\n\
         {}</body>\n\
         </html>\n",
        escape_html(name),
        escape_html(name),
        body
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_escapes_markup_characters() {
        let html = selection_to_html("if (a < b && c > d) { }");
        assert!(html.contains("a &lt; b &amp;&amp; c &gt; d"));
        assert!(html.contains("<pre>"));
        assert!(html.starts_with("<!DOCTYPE html>"));
    }

    #[test]
    fn rtf_escapes_reserved_characters() {
        let rtf = selection_to_rtf("void f() { \\note }");
        assert!(rtf.contains("\\{"));
        assert!(rtf.contains("\\}"));
        assert!(rtf.contains("\\\\note"));
        assert!(rtf.starts_with("{\\rtf1"));
    }

    #[test]
    fn rtf_turns_newlines_into_line_breaks() {
        let rtf = selection_to_rtf("a\nb");
        assert!(rtf.contains("a\\line\nb"));
    }

    #[test]
    fn latex_wraps_in_verbatim() {
        let tex = selection_to_latex("int x = 1;");
        assert_eq!(tex, "\\begin{verbatim}\nint x = 1;\n\\end{verbatim}\n");
    }

    #[test]
    fn project_html_lists_every_unit() {
        let units = vec![
            (
                "main.cpp".to_string(),
                "int main() { return 0; }".to_string(),
            ),
            ("util.h".to_string(), "void f();".to_string()),
        ];
        let html = project_to_html("Demo", &units);
        assert!(html.contains("<h1>Demo</h1>"));
        assert!(html.contains("<h2>main.cpp</h2>"));
        assert!(html.contains("<h2>util.h</h2>"));
        assert!(html.contains("int main() { return 0; }"));
    }
}
