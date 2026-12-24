//! Compiler options, modelled on Dev-C++'s `TdevCompilerSet` (`Source/devCFG.pas`).
//!
//! The original stores every option as a record in a per-compiler-set list:
//! a *switch string* (`-Wall`, `-march=`, …), flags saying which of the three
//! toolchain steps it applies to, and optionally a *choice list* for dropdown
//! rendering. Boolean options hold a plain value, list options an index into
//! `choices` (`0` = not selected).
//!
//! The `.dev` `CompilerSettings=` key persists the values as a comma separated
//! index list, so the index order below must stay stable across versions.

/// Static metadata for one compiler option: the analogue of `TCompilerOption`
/// with `Value` moved out into the owning project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionDef {
    /// Stable id (original `ID_COPT_*` constant name).
    pub id: &'static str,
    /// Value written to the command line when the option is active.
    pub setting: &'static str,
    /// Applies to C compilation.
    pub is_c: bool,
    /// Applies to C++ compilation.
    pub is_cpp: bool,
    /// Applies to the link step.
    pub is_linker: bool,
    /// Dropdown choices; index 0 is always the blank "not selected" entry.
    pub choices: &'static [&'static str],
    /// One-line help text shown in the description panel of
    /// `CompOptionsFrm` when the option row is clicked.
    pub description: &'static str,
}

impl OptionDef {
    /// True when this option contributes a switch to the command line.
    #[must_use]
    pub fn is_active(&self, value: u32) -> bool {
        if self.choices.is_empty() {
            value != 0
        } else {
            value != 0 && (value as usize) < self.choices.len()
        }
    }

    /// The concrete command-line switch for `value`, or `None` when inactive.
    #[must_use]
    pub fn switch(&self, value: u32) -> Option<String> {
        if !self.is_active(value) {
            return None;
        }
        if self.choices.is_empty() {
            Some(self.setting.to_string())
        } else {
            let item = self.choices[value as usize];
            // A choice entry is `Label=Flag`; the part after `=` is the flag.
            let flag = item.split_once('=').map_or(item, |(_, f)| f);
            Some(format!("{}{}", self.setting, flag))
        }
    }
}

/// Which toolchain step a flag list is being rendered for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// C compiler invocation.
    C,
    /// C++ compiler invocation.
    Cpp,
    /// Link step.
    Link,
}

impl Step {
    /// Whether `opt` applies to this step.
    ///
    /// Dev-C++ marks an option with three flags (`IsC`, `IsCpp`, `IsLinker`);
    /// `-g3` and `-pg` are marked for all three, so they appear both in
    /// `CFLAGS`/`CXXFLAGS` and in `LDFLAGS`, exactly like the original's
    /// `IsLinker` column in the options table UI.
    /// Whether `opt` applies to this step.
    ///
    /// Dev-C++ marks an option with three flags (`IsC`, `IsCpp`, `IsLinker`);
    /// `-g3` and `-pg` are marked for all three, so they appear both in
    /// `CFLAGS`/`CXXFLAGS` and in `LDFLAGS`, exactly like the original's
    /// `IsLinker` column in the options table UI. The dialog needs the same
    /// test to split the table into per-step pages.
    pub fn matches(self, opt: &OptionDef) -> bool {
        match self {
            Self::C => opt.is_c,
            Self::Cpp => opt.is_cpp,
            Self::Link => opt.is_linker,
        }
    }
}

const fn d(
    id: &'static str,
    setting: &'static str,
    is_c: bool,
    is_cpp: bool,
    is_linker: bool,
    choices: &'static [&'static str],
    description: &'static str,
) -> OptionDef {
    OptionDef {
        id,
        setting,
        is_c,
        is_cpp,
        is_linker,
        choices,
        description,
    }
}

/// The complete option table, in Dev-C++'s original order.
///
/// The index of an entry is stable across versions and is what `CompilerSettings=`
/// persists, so entries must never be reordered — only appended to.
pub const OPTION_DEFS: &[OptionDef] = &[
    // --- C options -------------------------------------------------------
    d(
        "ANSIC",
        "-ansi",
        true,
        true,
        false,
        &[],
        "Generates ANSI-compatible code; some GNU extensions become errors.",
    ),
    d(
        "NOASM",
        "-fno-asm",
        true,
        true,
        false,
        &[],
        "Disables the assembler keywords asm, inline and typeof so they can be used as identifiers.",
    ),
    d(
        "TRADITIONAL",
        "-traditional-cpp",
        true,
        true,
        false,
        &[],
        "Makes the preprocessor act in a more traditional (K&R) way.",
    ),
    // --- Code generation --------------------------------------------------
    d(
        "ARCH",
        "-march=",
        true,
        true,
        false,
        ARCH,
        "Generates code for the specified target architecture.",
    ),
    d(
        "TUNE",
        "-mtune=",
        true,
        true,
        false,
        ARCH,
        "Tunes the code for the specified CPU without restricting the architecture.",
    ),
    d(
        "BUILTINPROC",
        "-m",
        true,
        true,
        false,
        BUILTIN,
        "Enables builtin processor support (MMX, SSE, AVX and friends).",
    ),
    d(
        "OPTIMIZE",
        "-O",
        true,
        true,
        false,
        OPTIMIZE,
        "Optimisation level; higher levels trade debugging fidelity for speed.",
    ),
    d(
        "PTRWIDTH",
        "-m",
        true,
        true,
        true,
        PTRWIDTH,
        "Width of pointers; changing it changes the data model.",
    ),
    d(
        "STD",
        "-std=",
        true,
        true,
        false,
        STD,
        "Language dialect the sources are compiled as.",
    ),
    // --- Warnings ---------------------------------------------------------
    d(
        "WARNING",
        "-w",
        true,
        true,
        false,
        &[],
        "Suppresses all warning messages.",
    ),
    d(
        "WARNINGPLUS",
        "-Wall",
        true,
        true,
        false,
        &[],
        "Turns on most warning messages.",
    ),
    d(
        "WARNINGEX",
        "-Wextra",
        true,
        true,
        false,
        &[],
        "Turns on even more warning messages (-Wextra).",
    ),
    d(
        "ISOCONFORM",
        "-pedantic",
        true,
        true,
        false,
        &[],
        "Issues all the warnings demanded by strict ISO conformance.",
    ),
    d(
        "SYNTAXONLY",
        "-fsyntax-only",
        true,
        true,
        false,
        &[],
        "Checks the syntax only, without generating any code.",
    ),
    d(
        "TREATASERROR",
        "-Werror",
        true,
        true,
        false,
        &[],
        "Makes all warnings into errors.",
    ),
    d(
        "FAILONFIRST",
        "-Wfatal-errors",
        true,
        true,
        false,
        &[],
        "Stops compilation after the first error encountered.",
    ),
    // --- Profiling --------------------------------------------------------
    d(
        "PROFILE",
        "-pg",
        true,
        true,
        true,
        &[],
        "Adds profiling support so gprof can measure the program.",
    ),
    // --- Linker -----------------------------------------------------------
    d(
        "OBJC",
        "-lobjc",
        false,
        false,
        true,
        &[],
        "Links the Objective-C runtime library.",
    ),
    d(
        "DEBUG",
        "-g3",
        true,
        true,
        true,
        &[],
        "Produces debugging information, including macro definitions.",
    ),
    d(
        "NOLIBS",
        "-nostdlib",
        true,
        true,
        true,
        &[],
        "Does not use the standard system libraries and start files.",
    ),
    d(
        "WIN32",
        "-mwindows",
        true,
        true,
        true,
        &[],
        "GUI application: hides the console window on Windows.",
    ),
    d(
        "STRIP",
        "-s",
        false,
        false,
        true,
        &[],
        "Removes all symbol and relocation information from the output.",
    ),
    // --- Output -----------------------------------------------------------
    d(
        "MEM",
        "-fverbose-asm",
        true,
        true,
        false,
        &[],
        "Produces verbose assembly listings with memory information.",
    ),
    d(
        "ASSEMBLY",
        "-S",
        true,
        true,
        false,
        &[],
        "Stops after the assembly stage and keeps the .s files.",
    ),
    d(
        "PIPES",
        "-pipe",
        true,
        true,
        false,
        &[],
        "Uses pipes between compilation stages instead of temporary files.",
    ),
];

/// `-march=` / `-mtune=` target architecture choices (Dev-C++ `devCFG.pas`).
pub const ARCH: &[&str] = &[
    "",
    "This CPU=native",
    "i386=i386",
    "i486=i486",
    "i586=i586",
    "i686=i686",
    "Pentium=pentium",
    "Pentium MMX=pentium-mmx",
    "Pentium Pro=pentiumpro",
    "Pentium 2=pentium2",
    "Pentium 3=pentium3",
    "Pentium 4=pentium4",
    "Conroe=core2",
    "Nehalem=corei7",
    "Sandy=corei7-avx",
    "K6=k6",
    "K6-2=k6-2",
    "K6-3=k6-3",
    "Athlon=athlon",
    "Athlon Tbird=athlon-tbird",
    "Athlon 4=athlon-4",
    "Athlon XP=athlon-xp",
    "Athlon MP=athlon-mp",
    "K8=k8",
    "K8 Rev.E=k8-sse3",
    "K10=barcelona",
    "Bulldozer=bdver1",
];

/// `-m=` built-in processor function choices.
pub const BUILTIN: &[&str] = &[
    "",
    "MMX=mmx",
    "3D Now=3dnow",
    "SSE=sse",
    "SSE2=sse2",
    "SSE3=sse3",
    "SSSE3=ssse3",
    "SSE4=sse4",
    "SSE4A=sse4a",
    "SSE4.1=sse4.1",
    "SSE4.2=sse4.2",
    "AVX=avx",
    "FMA4=fma4",
    "XOP=xop",
    "AES=aes",
];

/// `-O=` optimization level choices.
pub const OPTIMIZE: &[&str] = &[
    "",
    "Low=1",
    "Med=2",
    "High=3",
    "Highest (fast)=fast",
    "Size (s)=s",
    "Debug (g)=g",
];

/// `-m` pointer width choices.
pub const PTRWIDTH: &[&str] = &["", "32bit=m32", "64bit=m64"];

/// `-std=` dialect choices.
///
/// The first four are the entries Dev-C++ 5.11 shipped and the `.dev`
/// `CompilerSettings=` key of an existing project keeps pointing at them, so
/// they must never move. Everything else is appended after them: the newer
/// C and C++ standards the original's later builds also offer.
pub const STD: &[&str] = &[
    "",
    "ISO C90=c90",
    "ISO C99=c99",
    "ISO C++=c++98",
    "ISO C++11=c++11",
    "GNU C90=gnu90",
    "GNU C99=gnu99",
    "GNU C++=gnu++98",
    "GNU C++11=gnu++11",
    "ISO C11=c11",
    "ISO C17=c17",
    "GNU C11=gnu11",
    "GNU C17=gnu17",
    "ISO C++14=c++14",
    "ISO C++17=c++17",
    "ISO C++20=c++20",
    "GNU C++14=gnu++14",
    "GNU C++17=gnu++17",
    "GNU C++20=gnu++20",
];

/// Number of options in [`OPTION_DEFS`].
pub const OPTION_COUNT: usize = OPTION_DEFS.len();

/// Returns the switches active for `step`, in table order.
///
/// `values` is the per-project option vector indexed like [`OPTION_DEFS`];
/// missing entries default to `0` (off).
#[must_use]
pub fn switches_for(step: Step, values: &[u32]) -> Vec<String> {
    OPTION_DEFS
        .iter()
        .enumerate()
        .filter(|(i, o)| step.matches(o) && o.is_active(values.get(*i).copied().unwrap_or(0)))
        .filter_map(|(i, o)| o.switch(values.get(i).copied().unwrap_or(0)))
        .collect()
}

/// True when the `-g3` debug-info option is enabled.
#[must_use]
pub fn debug_info_enabled(values: &[u32]) -> bool {
    OPTION_DEFS
        .iter()
        .enumerate()
        .any(|(i, o)| o.id == "DEBUG" && o.is_active(values.get(i).copied().unwrap_or(0)))
}
#[cfg(test)]
mod tests {
    use super::*;

    fn values(pairs: &[(&str, u32)]) -> Vec<u32> {
        let mut v = vec![0u32; OPTION_COUNT];
        for (id, val) in pairs {
            let i = OPTION_DEFS.iter().position(|o| o.id == *id).expect("id");
            v[i] = *val;
        }
        v
    }

    /// Every option carries a help text: the description panel of
    /// `CompOptionsFrm` stays empty otherwise.
    #[test]
    fn every_option_has_a_description() {
        for def in OPTION_DEFS {
            assert!(
                !def.description.trim().is_empty(),
                "option {} has no description",
                def.id
            );
        }
    }

    #[test]
    fn boolean_option_emits_its_setting() {
        let v = values(&[("WARNINGPLUS", 1)]);
        assert_eq!(switches_for(Step::Cpp, &v), vec!["-Wall".to_string()]);
    }

    #[test]
    fn zero_means_off() {
        let v = values(&[("WARNINGPLUS", 0)]);
        assert!(switches_for(Step::Cpp, &v).is_empty());
    }

    #[test]
    fn choice_option_uses_choice_flag() {
        let v = values(&[("STD", 4)]);
        assert_eq!(switches_for(Step::Cpp, &v), vec!["-std=c++11".to_string()]);
    }

    #[test]
    fn arch_choice_maps_label_to_flag() {
        let v = values(&[("ARCH", 2)]);
        assert_eq!(switches_for(Step::C, &v), vec!["-march=i386".to_string()]);
    }

    #[test]
    fn out_of_range_choice_is_inactive() {
        let v = values(&[("STD", 99)]);
        assert!(switches_for(Step::Cpp, &v).is_empty());
    }

    #[test]
    fn steps_are_separated() {
        // `-Wall` is compile-only, `-s` link-only, `-g3` both.
        let v = values(&[("WARNINGPLUS", 1), ("STRIP", 1), ("DEBUG", 1)]);
        assert_eq!(
            switches_for(Step::Cpp, &v),
            vec!["-Wall".to_string(), "-g3".to_string()]
        );
        assert_eq!(
            switches_for(Step::Link, &v),
            vec!["-g3".to_string(), "-s".to_string()]
        );
        assert!(switches_for(Step::C, &v).contains(&"-Wall".to_string()));
    }

    #[test]
    fn debug_info_flag_detected() {
        assert!(debug_info_enabled(&values(&[("DEBUG", 1)])));
        assert!(!debug_info_enabled(&values(&[("DEBUG", 0)])));
    }

    #[test]
    fn option_table_is_stable() {
        assert_eq!(OPTION_COUNT, 25);
        assert_eq!(OPTION_DEFS[0].id, "ANSIC");
        assert_eq!(OPTION_DEFS[24].id, "PIPES");
    }
}
