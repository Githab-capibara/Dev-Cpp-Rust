# Architecture Decision Records

Формат [Michael Nygard](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions):
статус, дата, контекст, решение, последствия, альтернативы. Каждая запись —
необратимое на момент принятия решение; отменённые помечаются
`Superseded by ADR-NN`.

| ADR | Решение | Статус |
|-----|---------|--------|
| [01. GUI-стек: GTK4 + GtkSourceView 5](01-gui-stack-gtk4-sourceview.md) | Нативный GTK4-интерфейс, notebook вместо MDI, TreeView для дерева проекта | Accepted |
| [02. Мозг IDE в GUI-free crate devcpp-core](02-core-without-gui.md) | Вся логика тестируется без display server; GUI — тонкий слой | Accepted |
| [03. Формат `.dev` по первоисточнику](03-dev-file-format-from-source.md) | Посимвольная совместимость с Dev-C++ 6.x, round-trip тесты | Accepted |
| [04. Сборка через Makefile и `make` в фоновом джобе](04-makefile-pipeline.md) | Инкрементальность и лог как в оригинале | Accepted |
| [05. GDB MI-2 конечным автоматом](05-gdb-mi-state-machine.md) | Типизированные события вместо regex по строкам | Accepted |
| [06. Гейт качества](06-quality-gates.md) | fmt + clippy `-D warnings` + e2e на реальном компиляторе | Accepted |
| [07. Исходники Dev-C++ (Pascal) вне репозитория](07-reference-sources.md) | `reference/` локальный; атрибуция в README | Accepted |
| [08. Compile & Run: вывод программы через тот же пайплайн](08-build-and-run-streaming.md) | `RunMode::BuildAndRun` исполняется внутри build-джоба | Accepted |
| [09. Комплишн: поповер GTK4 поверх headless-движка](09-completion-popover.md) | Живой индекс символов + `Ctrl+Space`/авто-`.`/`->` | Accepted |
| [10. Лицензия: MIT OR Apache-2.0](10-licensing-mit-apache.md) | Двойная лицензия, оба текста в дереве | Accepted |
| [11. Undo/Redo — snapshot'ы буфера](11-undo-redo-snapshot-stack.md) | GtkSourceView 5 без публичного undo API; батчи по `buffer.changed` | Accepted |
| [12. Find/Replace — бар и `SearchContext`](12-find-replace-bar.md) | Немодальный поиск/замена на стороне GtkSourceView | Accepted |
| [13. Tool Manager и форматирование исходников](13-tool-manager-and-formatting.md) | Внешние инструменты `.dev`-моделью, `clang-format`/`astyle` через stdin | Accepted |
| [14. Rebuild All, Clean, Syntax Check через `RunMode`](14-execute-menu-rebuild-clean-syntax-check.md) | Три режима меню Execute, цели make без гонки `-j`, проверка синтаксиса мимо make | Accepted |
| [15. To-Do — парсер в core, панель в GTK](15-todo-list-core-parser-gtk-panel.md) | Маркеры `TODO`/`FIXME`/`XXX`, чистый скан в `devcpp-core`, клик по строке ведёт на файл | Accepted |
| [16. Editor Options с применением и инкрементальный поиск](16-editor-options-dialog-and-incremental-search.md) | OK диалога пишет конфиг и переприменяет к редакторам; найден баг правого маржина | Accepted |
| [17. П1-меню: экспорт в core, импорт — заглушка, Printer Setup — диалог печати](17-p1-menu-completion-export-import-printer.md) | Чистые функции экспорта в `devcpp-core`, пункты импорта с честным сообщением, UTF-8-тоггл в Edit | Accepted |
| [18. П1-батч B: Editor Options — шесть вкладок, сниппеты и живая палитра](18-p1-editor-options-six-tabs.md) | Colors → `devcpp-custom.xml` + live preview, Snippets → позиционные действия меню, completion-настройки в `CompletionPrefs` | Accepted |
| [19. Welcome-страница покидает ноутбук; dev-хуки `DEVCP_OPEN_ACTION`/`DEVCP_TAB`](19-welcome-page-lifecycle-and-dev-hooks.md) | Индекс страницы == индекс редактора; внешняя активация действий через окружение (D-Bus-экспорт пуст) | Accepted |
| [20. П1-батч C: Compiler Options — Directories/Programs и панель описания](20-p1-compiler-options-directories-programs.md) | Директории в `ProjectOptions`, пути тулчейна в три потребителя, help-тексты 25 опций в core | Accepted |
| [21. П1-батч D: Project Options — Files и Version](21-p1-project-options-files-version.md) | Юнит-флаги Compile/Link построчно + `apply_units`; редактор `VersionInfo` из виджетов | Accepted |
| [22. П1-батч E: мастер New Project — список шаблонов и переключатель языка](22-p1-new-project-wizard.md) | Список шаблонов с описаниями, радио C/C++ с синком, «Make default language» пишет `use_gpp`+`linker_cmd` | Accepted |
| [23. П1-батч F: нумерованные закладки 0–9 — слот в имени метки, цифра в gutter](23-p1-batch-f-numbered-bookmarks.md) | Слот-номер в имени буферной метки, stateless-рендерер цифры в левой колонке (-40), подменю Toggle/Goto 0–9 | Accepted |
| [24. Фолдинг блоков кода — платформенное отклонение: API фолдинга нет ни в GTK4, ни в GtkSourceView](24-folding-platform-deviation.md) | Премиса отчёта опровергнута (gtksourceview 5.22 / gtk4 без fold API); свой фолдинг ломал бы документ, отклонение зафиксировано | Accepted |
| [25. Маркер изменённой вкладки и Tip of the Day при старте](25-tab-modified-marker-and-tips.md) | «● » в заголовке вкладки по `buffer.changed`; совет дня по календарным дням с чекбоксом `tips_at_startup` | Accepted |
| [26. Кодировка и EOL документа: чекбокс UTF-8 обретает смысл, статус-поле живое](26-encoding-and-eol-status.md) | `doc_utf8`/`doc_eol` в редакторе, load/save перекодируют (UTF-8 ↔ Latin-1), поле статус-бара «UTF-8 · CRLF» живое | Accepted |
| [27. Контекстные меню: EditorPopup паритета, MessagePopup панелей, File Properties](27-context-menus-editorpopup-messagepopup.md) | EditorPopup 24 пункта на виде редактора, MessagePopup Copy All/Clear на панелях вывода, компактные CSS-строки меню | Accepted |
| [28. UnitPopup дерева проекта и диалоги New Function/Variable](28-unitpopup-and-stub-dialogs.md) | Правый клик по дереву: Open/Remove/Properties (юнит) и Add File (папка) через action-группу `unit`; File → New дополнен Function/Variable со вставкой стаба в курсор | Accepted |
| [29. Батч L: окно CPU, Attach to Process, PrintFrm с превью и каркас переводов](29-cpu-window-attach-printfrm-i18n.md) | Регистры/дизассемблер из потока событий GDB (`asm_insns`, без `--frame`), превью печати на cairo, `t(key)`-каталоги локалей | Accepted |
