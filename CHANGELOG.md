# Changelog

Формат [Keep a Changelog](https://keepachangelog.com/ru/1.1.0/), семвер.

## [Unreleased]

### Added
- **Tool Manager в GUI.** Меню Tools строится из `config.tools`; Tools →
  Configure Tools… открывает редактор (Name / Command / Arguments /
  Directory / «Show console window»), правки сразу пишутся в
  `config.toml` и перестраивают меню. Запуск подставляет `%FILE%`,
  `%PROJECT%`, `%PROJECTFILE%`, `%COMPILER%`, `%CPPCOMPILER%`,
  `%DEBUGGER%`; вывод идёт в Compiler Output, `show_console` поднимает
  terminal.
- **Format Source** (Tools → Format Source, `Shift+Ctrl+F`). Внешний
  форматтер через stdin/stdout без временных файлов: `clang-format` или
  `astyle --mode=c --stdout`, выбор через `build.formatter` с деградацией
  до первого установленного. Нет форматтера — диалог, не падение.
- **Флажки режима поиска.** Find-бар получил Match case / Regex / Word;
  они читаются в `sourceview::SearchSettings`, и любой toggle сбрасывает
  кешированный `SearchContext` — раньше флажки были декоративными.
- **EditorConfig применяется целиком.** `Editor::apply_editor_config`
  маппит все поля на GtkSourceView: номера строк, подсветка текущей строки,
  авто-индент, пробелы-вместо-табов, ширина таба, right margin («минимап»),
  подсветка пробелов (`BackgroundPatternType::Grid`), матчинг скобок,
  режим переноса строк.
- **Font-операции** (`Ctrl+=`, `Ctrl+-`, `Ctrl+0`): шаг 1 pt, границы
  6…48 pt, применение ко всем вкладкам и запись в конфиг.
- **`Ctrl+S` сохраняет и настройки** — раньше Tool Manager терял
  регистрации при выходе.
- **lib-таргет `devcpp_gtk`** (`Editor`, `panels`) — интеграционные тесты и
  примеры строят редактор без окна; на Wayland нельзя подать синтетическое
  нажатие (`wtype` шлёт keystroke'ы, GTK4 превращает их в text commit).
- Тесты: `format.rs` (8 юнитов), `tests/find_replace.rs` (7 интеграционных),
  `tests/tools_config.rs` (6).
- Примеры-пробы: `find_probe` (regex-поиск и replace_all живьём),
  `editor_actions` (форматирование + apply_editor_config).

### Fixed
- `textview text { white-space: pre; }` в editor CSS — невалидный селектор,
  дававший `Gtk-WARNING: No property named "textview"` в stderr; word wrap
  отключается через `view.set_wrap_mode(gtk::WrapMode::None)`.
- `ensure_search` игнорировал чекбоксы (`regex_enabled(false)`,
  `case-sensitive(false)` были захардкожены).
- `apply_font(family, size)` игнорировал остальные поля `EditorConfig`.

### Documents
- `docs/adr/13-tool-manager-and-formatting.md` — решение, последствия,
  альтернативы, результаты проверок.
- Обновлены `README.md` (шорткаты, счётчик тестов 103, таблицы компонентов
  и крейтов), `docs/adr/README.md` (индекс 01–13),
  `crates/devcpp-core/README.md` (модуль `format`),
  `crates/devcpp-gtk/README.md` (lib-таргет, пробы, состав модулей).

[Unreleased]: https://github.com/Githab-capibara/Dev-Cpp/compare