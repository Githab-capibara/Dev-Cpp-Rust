# 03. Parity Implementation — TODO

- **Status:** In progress
- **Date:** 2026-12-06
- **Deciders:** @Githab-capibara
- **Reference:** `wangleihd/dev-cpp` (Orwell Dev-C++ 6.3 fork)
- **Purpose:** Tracked plan to close the gaps found in `02-ui-parity-audit.md`.
- **Source doc:** `docs/design/02-ui-parity-audit.md`

Legend: ☐ not started · ◐ in progress · ☑ done

---

## Stage 1 — Core (crates/devcpp-core)

### 1.1 Compiler options ☑
- [x] Replace boolean `compiler_options: Vec<i32>` with an indexed `Vec<u32>`
      plus `compiler_options::OPTION_DEFS` covering all 25 original options.
- [x] `.dev` back-compat: `CompilerSettings=` indices round-trip (u32).
- [x] `-std=` choice list (C89/C99/C++98/C++11 + GNU variants), `-O=` levels,
      `-march=`/`-mtune=`/`-m=` choice lists, `-g3`, `-pg`, `-Werror` etc.
- [x] Three flag sets: C flags, C++ flags, linker flags (`CFLAGS`/`CXXFLAGS`/`LDFLAGS`).
- [x] Syntax check uses the same flag set + includes.
- [x] Unit tests (8) + updated makefile test.

### 1.2 Templates ☑
- [x] Added Hello World, Hello World Input, OpenMP, std::thread, File Editor
      templates (11 built-ins now, original's main set).
- [x] Compile test: every built-in template unit compiles with system g++.
- [ ] Custom `.template` file loading — deferred (YAGNI: no UI consumer yet).

### 1.3 Diagnostics ☑
- [x] Parse MSVC format `file(line,col): error C1234` (4 tests).

### 1.4 Debugger ☑
- [x] Conditional breakpoints (`-break-insert -c COND`), `set_breakpoint_condition`.
- [x] Function breakpoints (`set_function_breakpoint`).
- [x] Watchpoints (`set_watchpoint`, read/write).
- [x] Attach to process (`attach`), core file (`core_file`).
- [x] Registers (`refresh_registers`, `refresh_register_values`).
- [x] Disassembly (`disassemble`).
- [x] Enable/disable (`set_breakpoint_enabled`), skip N hits (`skip_breakpoint`).
- [x] Integration tests against real GDB (conditional stop, function bp, watchpoint).
- [ ] UI: watch list, attach dialog, CPU window — Stage 2.

### 1.5 Editor config ☑
- [x] Autosave (enable + interval).
- [x] Right margin visible + position + colour.
- [x] Indent width (separate from tab width).
- [x] Smart home/end, trailing-space trim, cursor past EOL, caret style.
- [x] Style scheme field (themes).
- [x] Backup enable + count.
- [x] `BuildConfig::pause_console` + `profile_cmd`.
- [x] Back-compat test: pre-parity configs load with defaults.
- [ ] UI + application of each setting — Stage 2.

---

## Stage 2 — GUI (crates/devcpp-gtk)

### 2.1 Menu parity ☐
- [x] Top-level: File, Edit, Search, View, Execute, Debug, Tools, Help
      (menu model rebuilt on Reopen changes; every item is a `gio` action).
- [x] File: Reopen + Clear List, Save All, Close, Close All.
- [x] Edit: Delete, Select Line, Select All, Duplicate/Delete/Move Line,
      Comment/Uncomment/Toggle Comment, Indent/Unindent, Insert Date.
- [x] Search: Find…, Replace…, Find Next, Find Previous, Go to Line.
- [x] View: Editor Font submenu, Word Wrap, Whitespace, Project Manager,
      Output & Debug, Status Bar, Editor Configuration.
- [x] Execute: Parameters (→ `options.cmd_line_args`).

- [ ] File: New▸(Source/Project/Template/Class), Close Project, Properties,
      Import, Export (HTML/RTF/Tex), Print, Exit.
- [x] Edit: Insert▸Date.
- [ ] Edit: Toggle/Goto Bookmarks, Collapse/Uncollapse, Comment Header.
- [x] Search: Find in files (project-wide, case + whole word), Find
      Next/Previous bound to `F3`/`Shift+F3`, Goto function (symbol index).
- [ ] Search: Incremental (Find-while-typing inside the open buffer).
- [ ] View: 8 toolbar checkboxes, To-Do list, floating panels.
- [x] Project: New unit, Add file, Remove file, Project options.
- [ ] Execute: Syntax check current, Makefile, Stop execution,
      Goto breakpoint.
- [x] Tools: Compiler options (3 tabs, checkbox + dropdown, Apply ->
      `CompilerSettings=`).
- [ ] Tools: Environment options, Configure shortcuts.
- [ ] Debug: attach, CPU window.
- [ ] Window: List, Next, Previous, Full screen.
- [ ] Help: Help, Tips.

### 2.2 Toolbars ☐
- [ ] 8 toolbars: Main, Edit, Search, Project, Compile and Run, Compilers,
      Specials, Classes — dockable bar with visibility toggles.

### 2.3 Dialogs ☐
- [x] Compiler options: 3 tabs (C / C++ / Linker), all 25 original options,
      `-std=` extended to C11/C17/C++14/17/20 with stable indices.
- [ ] Project options (8 tabs).
- [ ] Editor options (11 tabs).
- [ ] Environment options.
- [ ] Configure shortcuts.
- [ ] AStyle options.

### 2.4 Output panel ☐
- [ ] Replace TextView with a clickable table: Line / Col / Unit / Message + severity icon.
- [ ] Tabs: Compiler, Compile log, Debugging, Find results.

### 2.5 Recent files ☐
- [ ] File ▸ Reopen submenu populated from `Config::recent_projects`, + Clear history.

### 2.6 Editor ☐
- [ ] Bookmark gutter + marks.
- [ ] Code folding.
- [ ] Autosave timer.
- [ ] Right margin position.
- [ ] Style scheme switching (themes).
- [ ] Comment/uncomment, indent/unindent, duplicate line, delete line, move lines.
- [ ] Collapse / uncollapse.
- [ ] Smart home/end.

### 2.7 Panels ☐
- [ ] To-Do panel + parser.
- [ ] Debug tab on the left side.
- [ ] Variable tree (`-var-create` / `-var-list-children`).

### 2.8 Class browser ☐
- [ ] Goto declaration / definition.
- [ ] Inherited view.

### 2.9 Extra ☐
- [ ] Goto line / goto function dialogs.
- [x] Find in files across project units; hits render `path:line:column`,
      click jumps via `Editor::goto_column`.
- [ ] Find results tab in the output panel (own notebook page).
- [ ] Incremental search.
- [ ] CPU window.
- [ ] Profile analysis.
- [ ] Context menus (Editor, Unit, Project, Message, Browser, Debug, Folder).
- [ ] Statusbar with panels.
- [ ] Print + Export HTML/RTF/Tex.