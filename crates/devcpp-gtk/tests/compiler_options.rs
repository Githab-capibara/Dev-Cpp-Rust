//! Compiler Options dialog (Dev-C++ parity, section 1.12).
//!
//! The original stores 25 compiler options, each with three flags saying
//! which toolchain step it applies to, and a choice list for dropdown
//! options. The `.dev` `CompilerSettings=` key persists them as a vector of
//! `u32` in `OPTION_DEFS` order, indistinguishably from a checkbox (0/1) or a
//! choice index (0 = not selected). These tests pin both encodings, because
//! a wrong one silently corrupts the build flags.
use devcpp_core::compiler_options::{self, OptionDef, Step};

/// Every option the original lists is present in the clone's table.
#[test]
fn the_table_covers_all_twenty_five_options() {
    assert_eq!(compiler_options::OPTION_DEFS.len(), 25);
    let ids: Vec<&str> = compiler_options::OPTION_DEFS.iter().map(|d| d.id).collect();
    // The groups the parity report calls out: C, code generation, warnings,
    // profiling, linker and output.
    for required in [
        "ANSIC",
        "NOASM",
        "TRADITIONAL",
        "ARCH",
        "TUNE",
        "BUILTINPROC",
        "OPTIMIZE",
        "PTRWIDTH",
        "STD",
        "WARNING",
        "WARNINGPLUS",
        "WARNINGEX",
        "ISOCONFORM",
        "SYNTAXONLY",
        "TREATASERROR",
        "FAILONFIRST",
        "PROFILE",
        "OBJC",
        "DEBUG",
        "NOLIBS",
        "WIN32",
        "STRIP",
        "MEM",
        "ASSEMBLY",
        "PIPES",
    ] {
        assert!(ids.contains(&required), "{required} missing from the table");
    }
}

/// `-std=` is a dropdown in the original, and the choice list must contain the
/// standard the makefile currently hard-codes (`c++17`) plus the other C and
/// C++ standards Dev-C++ offers.
#[test]
fn std_is_a_choice_list_not_a_boolean() {
    let std = find("STD");
    assert!(!std.choices.is_empty(), "-std= must be a dropdown");
    for standard in [
        "c++98", "c++11", "c++14", "c++17", "c++20", "c90", "c99", "c11", "c17",
    ] {
        assert!(has_flag(&std, standard), "-std= is missing {standard}");
    }
    // The clone's makefile default stays reachable, so nothing regresses.
    let default_index = std
        .choices
        .iter()
        .position(|c| flag_of(c) == "c++17")
        .expect("c++17 must stay a choice");
    assert_eq!(
        std.switch(default_index as u32).as_deref(),
        Some("-std=c++17")
    );
}

/// The debug flag the report flagged as missing (`-g3`) reaches all three
/// steps, exactly like the original's `IsLinker` column.
#[test]
fn debug_reaches_c_cpp_and_the_linker() {
    let debug = find("DEBUG");
    assert!(debug.is_active(1));
    assert_eq!(debug.switch(1).as_deref(), Some("-g3"));
    assert!(Step::C.matches(&debug), "-g3 belongs in CFLAGS");
    assert!(Step::Cpp.matches(&debug), "-g3 belongs in CXXFLAGS");
    assert!(Step::Link.matches(&debug), "-g3 belongs in LDFLAGS");
}

/// Boolean options encode as 0/1, choice options as an index with 0 meaning
/// "off". Mixing them up is the classic corruption this guards against.
#[test]
fn checkbox_and_dropdown_encodings_stay_distinct() {
    let wall = find("WARNINGPLUS");
    assert!(wall.choices.is_empty());
    assert!(!wall.is_active(0), "0 means off for a checkbox");
    assert!(wall.is_active(1), "1 means on for a checkbox");
    assert_eq!(wall.switch(0), None, "an off checkbox contributes nothing");

    let arch = find("ARCH");
    assert!(!arch.choices.is_empty());
    assert!(
        !arch.is_active(0),
        "index 0 is the blank 'not selected' entry"
    );
    assert!(arch.is_active(1), "any other index selects a choice");
    assert_eq!(
        arch.switch(1).as_deref(),
        Some("-march=native"),
        "the flag is the part after ="
    );
}

/// The three groups the original shows as tabs each have their own pages, and
/// an option flagged for two steps appears on both pages.
#[test]
fn options_are_split_across_the_three_steps() {
    let debug = find("DEBUG");
    let libs = find("STRIP");
    assert!(Step::Link.matches(&libs) && !Step::C.matches(&libs));
    assert!(Step::C.matches(&debug) && Step::Link.matches(&debug));

    let c_count = compiler_options::OPTION_DEFS
        .iter()
        .filter(|d| Step::C.matches(d))
        .count();
    let link_count = compiler_options::OPTION_DEFS
        .iter()
        .filter(|d| Step::Link.matches(d))
        .count();
    assert!(c_count > 0 && link_count > 0, "each tab has options");
}

/// A settings vector in `OPTION_DEFS` order renders into real switches.
#[test]
fn a_settings_vector_renders_into_switches() {
    let mut values = vec![0u32; compiler_options::OPTION_DEFS.len()];
    set(&mut values, "WARNINGPLUS", 1);
    set(&mut values, "OPTIMIZE", opt_index("OPTIMIZE", "2"));
    set(&mut values, "DEBUG", 1);

    let switches = compiler_options::switches_for(Step::Cpp, &values);
    for expected in ["-Wall", "-O2", "-g3"] {
        assert!(
            switches.iter().any(|s| s == expected),
            "{expected} missing from {switches:?}"
        );
    }
    // A checkbox left off must not appear.
    assert!(!switches.iter().any(|s| s == "-Werror"));
}

/// The linker-only options do not leak into the compile flags.
#[test]
fn linker_only_stays_out_of_the_compile_flags() {
    let mut values = vec![0u32; compiler_options::OPTION_DEFS.len()];
    set(&mut values, "STRIP", 1);
    set(&mut values, "OBJC", 1);
    assert!(compiler_options::switches_for(Step::C, &values).is_empty());
    let link = compiler_options::switches_for(Step::Link, &values);
    assert!(link.contains(&"-s".to_string()));
    assert!(link.contains(&"-lobjc".to_string()));
}

/// `-fsyntax-only` (the Syntax Check mode) is a warning-group option, not a
/// separate code path.
#[test]
fn syntax_only_is_an_option() {
    let syntax = find("SYNTAXONLY");
    assert_eq!(syntax.switch(1).as_deref(), Some("-fsyntax-only"));
    assert!(Step::C.matches(&syntax));
}

/// Whether a choice entry renders to  (entries are ).
fn has_flag(def: &OptionDef, flag: &str) -> bool {
    def.choices.iter().any(|c| flag_of(c) == flag)
}

/// The flag part of a choice entry, i.e. everything after the .
fn flag_of(entry: &str) -> &str {
    entry.split_once('=').map_or(entry, |(_, f)| f)
}

fn find(id: &str) -> OptionDef {
    *compiler_options::OPTION_DEFS
        .iter()
        .find(|d| d.id == id)
        .expect("option present")
}

/// Writes `value` at the index of `id`.
fn set(values: &mut [u32], id: &str, value: u32) {
    let index = compiler_options::OPTION_DEFS
        .iter()
        .position(|d| d.id == id)
        .expect("option present");
    values[index] = value;
}

/// The choice index that renders to `setting`.
fn opt_index(id: &str, setting: &str) -> u32 {
    let def = find(id);
    def.choices
        .iter()
        .position(|c| flag_of(c) == setting)
        .expect("choice present") as u32
}
