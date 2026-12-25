//! User configuration.
//!
//! Dev-C++ stores its global settings in the Windows registry plus an
//! `ini`-style configuration file (`Source/CFGData.pas`). The clone uses a
//! TOML file in the user's config directory, which is easier to read, diff and
//! version.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Editor appearance settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorConfig {
    /// Font family.
    pub font_family: String,
    /// Font size in points.
    pub font_size: u16,
    /// Show line numbers.
    pub show_line_numbers: bool,
    /// Show the current-line highlight.
    pub highlight_current_line: bool,
    /// Show whitespace.
    pub show_whitespace: bool,
    /// Tab width.
    pub tab_width: u16,
    /// Insert spaces instead of tabs.
    pub insert_spaces: bool,
    /// Auto-indent after `{`.
    pub auto_indent: bool,
    /// Brace matching.
    pub brace_matching: bool,
    /// Show the minimap.
    pub show_minimap: bool,
    /// Wrap long lines.
    pub word_wrap: bool,
    /// Indentation width; Dev-C++ keeps it separate from `tab_width`
    /// ("Editor Options" → General → Indentation).
    pub indent_width: u16,
    /// Show the right margin line.
    pub right_margin_visible: bool,
    /// Column the right margin is drawn at (0 = off).
    pub right_margin_position: u16,
    /// Colour of the right margin, as `#rrggbb`.
    pub right_margin_color: String,
    /// Colour scheme name; Dev-C++ ships several as `.ini` theme files.
    pub style_scheme: String,
    /// Highlight symbols under the cursor (Dev-C++ "Highlight matching symbols").
    pub highlight_matching_symbols: bool,
    /// Remove trailing whitespace of edited lines on save.
    pub trailing_ws_trim: bool,
    /// Home key moves to the first non-blank character first, then column 0.
    pub smart_home_end: bool,
    /// Allow the caret to move past the end of the line.
    pub caret_past_eol: bool,
    /// Caret style (0 = caret, 1 = block, 2 = underline).
    pub caret_style: u16,
    /// Keep the active file backed up on every save.
    pub backup_enabled: bool,
    /// How many backups to rotate per file.
    pub backup_count: u8,
    /// Save the active file every `autosave_interval` seconds.
    pub autosave_enabled: bool,
    /// Auto-save interval in seconds; 0 disables the timer.
    pub autosave_interval: u16,
    /// Read and write source files as UTF-8 (Dev-C++ "Use UTF-8 encoding").
    pub utf8: bool,
    /// Automatic completion popups are enabled at all.
    pub completion_enabled: bool,
    /// The popup follows a `.` member access.
    pub completion_trigger_dot: bool,
    /// The popup follows a `->` member access.
    pub completion_trigger_arrow: bool,
    /// The popup only appears once the typed prefix reaches this length.
    pub completion_min_chars: u16,
    /// Completion draws its candidates from the project symbol index.
    pub symbol_completion: bool,
    /// Prefix matching against the index is case sensitive.
    pub completion_case_sensitive: bool,
    /// User snippets (Editor Options → Snippets). A config written before
    /// this field existed must still offer the eight original blocks, so the
    /// serde default is the bundled list, not an empty vector.
    #[serde(default = "crate::snippets::default_snippets")]
    pub snippets: Vec<crate::snippets::Snippet>,
    /// Per-element foreground colours of the custom syntax scheme
    /// (Editor Options → Colors); empty means the bundled scheme as shipped.
    pub style_colors: std::collections::BTreeMap<String, String>,
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            font_family: "Consolas".to_string(),
            font_size: 10,
            show_line_numbers: true,
            highlight_current_line: true,
            show_whitespace: false,
            tab_width: 4,
            // Dev-C++ writes real tab characters by default (`WantTabs`).
            insert_spaces: false,
            auto_indent: true,
            brace_matching: true,
            show_minimap: false,
            word_wrap: false,
            indent_width: 4,
            right_margin_visible: false,
            right_margin_position: 80,
            right_margin_color: "#ccffff".to_string(),
            style_scheme: String::new(),
            highlight_matching_symbols: true,
            trailing_ws_trim: false,
            smart_home_end: true,
            caret_past_eol: false,
            caret_style: 0,
            backup_enabled: false,
            backup_count: 1,
            autosave_enabled: false,
            autosave_interval: 300,
            utf8: true,
            completion_enabled: true,
            completion_trigger_dot: true,
            completion_trigger_arrow: true,
            completion_min_chars: 2,
            symbol_completion: true,
            completion_case_sensitive: false,
            snippets: crate::snippets::default_snippets(),
            style_colors: std::collections::BTreeMap::new(),
        }
    }
}

/// Build settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BuildConfig {
    /// C compiler command.
    pub c_compiler: String,
    /// C++ compiler command.
    pub cpp_compiler: String,
    /// Linker driver command.
    pub linker: String,
    /// Debugger command.
    pub debugger: String,
    /// Build tool command.
    pub make: String,
    /// Formatter command (`astyle`).
    pub formatter: String,
    /// Profiler command (`gprof`).
    pub profiler: String,
    /// Number of parallel jobs; `0` means "auto".
    pub parallel_jobs: usize,
    /// Whether "Pause console programs after return" is on. Dev-C++ keeps the
    /// console window open after a console program exits so its output stays
    /// readable (`EnviroFrm` → Execution).
    pub pause_console: bool,
    /// Command used to profile a program; Dev-C++ runs `gprof <exe> gmon.out`.
    pub profile_cmd: String,
}

impl Default for BuildConfig {
    fn default() -> Self {
        Self {
            c_compiler: "gcc".to_string(),
            cpp_compiler: "g++".to_string(),
            linker: "g++".to_string(),
            debugger: "gdb".to_string(),
            make: "make".to_string(),
            formatter: "astyle".to_string(),
            profiler: "gprof".to_string(),
            parallel_jobs: 0,
            pause_console: true,
            profile_cmd: "gprof".to_string(),
        }
    }
}

/// The whole configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Editor appearance.
    pub editor: EditorConfig,
    /// Build settings.
    pub build: BuildConfig,
    /// Recently opened project files.
    pub recent_projects: Vec<PathBuf>,
    /// External tools.
    pub tools: Vec<crate::tools::ToolEntry>,
    /// GTK theme name; empty means the system default.
    pub theme: String,
    /// Interface language (`EnviroFrm`); empty follows the system locale.
    pub language: String,
    /// Show the toolbar.
    pub show_toolbar: bool,
    /// Restore the window geometry on start.
    pub remember_window_size: bool,
    /// Show Tip of the Day on start (TipOfTheDayFrm's checkbox).
    pub tips_at_startup: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            editor: EditorConfig::default(),
            build: BuildConfig::default(),
            recent_projects: Vec::new(),
            tools: Vec::new(),
            theme: String::new(),
            language: String::new(),
            show_toolbar: true,
            remember_window_size: true,
            tips_at_startup: true,
        }
    }
}

impl Config {
    /// Path of the configuration file.
    ///
    /// Uses `$XDG_CONFIG_HOME/devcpp/config.toml`, falling back to
    /// `~/.config/devcpp/config.toml`.
    #[must_use]
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("devcpp")
            .join("config.toml")
    }

    /// Loads the configuration, falling back to defaults when absent/corrupt.
    #[must_use]
    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    /// Loads the configuration from an explicit path.
    #[must_use]
    pub fn load_from(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        toml::from_str(&text).unwrap_or_default()
    }

    /// Writes the configuration.
    ///
    /// # Errors
    /// Returns an error when the file cannot be written.
    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::path())
    }

    /// Writes the configuration to an explicit path.
    ///
    /// # Errors
    /// Returns an error when the file cannot be written.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(path, text)
    }

    /// Adds a project to the recent list, keeping it unique and capped.
    pub fn push_recent(&mut self, project: &Path) {
        self.recent_projects.retain(|p| p != project);
        self.recent_projects.insert(0, project.to_path_buf());
        self.recent_projects.truncate(10);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn round_trips_through_toml() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.toml");
        let mut config = Config::default();
        config.editor.font_size = 16;
        config.editor.show_line_numbers = false;
        config.push_recent(Path::new("/tmp/a.dev"));
        config.save_to(&path).expect("save");
        let loaded = Config::load_from(&path);
        assert_eq!(loaded.editor.font_size, 16);
        assert!(!loaded.editor.show_line_numbers);
        assert_eq!(loaded.recent_projects[0], PathBuf::from("/tmp/a.dev"));
    }

    #[test]
    fn missing_file_yields_defaults() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = Config::load_from(&dir.path().join("nope.toml"));
        assert_eq!(config, Config::default());
    }

    #[test]
    fn corrupt_file_yields_defaults() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "this is not toml {{{").expect("write");
        assert_eq!(Config::load_from(&path), Config::default());
    }

    #[test]
    fn recent_projects_are_unique_and_capped() {
        let mut config = Config::default();
        for i in 0..15 {
            config.push_recent(Path::new(&format!("/tmp/p{i}.dev")));
        }
        config.push_recent(Path::new("/tmp/p0.dev"));
        assert_eq!(config.recent_projects.len(), 10);
        assert_eq!(config.recent_projects[0], PathBuf::from("/tmp/p0.dev"));
    }
}

#[cfg(test)]
mod compat_tests {
    use super::*;

    #[test]
    fn old_configs_still_load() {
        // A config written before the parity fields existed must deserialise
        // with the new defaults filled in, never error out.
        let old = r#"font_family = "Monospace"
font_size = 12
show_line_numbers = true
highlight_current_line = true
show_whitespace = false
tab_width = 4
insert_spaces = true
auto_indent = true
brace_matching = true
show_minimap = false
word_wrap = false
"#;
        let cfg: EditorConfig = toml::from_str(old).expect("old editor config");
        assert_eq!(cfg.tab_width, 4);
        assert_eq!(cfg.indent_width, 4);
        assert_eq!(cfg.right_margin_position, 80);
        assert!(cfg.smart_home_end);
        // A pre-snippets config must gain the eight bundled blocks, not an
        // empty list, or Edit → Insert Snippet would lose its rows.
        assert_eq!(cfg.snippets, crate::snippets::default_snippets());
    }

    #[test]
    fn round_trip_keeps_new_fields() {
        let cfg = EditorConfig {
            indent_width: 2,
            right_margin_visible: true,
            right_margin_position: 100,
            style_scheme: "Ocean".to_string(),
            autosave_enabled: true,
            autosave_interval: 60,
            ..EditorConfig::default()
        };
        let text = toml::to_string(&cfg).expect("serialize");
        let back: EditorConfig = toml::from_str(&text).expect("deserialize");
        assert_eq!(cfg, back);
    }
}
