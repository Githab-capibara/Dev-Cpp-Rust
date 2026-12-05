# 13. Tool Manager и форматирование исходников

- **Status:** Accepted
- **Date:** 2026-12-05
- **Deciders:** @Githab-capibara
- **Related:** [02. Мозг в GUI-free core](02-core-without-gui.md), [12. Find/Replace](12-find-replace-bar.md)

## Context

Остались два пробела относительно Dev-C++ 6.x:

1. **Tool Manager** (`Source/ToolFrm.pas`, `Source/ToolEditFrm.pas`) — в
   оригинале пользователь регистрирует внешние программы (напр. `astyle`
   или свой скрипт), которые вызываются из меню Tools с подстановкой
   плэйсхолдеров (`%FILE%`, `%COMPILER%`, …). В клоне модель
   `devcpp_core::tools::{ToolEntry, ToolManager, ToolContext}` была написана
   и протестирована, но UI не был: инструменты нельзя было зарегистрировать
   и не было места, где они отображаются.
2. **Форматирование исходников**. Dev-C++ штатно идёт с AStyle
   (`Source/AStyle.pas`); клон заявляет внешний форматтер в конфиге
   (`build.formatter`), но ни читал это поле, ни применял его.

Плюс накопился хвост по предыдущему решению: ADR-12 обещал «расширяется
настройками SearchContext», а `Editor::ensure_search` захардкодил
`regex_enabled(false)` и `case-sensitive(false)` — флажки Match case и
Regex, созданные в баре, ни на что не влияли.

## Decision

**Форматтер живёт в core** (`crates/devcpp-core/src/format.rs`): чистая
функция `format_source(&str, FormatStyle) -> Result<String, FormatError>`
пишет текст в stdin внешнего процесса и забирает результат из stdout.
Никакого временного файла — diff/undo редактируемого буфера остаётся
локальным. `FormatStyle::Clang` (`clang-format`) и `FormatStyle::Artistic`
(`astyle --mode=c --stdout`) покрывают Arch и Fedora без выбора пакета
пользователем. `detect(preferred)` читает `build.formatter` и возвращает
первый установленный вариант; если форматтеров нет — меню показывает
диалог, а не падает. GUI-действие Tools → Format Source (Ctrl+Shift+F)
применяет результат через `Editor::set_text`, который снимает
undo-снапшот (ADR-11), поэтому Ctrl+Z возвращает прежний текст.

**Tool Manager — тонкий UI поверх готовой модели.** `install_menu`
строит пункты меню из `state.config.tools`, по одному `gio::SimpleAction`
`win.tool.<name>` на инструмент (таким образом меню и группа действий не
расходятся). `show_tool_configurator` — ListBox с кнопками Add/Edit/Remove,
`show_tool_editor` — форма Name/Command/Arguments/Directory/«Show console».
Правки пишутся в `config.toml` сразу (иначе регистрация терялась бы при
выходе), после чего меню перестраивается. Запуск: `%FILE%`, `%PROJECT%`,
`%COMPILER%`, `%CPPCOMPILER%`, `%DEBUGGER%`, `%PROJECTFILE%`
раскрываются в `ToolContext`, собранном из живого состояния; вывод пишется
в OutputPanel, `show_console` поднимает `x-terminal-emulator`.

**Флаги поиска наконец читаются.** `ensure_search` собирает
`sourceview::SearchSettings` из чекбоксов (Match case, Regex, Word), а
`connect_toggled` сбрасывает `search.borrow_mut().take()`, так что смена
режима пересоздаёт контекст новыми флагами, а не кеширует старые.

**EditorConfig применяется целиком.** Вместо `apply_font(family, size)`
теперь `apply_editor_config(&EditorConfig)` маппит все поля на свойства
GtkSourceView: номера строк, подсветка текущей строки, авто-индент,
пробелы-вместо-табов, ширина таба, right margin (как «минимапа»),
`BackgroundPatternType::Grid` для подсветки пробелов, матчинг скобок и
`view.set_wrap_mode`. Дополнительно появились действия Font
Larger/Smaller/Reset (`Ctrl+=`, `Ctrl+-`, `Ctrl+0`) и сохранение config в
`Ctrl+S` — Dev-C++ держит эти настройки в реестре, клон — в `config.toml`.

## Consequences

- **Easier:** форматирование работает на машине без AStyle; Tool Manager
  делает то, что обещал адаптер; шаг 1 pt для шрифта, 6…48 pt границы,
  паритет с Insert/Delete font оригинала; конфиг перестаёт быть
  read-only: настройки живут после перезапуска.
- **Harder:** форматтер — внешний процесс, поэтому на «мёртвой» машине
  Tools → Format Source работает вхолостую (диалог «Install clang-format or
  astyle»); `%FILE%` берёт **первый** открытый таб, а не фокусный —
  `current_editor` знает про позицию, но `Editor` не пишет активность
  обратно, это отдельная доработка.
- **Given up:** консольный вывод тула дублируется в OutputPanel; удалить
  устройство (графический редактор настроек вне `devcpp.conf`) не успели —
  только индексированное меню и CLI.
- **Migration:** `apply_font` → `apply_editor_config` (вызовов два, в
  `open_file` и `open_new_editor`); `Gtk-WARNING: No property named
  "textview"` убран — CSS-селектор `textview text { white-space: pre; }`
  невалиден для GtkSourceView, word wrap теперь отключается через
  `view.set_wrap_mode(gtk::WrapMode::None)`.

## Alternatives considered

- **Option A: свой парсер C++ и встроенный форматтер.** Отвергнут: это
  копия AStyle на ~5k строк без поддержки новых стандартов, тогда как
  clang-format ставится из того же [extra].
- **Option B: меню Tools строится статически, регистрация тулов только
  через `config.toml`.** Отвергнуто: пользователь теряет возможность
  добавлять инструмент без правки файла конфига — ровно та фича, ради
  которой Tool Manager и существует.
- **Option C: форматирование через временный файл (как оригинал).**
  Отвергнуто: требует chmod/rm-цикла на каждый вызов и мешает undo —
  `set_text` со снапшотом дешевле и не оставляет мусора в `/tmp`.

## Verification

- `cargo test --workspace` — 103 теста зелёные (включая 8 юнитов
  `format`, 7 интеграционных find/replace, 6 `tools_config`).
- `cargo run --example editor_actions -p devcpp-gtk` — живой прогон:
  «int main( ){int  x=1;» → многострочный вывод clang-format; stderr пуст
  (CSS-варнингов нет).
- `cargo run --example find_probe -p devcpp-gtk` — regex-поиск и
  replace_all на реальном `SourceView::SearchContext`.
- Ручной прогон на Wayland: окно открывается без предупреждений в stderr,
  Tools → Configure Tools ведёт в диалог с Add/Edit/Remove.