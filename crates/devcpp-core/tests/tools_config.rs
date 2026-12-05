//! Integration test for the Tool Manager model in core.
//!
//! The GUI wrapper (`crates/devcpp-gtk`) owns the dialogs; the behaviour that
//! must never regress is the data model behind them: placeholders, registry
//! operations and the round-trip through the config file, which is what makes
//! a registered tool survive a restart.

use std::path::PathBuf;

use devcpp_core::config::Config;
use devcpp_core::tools::{ToolContext, ToolEntry, ToolManager, ToolOutput};

fn ctx() -> ToolContext {
    ToolContext {
        project_dir: PathBuf::from("/tmp/proj"),
        project_file: PathBuf::from("/tmp/proj/app.dev"),
        active_file: PathBuf::from("/tmp/proj/main.cpp"),
        compiler: "gcc".to_string(),
        cpp_compiler: "g++".to_string(),
        debugger: "gdb".to_string(),
    }
}

#[test]
fn tool_placeholders_expand() {
    let tool = ToolEntry {
        name: "count".to_string(),
        command: "wc".to_string(),
        args: "-l %FILE%".to_string(),
        working_dir: String::new(),
        show_console: false,
    };
    let args = tool.expand_args(&ctx());
    assert!(args.contains("-l /tmp/proj/main.cpp"), "got {args}");
}

#[test]
fn registry_add_find_remove() {
    let mut manager = ToolManager::new();
    assert!(manager.find("x").is_none());
    manager.add(ToolEntry {
        name: "x".to_string(),
        command: "echo".to_string(),
        args: "hi".to_string(),
        working_dir: String::new(),
        show_console: false,
    });
    assert!(manager.find("x").is_some());
    assert!(manager.remove("x"));
    assert!(manager.find("x").is_none());
    assert!(!manager.remove("x"));
}

#[test]
fn runs_a_real_tool() {
    // `true` exists on every POSIX system and exits 0.
    let true_tool = ToolManager {
        tools: vec![ToolEntry {
            name: "noop".to_string(),
            command: "true".to_string(),
            args: String::new(),
            working_dir: "/tmp".to_string(),
            show_console: false,
        }],
    };
    let out: ToolOutput = true_tool.run("noop", &ctx()).expect("run true");
    assert!(out.success);
}

#[test]
fn missing_tool_is_reported_not_panicked() {
    let manager = ToolManager {
        tools: vec![ToolEntry {
            name: "ghost".to_string(),
            command: "definitely-not-a-program".to_string(),
            args: String::new(),
            working_dir: String::new(),
            show_console: false,
        }],
    };
    let err = manager.run("ghost", &ctx());
    assert!(
        err.is_err(),
        "a missing binary must be an error, not a panic"
    );
}

#[test]
fn tools_survive_a_config_round_trip() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("config.toml");
    let mut config = Config::default();
    config.tools.push(ToolEntry {
        name: "count".to_string(),
        command: "wc".to_string(),
        args: "-l %FILE%".to_string(),
        working_dir: "/tmp".to_string(),
        show_console: true,
    });
    config.save_to(&path).expect("save");

    // The loader falls back to defaults on a corrupt file, so a failure here
    // means the write was broken.
    let loaded = Config::load_from(&path);
    assert_eq!(loaded.tools.len(), 1, "tool must round-trip through TOML");
    assert_eq!(loaded.tools[0].name, "count");
    assert_eq!(loaded.tools[0].args, "-l %FILE%");
    assert!(loaded.tools[0].show_console);
}

#[test]
fn editor_config_round_trip_keeps_all_fields() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("config.toml");
    let mut config = Config::default();
    config.editor.show_line_numbers = false;
    config.editor.tab_width = 8;
    config.editor.insert_spaces = false;
    config.editor.word_wrap = true;
    config.editor.show_minimap = true;
    config.save_to(&path).expect("save");

    let loaded = Config::load_from(&path);
    assert!(!loaded.editor.show_line_numbers);
    assert_eq!(loaded.editor.tab_width, 8);
    assert!(!loaded.editor.insert_spaces);
    assert!(loaded.editor.word_wrap);
    assert!(loaded.editor.show_minimap);
}
