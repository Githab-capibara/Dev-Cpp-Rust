# devcpp-gtk

GTK4-фронтенд IDE: нативный интерфейс, повторяющий компоновку Dev-C++ 6.x.
Весь мозг — в [`devcpp-core`](../devcpp-core/README.md); здесь только
отображение и события.

| Модуль | Что делает |
|--------|------------|
| [`app.rs`](src/app.rs) | Главное окно: меню (File/Edit/Search/View/Execute/Debug/Tools/Help) с мнемониками `Alt+<буква>`, тулбар, акселераторы через `set_accels_for_action`, мастер New Project (Enter = создать, Escape = закрыть), Save/Save As (безымянная вкладка уходит в Save As), **Tool Manager** (меню из `config.tools`, Configure Tools, запуск с `%FILE%`/`%PROJECT%`/… и выводом в OutputPanel), **Format Source** (`Ctrl+Shift+F`), **Execute-паритет** (Rebuild All `F12`, Clean, Syntax Check — те же режимы, что в CLI), контекстное меню редактора, Edit-операции над строками (Duplicate/Delete/Move, Comment/Uncomment/Toggle comment, Indent/Unindent, Insert date, Select line), Save All / Close / Close All, View-переключатели (Word wrap, Whitespace, Project Manager, Output & Debug, Status bar), Execute → Parameters, открытие проекта/файла из argv, поллинг build/отладки |
| [`editor.rs`](src/editor.rs) | Вкладка редактора на GtkSourceView 5: файл на диске, автоподсветка языка, комплишн-поповер (`.`/`->` авто, `Ctrl+Space`, Tab/Enter — вставка, Escape — закрытие), **свои undo/redo** (snapshot'ы буфера, батч по `buffer.changed`), **Find/Replace-бар** (`sourceview::SearchContext` + флажки Match case / Regex / Word), **apply_editor_config** (все поля `EditorConfig` → свойства GtkSourceView), **Edit-операции над строками** (duplicate/delete/move, comment/uncomment/toggle, indent/unindent, insert date, select line — через общий `rewrite_selected_lines`, новые строки сохраняются) |
| [`panels.rs`](src/panels.rs) | Дерево проекта, класс-браузер, Compiler Output (диагностики помнят строку лога — клик переводит к ошибке), Debug-панель (стек, переменные, брейкпоинты, консоль) |

## Компоновка окна

```
┌───────────────────────────────────────────────┐
│ header bar: меню + тулбар                      │
├──────────┬────────────────────────────────────┤
│ project  │ notebook редакторов (GtkSourceView) │
│ tree     ├────────────────────────────────────┤
│ + class  │ Compiler Output / Debug            │
│ browser  │                                    │
├──────────┴────────────────────────────────────┤
│ status bar | строка, столбец, режим            │
└───────────────────────────────────────────────┘
```

## Тесты и пробы
Крейт открывает lib-таргет `devcpp_gtk` (`Editor`, `panels`), чтобы
интеграционные тесты и примеры могли строить редактор без окна:

```bash
# Find/Replace: regex, match case, replace_all, пересоздание контекста
GDK_BACKEND=wayland cargo test -p devcpp-gtk --test find_replace

# Живой прогон форматирования + apply_editor_config (stderr должен быть пуст)
GDK_BACKEND=wayland cargo run --example editor_actions -p devcpp-gtk

# Живой прогон regex-поиска и replace_all
GDK_BACKEND=wayland cargo run --example find_probe -p devcpp-gtk

# Edit-операции над строками: comment/uncomment, indent/unindent, move
GDK_BACKEND=wayland cargo test -p devcpp-gtk --test editor_lines
```

Wayland не пропускает синтетические нажатия (`wtype` шлёт keystroke'ы, но
GTK4 превращает их в text commit, и контроллер не срабатывает), поэтому
пробы вызывают те же обработчики, что и меню.
## Сборка и запуск

```bash
cargo build --release -p devcpp-gtk
./target/release/devcpp-gtk                 # пустое окно + стартовая вкладка
./target/release/devcpp-gtk hello.dev       # сразу открыть проект и его юниты
./target/release/devcpp-gtk main.cpp        # открыть файл во вкладке
```

Окно открывается maximized; стартовая untitled-вкладка берёт фокус, чтобы
набор никогда не попадал на кнопки тулбара, и закрывается сама, как только
открывается проект (пустая и немодифицированная).

Зависит от системных библиотек: `gtk4`, `gtksourceview-5`, `gcc`/`g++`
(сборка), `gdb` (отладка), `make`.