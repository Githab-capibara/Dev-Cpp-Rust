# Аудит паритета UI: оригинал Dev-C++ 6.3 vs клон devcpp

- **Status:** Audit / TODO
- **Date:** 2026-12-05
- **Deciders:** @Githab-capibara
- **Reference:** `reference/` (частичный) + `wangleihd/dev-cpp` clone (полный,
  60 форм, `main.dfm` 2979 строк, 144 действия)
- **Purpose:** Полный реестр несоответствий UI: меню, диалоги, тулбары,
  расположение элементов.

---

## 1. Меню. Оригинал `main.dfm` vs клон `install_menu`

Оригинал имеет **10 подменю**: File, Edit, Search, View, Project, Execute,
Tools, AStyle, Window, Help. Клон имеет **8**: File, Edit, Build, Debug,
Tools, View, Help (+None). Отсутствуют целиком: **Search**, **Project**,
**AStyle** (отдельное), **Window**.

### 1.1 Подменю оригинала, по которым в клоне нет аналога

| Подменю ориг. | Действия (ориг.) | Статус в клоне |
|---|---|---|
| **Search** | Find, Find in all files, Replace, Replace all, Search again, Search again backwards, Incremental, Goto function, Goto line | Нет подменю; `find`/`replace` лежат в **Edit** |
| **Project** | New unit, Add to project, Remove from project, Project options | Нет; есть только дерево проекта в панели |
| **AStyle** | Format current file, Format options | Частично: `win.format` в **Tools** |
| **Window** | List…, Next, Previous, Full screen | Нет |
| **View/Toolbars** | 8 чекбоксов тулбаров (Main/Edit/Search/Project/Compile and Run/Compilers/Specials/Classes) | Нет |
| **File** | New (Source/Project/Template/Class), Open, Save, Save As, Save Project As, Save All, Close, Close Project, Close All, Properties, Import (MSVC), Export (HTML/RTF/Tex/Project), Print, Print SU, Recent list, Clear history, Exit | Клон: New Project, New File, Open, Save, Save As, Quit |
| **Execute** | Compile, Run, Compile&Run, Rebuild all, Syntax check, Syntax check current, Exec params, Makefile, Clean, Profile analysis, Delete profiling | Клон: Compile, Compile and Run, Rebuild All (`F12`), Clean, Syntax Check, Jump to Error, Debug |
| **Tools** | Compiler options, Environment options, Editor options, Configure shortcuts, Configure tools | Клон: Toolchain, Configure Tools |
| **Window/Help** | Help, Show tips, About, Donate | Клон: About |
| **Debug** | Debug, Run, Continue, Step over, Step into, Add watch, Edit watch, Remove watch, Modify watch, Watch item, Attach process, Stop execution, Goto breakpoint, Next/Prev line, Next/Step instruction, Skip function, Insert/Toggle/Goto breakpoint | Клон: Run, Continue, Step, Next |
| **Edit** | Undo, Redo, Cut, Copy, Paste, Select All, Insert (Date/Time, Comment header), Toggle bookmark, Goto bookmark, Comment, Uncomment, Toggle comment, Toggle comment inline, Indent, Unindent, Collapse all, Uncollapse all, Duplicate line, Delete line, Move selection up/down | Клон: Undo, Redo, Cut, Copy, Paste, Select All, Find, Replace, Complete code, Toggle breakpoint |
| **Class browser** | New class, New member, New var, Goto declaration, Goto definition, View all/project/current/includes, Show inherited, Add/Rename/Remove folder | Нет |
| **Project** (внутри) | New folder, Remove folder, Rename folder | Нет |
| **File props** | File properties, Unit properties, Open with | Нет |
| **ToDo** | View ToDo list, Add ToDo item | Нет |

### 1.2 Порядок и раскладка меню (позиционный паритет)

Оригинал File-меню порядок: New ▸, ─, Open, Save, Save As, Save Project As,
Save All, ─, Close, Close Project, Close All, ─, Properties, ─, Import ▸,
Export ▸, ─, Print, Print selected unit, ─, Recent ▸, Clear history, ─, Exit.

Клон: New Project, New File, ─, Open, Save, Save As, ─, Quit.
**Различие:** нет `New ▸` подменю с 5 пунктами (Source/Project/─/Template/
Class) — клон кладёт оба пункта плоско; порядок перепутан относительно
оригинала (New Project идёт первым, в оригинале — подменю «New», где первый
пункт Source, второй Project).

### 1.3 Прочее меню оригинала, чего нет

- Checkable-пункты (AutoCheck) с состоянием: ProjectManager, Statusbar,
  Full screen, все Toolbars. Клон не имеет ни одного toggle-пункта.
- GroupIndex 9 — в оригинале Exit/Donate прижаты к правому краю.

---

## 2. Попапы (Popup menus)

| Оригинал | Содержимое | Клон |
|---|---|---|
| `EditorPopup` | Goto declaration, Goto definition, ─, Close, Close all, Close all except this, ─, Open folder, ─, Undo, Redo, ─, Cut, Copy, Paste, Select all, ─, Swap header/source, ─, Move to other view, ─, Insert, Toggle bookmark, Goto bookmark, ─, Toggle breakpoint, Add watch, ─, Add ToDo, ─, File properties | Клон `show_context_menu`: Compile, Compile and Run, ─, Toggle breakpoint, ─, Complete code |
| `UnitPopup` | Remove from project, Rename, ─, Close, Open containing folder, Set as active, … | Нет |
| `ClassBrowserPopup`, `ProjectPopup`, `ToDoPopup`, `OutputPopup` | … | Нет |

**Оригинал EditorPopup = 22+ пункта; клон = 5.**

---

## 3. Диалоги (окна)

Оригинал: **60 `.dfm` форм**. Клон: 6 диалогов (`Choose the project folder`,
`New Project`, `New file`, `Open project or file`, `Save as`, `Configure
Tools`, `Tool`).

### Полный список форм оригинала с отсутствующими

| Форма | Назначение | Клон |
|---|---|---|
| `AboutFrm` | About | Нет (только `show_info`?) |
| `AddToDoFrm` | Добавить ToDo | Нет |
| `CompOptionsFrm` / `CompOptionsFrame` | Настройки компилятора (5 вкладок) | Нет |
| `CPUFrm` | окно CPU/assembly при debug | Нет |
| `EditorList` | список открытых редакторов | Нет |
| `EditorOptFrm` | Editor options (Editor/Display/Code/Format/Highlight вкладки) | Нет |
| `EnviroFrm` | Environment options (General/Paths/External/File associations/Appearance) | Нет |
| `ExceptionFrm` | диалог исключения/краша | Нет |
| `FilePropertiesFrm` | свойства файла | Нет |
| `FindFrm` | Find/Replace dialog (модальный!) | Частично — Inline бар |
| `FormatterOptionsFrm` | AStyle options | Нет |
| `FunctionSearchFrm` | поиск функции | Нет |
| `GotoLineFrm` | перейти к строке | Нет |
| `IconFrm` | редактор иконки | Нет |
| `ImportCBFrm`, `ImportMSVCFrm` | импорт проектов | Нет |
| `IncrementalFrm` | инкрементальный поиск | Нет |
| `LangFrm` | выбор языка | Нет |
| `NewClassFrm`, `NewFunctionFrm`, `NewVarFrm` | мастер кода | Нет |
| `NewProjectFrm` | мастер нового проекта | **Есть** |
| `NewTemplateFrm` | новый шаблон | Нет |
| `ParamsFrm` | параметры запуска | Нет |
| `PrintFrm` | печать | Нет |
| `ProcessListFrm` | список процессов (attach debugger) | Нет |
| `ProfileAnalysisFrm` | профилирование gprof | Нет |
| `ProjectOptionsFrm` | настройки проекта (6 вкладок) | Нет |
| `RemoveUnitFrm` | удалить юнит | Нет |
| `TipOfTheDayFrm` | совет дня | Нет |
| `ToolFrm` | Tool Manager | **Есть** (`show_tool_configurator`) |
| `ToolEditFrm` | редактор тула | **Есть** (`show_tool_editor`) |
| `ViewToDoFrm` | список ToDo | Нет |
| `WindowListFrm` | список окон | Нет |

---

## 4. Главное окно: панели, тулбары, статусбар

### 4.1 Тулбары (`main.dfm`, `ToolMain/ToolEdit/ToolSearch/ToolProject/ToolCompileandRun/ToolCompilers/ToolSpecials/ToolClasses`)

Клон `build_toolbar` — единственный горизонтальный Box с 6 кнопками.
Оригинал — **8 отдельных панелей-тулбаров**, каждая показывается/скрывается
через View → Toolbars, с иконками (`Images = dmMain.MenuImages_NewLook`).
Клон: нет панелей, нет иконок на кнопках toolbar (есть только текст).

### 4.2 Layout оригинала (примерно)

```
┌─────────────────────────────────────────────────────┐
│ Menu bar (10 подменю)                                │
├─────────────────────────────────────────────────────┤
│ 8 toolbars (dockable, horizontal rows)               │
├──────────┬──────────────────────────────────────────┤
│ Left     │ Editor (tabs)                            │
│ dock     ├──────────────────────────────────────────┤
│ Project  │ Bottom dock                              │
│ View     │ Compiler Output / Debug output / ToDo    │
│          │                                          │
├──────────┴──────────────────────────────────────────┤
│ statusbar: [..] [Line col] [Caps] [..]   pbCompilation │
└─────────────────────────────────────────────────────┘
```

Клон: HeaderBar с PopoverMenuBar + toolbar, затем Notebook(editors) и
OutputPanel внизу, statusbar. Слева — нет дерева проекта dock (оно в
отдельной колонке, но не как dock panel с заголовком).

### 4.3 Statusbar

Оригинал: панели с Line/Col, Insert mode, Caps/Num, zoomed font, **progress
bar компиляции** (`pbCompilation`, `MainForm.pbCompilation.Position`).
Клон `panels.rs statusbar`: строка/столбец/режим — без progress bar.

---

## 5. Дизайн / тема

- Оригинал: VCL Theme (`vcl.Themes`), 25 стилей в EnviroForm (`ListBoxStyle`),
  шрифты UI отдельно (`cbUIfont`, `cbUIfontsize`), иконки (`IcoLib`,
  `MenuImages_NewLook`), splash image, фоновые картинки.
- Клон: GTK4 native (Adwaita), CSS только `textview` шрифт. Никаких тем,
  шрифтов UI, иконок на кнопках.

---

## 6. Что есть в клоне, но не в оригинале (модернизация — оставляем)

- Inline Find/Replace bar (в оригинале модальный `FindFrm`).
- HeaderBar с PopoverMenuBar (GTK4 не имеет menu bar в окне).
- Notebook редакторов вместо MDI/VCL pages.

---

## 7. Приоритеты

**P0 — функции оригинала, отсутствующие полностью:**
1. Подменю Search, Project, AStyle, Window в меню.
2. Checkable-пункты (toggle) с состоянием.
3. Диалоги: GotoLine, FunctionSearch, ProjectOptions, CompOptions,
   EnviroOptions, EditorOptions, Params, ProcessList, About, Print, FileProps,
   WindowList, ToDo (View/Add), CPU view.
4. Тулбары с иконками + 8 панелей + переключение через View > Toolbars.
5. Progress bar компиляции в statusbar.
6. EditorPopup: довести до 22 пунктов.
7. Class browser popup + actBrowserNewClass/NewMember/NewVar.
8. ~~Syntax check, Rebuild all, Clean~~ — сделано (ADR-14); остаётся
   Profiling (Profile analysis / Delete profiling) и Exec params.
9. Export (HTML/RTF/Tex), Print, Import MSVC.
10. Bookmarks (toggle/goto), Comment/Uncomment, Indent/Unindent, Collapse,
    Duplicate/Delete line, Move selection.

**P1 — декомпозиция и дизайн:**
11. Меню: точный порядок пунктов и сепараторов подменью New ▸, Import ▸,
    Export ▸, Recent ▸.
12. Иконки на кнопках тулбаров.
13. Внешний вид панелей-доков с заголовками.