# devcpp — клон Dev-C++ на Rust под Linux

<div align="center">

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![Rust](https://img.shields.io/badge/rust-2021%20edition-orange.svg)](https://www.rust-lang.org)
[![GTK4](https://img.shields.io/badge/GUI-GTK4%20%2B%20GtkSourceView%205-brightgreen.svg)](https://gtk.org)
[![Tests](https://img.shields.io/badge/tests-201%20green-success.svg)](#проверки)

</div>

**devcpp** — нативная среда разработки C/C++ для Linux, повторяющая
Embarcadero Dev-C++ 6.x: мгновенный запуск, нативный GTK4-интерфейс, реальная
компиляция через `make` и полноценный отладчик на GDB MI-2. Без Electron, без
веба, без прослойки виртуальной машины.

## Что внутри

| Компонент | Что делает |
|-----------|------------|
| `devcpp-core` | Мозг IDE без GUI: формат `.dev`, генератор Makefile, авто-детект тулчейна, парсер диагностик GCC/Clang, отладчик GDB MI-2, индекс символов (tree-sitter), комплишн, шаблоны проектов, Tool Manager, сканер To-Do маркеров, TOML-конфиг |
| `devcpp-cli` | Командная строка: создание проектов из шаблонов (`new`), сборка/запуск/отладка, информация о проекте и инструментах |
| `devcpp-gtk` | Интерфейс GTK4 + GtkSourceView 5: меню, тулбар, дерево проекта, класс-браузер, редактор с вкладками (undo/redo, Find/Replace, комплишн), Compiler Output, Debug-панель, мастер «New Project» со списком шаблонов и переключателем C/C++, переход к ошибке кликом, Tool Manager, форматирование исходников, To-Do по проекту, применяемый шести-вкладочный Editor Options (палитра цветов с живым превью, сниппеты, completion, автосохранение), Environment Options и Compiler Options с вкладками Directories/Programs и панелью описания опции, экспорт выделения и проекта в HTML/RTF/Tex, открытие проекта/файла из командной строки, контекстные меню EditorPopup/MessagePopup с File Properties, UnitPopup дерева проекта, диалоги New Function/Variable, окно CPU (регистры и дизассемблирование с пошаговым выполнением инструкций), Attach to Process, PrintFrm с предпросмотром печати |

Ключевая идея архитектуры — см. [docs/design/01-architecture.md](docs/design/01-architecture.md).

## Быстрый старт

```bash
# Сборка (потребует gtk4, gtksourceview-5, gcc/g++, gdb, make)
cargo build --release

# Создать проект из шаблона и посмотреть его
./target/release/devcpp templates
./target/release/devcpp new hello --template "Console Application" --dir ./projects

# Собрать и запустить (CLI повторяет пайплайн IDE)
./target/release/devcpp run ./projects/hello.dev

# Пересобрать с нуля, удалить артефакты, проверить синтаксис без линковки
./target/release/devcpp build --rebuild ./projects/hello.dev
./target/release/devcpp build --clean ./projects/hello.dev
./target/release/devcpp check ./projects/hello.dev

# Запустить IDE — с проектом или без
./target/release/devcpp-gtk
./target/release/devcpp-gtk ./projects/hello.dev
```

Минимальный пример из кода — в e2e-тестах: они создают проект, собирают его
через `make`, запускают и проверяют вывод (`crates/devcpp-core/tests/e2e.rs`).
CLI покрыт интеграционными тестами на реальном компиляторе
(`crates/devcpp-cli/tests/cli.rs`: `new` → `build` → `run`, ошибка сборки =
ненулевой код, диагностика печатается один раз).

## Горячие клавиши редактора и IDE

| Комбинация | Действие |
|------------|----------|
| `Ctrl+F9` / `Ctrl+F10` / `Ctrl+F8` | Компиляция / Компиляция и запуск / Отладка |
| `F12` | Пересобрать всё (Rebuild All — как в Dev-C++) |
| `F2` | Переключить брейкпоинт |
| `Ctrl+B` / `Ctrl+Shift+B` | Закладка / следующая закладка; нумерованные слоты 0–9 — Edit → Toggle _Bookmark / Goto _Bookmark, цифра в левой колонке gutter'а |
| `Ctrl+N` / `Ctrl+O` / `Ctrl+S` / `Shift+Ctrl+S` | Новый файл / Открыть / Сохранить / Сохранить как |
| `Ctrl+Q` | Выход |
| `Ctrl+Space` | Автодополнение |
| `Ctrl+Z` / `Ctrl+Y` (`Shift+Ctrl+Z`) | Отменить / Вернуть |
| `Ctrl+X` / `Ctrl+C` / `Ctrl+V` / `Ctrl+A` | Вырезать / Копировать / Вставить / Выделить всё |
| `Ctrl+F` / `Ctrl+H` | Найти / Заменить (Escape закрывает панель, `Return` — следующее совпадение) |
| `Shift+Ctrl+F` | Форматировать файл внешним форматтером (`build.formatter`, clang-format или astyle) |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Шрифт редактора: больше / меньше / сброс (сохраняется в конфиг) |
| `Alt+F`…`Alt+H` | Меню по мнемоникам |

## Проверки

```bash
cargo fmt --all -- --check                     # форматирование
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                          # 111 тестов (включая rebuild/clean/syntax check)
```

## Документация

| Документ | О чём |
|----------|-------|
| [docs/design/01-architecture.md](docs/design/01-architecture.md) | Архитектура: core без GUI, GUI-слой, пайплайн сборки |
| [AGENTS.md](AGENTS.md) | Правила работы: разведка через GitNexus (`impact`/`query`/`context`), гейты, авторство коммитов |
| [docs/adr/](docs/adr/README.md) | Архитектурные решения в формате Michael Nygard (01–14) |
| [crates/devcpp-core/README.md](crates/devcpp-core/README.md) | API ядра: проекты, сборка, диагностики, отладчик, символы |
| [crates/devcpp-gtk/README.md](crates/devcpp-gtk/README.md) | GUI-слой: окно, редактор, панели, мастер проектов |
| [crates/devcpp-cli/README.md](crates/devcpp-cli/README.md) | CLI: создание проектов, состояние инструментов |

## Лицензия

Двойная лицензия [MIT](LICENSE-MIT) **OR** [Apache-2.0](LICENSE-APACHE) —
выбирайте любую. Обоснование — [docs/adr/10](docs/adr/10-licensing-mit-apache.md).

## Источник совместимости

Формат `.dev`, шаблоны и генератор Makefile сверены с оригинальными
исходниками Dev-C++ (`reference/*.pas` — Delphi/Pascal). Они **не** входят в
репозиторий, так как являются GPL-кодом upstream-проекта; см.
[docs/adr/07-reference-sources.md](docs/adr/07-reference-sources.md).

## Известные отклонения

Сворачивание блоков кода (fold-стрелки, Collapse All/Uncollapse All) не
воспроизведено: ни GtkSourceView 5.22, ни GTK4 не имеют API фолдинга и
скрытия строк у `GtkTextView`, а свой фолдинг возможен лишь удалением и
возвратом текста, что ломает флаг изменённого файла и undo. Обоснование —
[docs/adr/24](docs/adr/24-folding-platform-deviation.md).