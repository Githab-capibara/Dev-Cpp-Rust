# Changelog

Формат [Keep a Changelog](https://keepachangelog.com/ru/1.1.0/), семвер.

## [Unreleased]

### Added
- **Окно CPU, Attach to Process, PrintFrm с превью и каркас переводов.**
  Отладка дополнена регистбами и дизассемблером: `DebugEvent::RegisterNames/
  RegisterValues/Disassembly` (`AsmLine`), `step_instruction`/
  `next_instruction`, починенный `-data-disassemble` (хвостовой аргумент —
  режим 0–5, список в `asm_insns`); окно `cpu.rs` (регистры + дизассемблер,
  кнопки Step Into/Over Instruction и Refresh) перезапрашивается на каждом
  останове; меню Debug — «CPU Window…» и «Attach to Process…» (диалог PID →
  `debugger.attach`); File → Print открывает превью-окно (лист A4 на cairo,
  навигация страницами, Print — общий `PrintOperation`); модуль `i18n`
  (`t(key)` + каталоги локалей, fallback на ключ). Dev-хук
  `DEVCP_OPEN_ACTION` принял список через запятую и `DEVCP_HOOK_STEP_MS`.
  +2 теста (живой gdb + парсер MI). ADR-29.
- **Нумерованные закладки 0–9: слоты, подменю Toggle/Goto и цифра в
  gutter'е.** Слот едет в имени буферной метки (`BOOKMARK_CATEGORY`),
  stateless-рендерер `bookmark_gutter` красит цифру в левой колонке
  (позиция -40, левее номеров строк); `toggle_bookmark_slot` переносит
  слот с вытеснением occupant'а, `toggle_bookmark` берёт первый свободный
  (одиннадцатая — отказ); Edit получает подменю «Toggle _Bookmark» /
  «Goto _Bookmark» 0–9, Ctrl+B/Ctrl+Shift+B и тулбар остаются
  безномера́ными; `DEVCP_OPEN_ACTION=<action>::<n>` передаёт i32-параметр.
  +5 тестов (15 в `bookmarks`). ADR-23.
- **Маркер изменённой вкладки и Tip of the Day при старте.** Заголовок
  вкладки получает префикс «● » при отличии буфера от сохранённого текста
  (обновление по `buffer.changed` после внутреннего обработчика редактора;
  снятие — в save / Save As / Save All). Совет дня ротация по календарным
  дням, показывается при старте при включённом чекбоксе «Show tips at
  startup» (новый флаг `Config::tips_at_startup`, по умолчанию true);
  закрытие диалога пишет флаг в конфиг. ADR-25.
- **Кодировка и EOL документа.** Чекбокс «Use UTF-8 Encoding» обрёл смысл:
  `load`/`save` перекодируют файл (UTF-8 ↔ Latin-1-эмуляция ANSI,
  unmappable → `?`), документ помнит `doc_utf8` и `doc_eol` (`LF`/`CRLF` по
  байтам), а живое поле статус-бара показывает «UTF-8 · CRLF»-стиль
  (`Ui::enc_field`, обновляется с Sel/Lines/Length). +4 теста
  (`tests/encoding.rs`). ADR-26.
- **Контекстные меню паритета.** EditorPopup расширен до 24 пунктов +
  подменю (Undo/Redo, буферный набор, Go to Line/Function, Complete,
  закладки 0–9, breakpoint, To-Do, сборка, Insert Snippet, Close /
  Close All Except This / Open Containing Folder / File Properties…);
  жест переехал с окна на вид редактора, якорь клампится по высоте вида.
  MessagePopup (Copy All/Clear) — на Compiler Output, Compile Log и
  Console. Новые экшены `close-all-except-this`, `open-containing-folder`,
  `file-properties` (диалог: путь, размер, дата через `date -d`,
  кодировка/EOL, строки). Строки popover-меню компактизированы CSS-ом
  (~21 px, паритет с VCL и вписывание в вид). Dev-хук
  `DEVCP_CONTEXT_MENU=1|panel`. ADR-27.
- **UnitPopup дерева и диалоги New Function/Variable.** Правый клик по
  дереву проекта: для юнита «Open» / «Remove from Project» /
  «File Properties…», для папки — «Add File to Project…»; колбэки живут в
  action-группе `unit` (у `gio::MenuItem` колбэков нет). Свойства файла
  разложены на ФС-строки, декод кодировки/EOL с диска и виджет диалога;
  удаление юнита вынесено в `remove_project_unit`. File → New получил
  «Function…» и «Variable…»: диалог имени/типа вставляет стаб в курсор
  (Enter в полях подтверждает). Dev-хуки `DEVCP_CONTEXT_MENU=tree` и
  `=tree-act=remove|props`. ADR-28.
- **Мастер New Project: список шаблонов и переключатель языка.** Список
  `ListBox` с именами и описаниями шаблонов, радио C++/C project с
  синхронизацией с шаблоном, чекбокс «Make default language» (пишет
  `use_gpp`+`linker_cmd` в `.dev`), кнопка Help. ADR-22.
- **Project Options: вкладки Files и Version.** Files — построчная таблица
  юнитов с переключателями Compile/Link (`apply_units` пишет флаги в
  `Project::units`); Version — редактор `VersionInfo` (четыре спина версии,
  Language/Charset id, девять строк, два чекбокса) вместо копирования из
  preserved. ADR-21.
- **Compiler Options: вкладки Directories и Programs + панель описания.**
  Директории include/library/resource правятся построчно и склеиваются в
  `ProjectOptions::includes/libs/resource_includes`; Programs (C/C++/
  Linker/Debugger/Make/Profiler) пишет проектные команды, `Config::build`
  и `AppState::toolchain` одновременно; клик по строке опции ставит её
  help-текст (`OptionDef::description`, +1 тест ядра). ADR-20.
- **Dev-хуки `DEVCP_OPEN_ACTION`/`DEVCP_TAB` для живой верификации.**
  D-Bus-экспорт `org.gtk.Actions` у GTK 4.24.2 пуст (проверено
  минимальным python-gi приложением), а `Notebook` не имеет привязки
  Ctrl+PageUp/Down: переменная окружения активирует `win.<name>` через
  400 мс после `present()`, вторая переключает вкладку диалога до показа
  (ADR-19).
- **Tools → Editor Options: шесть вкладок оригинала.** Диалог переехал из
  View и перестроен по `TEditorOptFrm`: General (12 переключателей + tab/
  indent/margin), Fonts (family/size + живое превью), Colors (11 элементов
  палитры с `ColorDialogButton`, живое превью кода и запись
  `devcpp-custom.xml` в каталог схем + `force_rescan`), Snippets
  (Inserts: Add/Edit/Remove + редактор; read-only Default Insert),
  Completion (авто-поповер, триггеры `.`/`->`, min chars, symbol index,
  регистр) и Autosave (интервал + бэкапы). ADR-18.
- **Edit → Insert Snippet ▸.** Пункты меню строятся из
  `config.editor.snippets` позиционными действиями
  `win.insert-snippet.<n>`; вставка идёт через `insert_at_cursor`.
  В ядре — `devcpp_core::snippets` (восемь дефолтных блоков) и
  `devcpp_core::scheme` (разбор/перезапись цветов схемы, +11 тестов).
- **File → New ▸: подменю оригинала.** Source File / Project… / Template ▸ /
  Class…. Подменю Template перечисляет все десять шаблонов и создаёт проект
  через тот же хвост `adopt_project`, что и мастер; Class… генерирует пару
  `Name.h`/`Name.cpp` (guard по имени, конструктор/деструктор), регистрирует
  оба юнита в открытом проекте и открывает их во вкладках.
- **File: Save Project As…, Close Project, Printer Setup…, Clear History.**
  Save Project As переписывает `.dev` на новом пути с новым именем проекта;
  Close Project обнуляет модель и дерево, редакторы остаются; Printer Setup
  запускает диалог печати (GTK4 не имеет отдельной формы свойств принтера —
  ADR-17). Пункт Reopen переименован в Clear History по оригиналу.
- **File → Import/Export.** Экспорт выделения в HTML/RTF/Tex (без выделения —
  весь файл) и проект в HTML одной страницей; форматирование — чистые функции
  `devcpp_core::export` с пятью тестами. Пункты импорта MSVC и Code::Blocks
  существуют и сообщают, что конвертация Planned для следующего этапа (ADR-17).
- **Edit → Use UTF-8 Encoding.** Stateful-тоггл `win.toggle-utf8` поверх
  нового поля `EditorConfig.utf8`: переключение, персист и повторное
  применение ко всем редакторам одним циклом с word-wrap/whitespace.
- **Тулбар из восьми панелей с селектором компилятора.** `build_toolbar`
  разбит на панели Main / Compile and Run / Project / Edit / Search /
  Specials / Compilers / Classes с вертикальными сепараторами — структура
  `main.dfm` оригинала. Комбобокс Compilers перечисляет найденные в PATH
  наборы (g++/clang++), переключение пишет выбор в `config.build` и
  сохраняется. Кнопка Classes фокусирует страницу Classes бокового
  notebooks (`win.show-classes`). View → Toolbars: чекбокс на каждую панель
  (состояние зеркалится виджеты, переживает пересборку меню Reopen).
- **Статус-бар из восьми полей и `pbCompilation`.** К `Ready` добавлены
  `Sel: N`, `Lines: N`, `Length: N`, кодировка `UTF-8`; поле caret
  обновляет все счётчики на каждое движение каретки (`unsigned_abs`
  выделения). Прогресс-бар компиляции пульсирует (indeterminate) пока
  идёт build-задача и гаснет по `Finished`.
- **Нижние вкладки переименованы и пересобраны по порядку оригинала:**
  Compiler, Resources, Compile log, Debug, Find results, Console.
- **Тёмная тема Dev-C++ 6.3 (VCL dark).** `devcpp-gtk/src/theme.rs`
  встраивает `data/devcpp-dark.css` (chrome, панели, редактор, скроллбары,
  статус-бар) и `data/schemes/devcpp-dark.xml` — схему синтаксиса
  GtkSourceView; схема материализуется в `~/.config/devcpp/schemes/`
  (переписывается только при изменении), CSS применяется к окну с
  приоритетом USER, потому что GtkSourceView навешивает CSS схемы поверх
  APPLICATION. Тёмная тема — дефолт: пустой `theme` в конфиге теперь
  означает dark, явное имя схемы в Editor Options перекрывает её.
- **Tools → Environment Options… (`EnviroFrm`).** Диалог с тремя вкладками:
  General (язык интерфейса — новое поле `Config.language`, стиль Dark/Light,
  пауза после возврата консольных программ, восстановление размера окна,
  параллельные задачи), Directories (семь путей инструментов: C/C++
  компиляторы, линкер, отладчик, make, форматтер, профайлер) и Files
  (таблица «расширение → роль»). OK пишет весь набор через `Config::save()`
  и переприменяет тему без перезапуска; `theme::apply` стал обратимым —
  светлый вариант снимает тёмный провайдер с display и окна, обратный
  переключению в меню и кнопке Change Theme на welcome-странице.
  Регресс-тест: `theme::tests::apply_is_reversible`.
- **Иконки тулбара по смыслу.** Run и Compile and run —
  `media-playback-start-symbolic`, Stop — `media-playback-stop-symbolic`:
  вместо шестерён и страницы треугольник «пуск» и квадрат «стоп».
- **Escape закрывает любой диалог.** `panels::esc_close` вешает
  `EventControllerKey` на окно диалога и вызывает `close()`; подключён во
  все 18 мест создания модальных окон (мастер New Project, Compiler
  Options, Project Options, Editor Options, Find in Files, Go to
  line/function, Watch, Evaluate, Program parameters, Configure Tools,
  Tool, Formatting options, Window list, About, Tip, message-диалоги).
  GTK4 не биндит Escape сам, поэтому без него диалоги висели до кнопки.
- **To-Do list: маркеры по всему проекту, клик ведёт на строку.** Новый
  `devcpp_core::todo::scan(&Path, &str)` — чистый парсер `TODO`/`FIXME`/
  `XXX`, регистронезависимый, требующий границы слова с обеих сторон
  (`TOTAL_TODO` и `UNFIXME` не считается), с резом разделителей
  `:`/`-`/`(` и терминатора `*/`, один маркер на строку. Панель
  `panels::TodoPanel` — четыре видимые колонки (marker/file/line/text) плюс
  скрытые путь и номер строки, по которым клик открывает файл и ставит
  каретку. Список пересобирается при открытии/создании проекта и по
  View → Refresh To-Do List. Тесты: `tests/todo_panel.rs` (7) и
  `devcpp-core --lib todo` (8).
- **View → Refresh To-Do List:** действие `win.refresh-todo` + пункт меню,
  потому что файлового watcher'а в клоне нет, а молча устаревший список
  обманывает сильнее пустого.
- **Диалог Editor Options применяет настройки.** OK собирает `Config`,
  пишет его через `Config::save()` и вызывает
  `AppState::apply_editor_settings`, который перезапускает
  `Editor::apply_editor_config` для каждого открытого редактора. Диалог
  наконец-то не декорация: правки видны сразу и выживают перезапуск.
- **Editor Options — 9 рабочих переключателей:** insert spaces, word wrap,
  whitespace, line numbers, auto save, right margin, smart home/end,
  matching braces, trailing-whitespace trim, плюс spin'ы интервала
  автосохранения и столбца правого поля.
- **Welcome-страница при запуске.** Новый
  `devcpp-gtk/src/welcome.rs` — страница с логотипом, списком последних
  проектов и кнопкой Change Theme (цикл dark/light), которая показывается
  вместо вкладки редактора при старте и снимается при открытии/создании
  файла или проекта (`welcome::dismiss` в `open_file`/`open_new_editor`).
- **Тулбар дочтилен до Table 2 отчёта.** Действия `stop-build`
  (`BuildJob::cancel`), `profile` (gprof → панель вывода +
  `Ui.profile_output`), `profiling-info` (сводка); кнопка Insert — popover
  с `insert-date`/`insert-comment-header`; группы пересобраны: Main
  (New…Print), Compile and Run (+Stop/Profile/Profiling Info), Project
  (+New Unit/Remove/Options), Edit (только Undo/Redo), Search (+Find
  Next), Specials, Compilers, Classes. Парсер проекта пишет в статус-бар
  `Done parsing in N seconds` (`parse_project_status`).
- **Тёмная тема наконец рисуется.** CSS-провайдер добавляется ещё и к display
  (`style_context_add_provider_for_display`): окно-скоупный провайдер
  терялся на первом layout, и chrome оставался на системной теме.
  Display-скоуп заодно красит диалоги.

### Changed
- **Фолдинг зафиксирован как платформенное отклонение.** Премиса отчёта
  «в GtkSourceView фолдинг есть» опровергнута: gtksourceview 5.22 и GTK4
  не имеют ни fold API, ни скрытия строк у `GtkTextView`; свой фолдинг
  возможен лишь удалением/возвратом текста (ломает флаг изменённого
  файла и undo). Пункты Collapse All/Uncollapse All не добавлены как
  мёртвые; отклонение описано в README и ADR-24.

### Fixed
- **Welcome-страница сдвигала индексы всех действий редактора.** `dismiss`
  лишь скрывала страницу, поэтому ноутбук держал `[welcome(0), editor(1)]`
  при одном редакторе в `AppState::editors`: `current_editor` и close-tab
  смотрели не в тот индекс, и все editor-действия (включая Insert Snippet)
  молча не срабатывали при запуске с файлом. Теперь `dismiss` удаляет
  страницу из ноутбука целиком, а `show` возвращает её на место
  (ADR-19).
- **Старый `config.toml` терял сниппеты.** Контейнерный `#[serde(default)]`
  дополнял отсутствующий ключ пустым `Vec`, и Edit → Insert Snippet
  оставался без строк. Поле получает полевой default
  `default_snippets()`; тест миграции проверяет восемь блоков.
- **Вкладка Colors вкладывала список в щель.** `color_scroll` добавлялся в
  страницу дважды и без propagate/min-width, поэтому схлопывался в
  полоску слева от превью. Теперь один родитель (`colors_column`),
  propagate natural width/height и min-content 260: список из 11 элементов
  со свотчами и Reset стоят слева, превью справа.
- **Правый маржин не появлялся никогда:** `apply_editor_config` подавал
  `set_show_right_margin(cfg.show_minimap)` вместо `right_margin_visible`,
  а `right_margin_position` не использовался. Теперь читаются оба поля.
- **Toggle Comment снимал маркер со смешанного выделения.** Проверялась
  только первая строка, поэтому блок из закомментированных и обычных
  строк оставлял половину строк без `//`. Toggle теперь построчный.
- **AppState::apply_editor_settings** — новый метод (ADR-16).
- **Тулбар выталкивал минимальную ширину окна ~1300px** (восемь панелей в
  ряд): на узком окне (Hyprland тайлит ~940) GTK верстал против этого
  минимума, срезал правый край, а центрированные виджеты (welcome-страница)
  съезжали. Тулбар обёрнут в `ScrolledWindow` с политикой Automatic —
  провайдер Never не годится: он всё равно транслирует минимальную ширину
  ребёнка. Automatic даёт минимум ~0 и на узком окне прокручивает тулбар,
  как overflow оригинальной TToolBar.
- **`Done parsing in N seconds` перезаписывался счётчиком To-Do.**
  `refresh_todo` ставила статус при каждом обновлении списка, в том числе
  при открытии проекта. Статус вынесен в `todo_status` (только действие
  View → Refresh To-Do List), а `refresh_todo` теперь только пересобирает
  список — при открытии проекта сообщение парсера остаётся последним.

### Added
- **Статусбар: `Line: X Col: Y` + итог сборки.** Новое поле `cursor_field`
  в правой части строки состояния (как в Dev-C++), обновляется через
  `Editor::on_cursor_moved` — подписку на `notify::cursor-position`, так что
  стрелки, клики и `goto_line`/`goto_column` всё равно двигают показания.
  Колонка считается в символах, а не в байтах UTF-8.
- **Итог сборки в логе и статусбаре:** `OutputPanel::counts`/`summary`
  считают ошибки и предупреждения раздельно («1 error(s), 1 warning(s)»),
  заметки и info в счёт не идут, `clear` сбрасывает. Без этого провалившаяся
  сборка без ошибок компилятора читалась как успешная при закрытой панели.
- Тесты: `tests/build_tally.rs` (6) — tally error/warning, notes=0,
  чистый сбор без summary, `clear` сбрасывает, click-target выживает;
  `tests/find_files.rs` (4) — `goto_column` по hit, кламп столбца,
  результаты из файлов проекта, тумблеры case/whole-word.
  Итого 201 тест.
- **Диалог Compiler Options достиг паритета с оригиналом:** 25 опций
  `OptionDef` из `Source/devCFG.pas` (C/C++/Linker, checkbox и dropdown),
  применённые `settings` пишутся в `CompilerSettings=` на `.dev` при Apply.
  `-std=` дополнен C11/C17/C++14/C++17/C++20 в формате `Label=Flag`
  (индексы 1–4 не двигались — иначе сохранённый проект прочитался бы шибко).
  Dev-C++'s `CompilerSettings` зависимость: `Step::matches` стал `pub`.
  Новый модуль `crates/devcpp-gtk/src/compiler_options_dialog.rs`.
  8 тестов в `tests/compiler_options.rs` — кодировки checkbox (0/1),
  dropdown (индекс с 0 = «не выбрано»), разделение по шагам и
  «linker-only не течёт в CFLAGS».
- **Project → Add/Remove File и Project Options…** (`win.new-unit`,
  `win.add-file`, `win.remove-file`, `win.project-options`): путь юнита
  хранится относительно каталога проекта, как в `.dev`; панель проекта
  перерисовывается, ошибки записи показываются через `show_error`.
- **Search → Goto function и Find in files:** проектный индекс
  `SymbolIndex` фильтруется в `ListBox` (по имени и сигнатуре), переход —
  `open_file` + `goto_line`. «Find in files» читает все юниты проекта через
  `devcpp_core::search::find_all` (case, whole word), результат несёт
  `path:line:column` в имени строки, клик прыгает на `Editor::goto_column`.
  `goto_column` зажимает столбец до конца строки, иначе чужой столбец
  увёл бы каретку на следующую строку.
- **Ускорения: `F3` / `Shift+F3` (Find Next/Previous) и
  `Ctrl+Shift+F` / `Ctrl+G`** — «Search again» Dev-C++ без диалога.
- **Парсер Find переехал в ядро** (`devcpp-core/src/search.rs`): `index_of`
  и `find_all` — case/whole-word, столбцы в символах (UTF-8), оверлап without
  double-report. 10 модульных тестов + 4 интеграционных (`tests/find_files.rs`).
- **Шаблоны проекта расширены до паритета с Dev-C++:** Hello World, Hello World Input, OpenMP Sample, Threaded Sample (std::thread + std::mutex), File Editor. Каждый C++-шаблон компилируется системным g++ в интеграционном тесте, так что битый шаблон ломает сборку, а не пользователя.
- **Меню закрыто до паритета с Dev-C++:** разделы File (Save All, Close, Close All, Reopen с Clear List), Edit (Delete, Select Line, Duplicate/Delete/Move Line, Comment/Uncomment/Toggle Comment, Indent/Unindent, Insert Date), Search (Find/Replace/Find Next/Find Previous/Go to Line) и View (Word Wrap, Whitespace, Project Manager, Output & Debug, Status Bar, Editor Configuration). Новый раздел Execute -> Parameters правит `options.cmd_line_args`, который и так уходит в аргументы запуска.
- **View-переключатели — настоящие stateful-действия:** пункт несёт булево состояние, пишется в `config.editor` и применяется ко всем открытым редакторам, а не только к тому, что сейчас активен.
- **Edit-операции над строками — один движок:** comment/uncomment/indent/unindent идут через общий `rewrite_selected_lines`, который перечитывает все затронутые строки со `\n` и переписывает их одной вставкой; выделение, доехавшее до начала следующей строки, её не трогает. 8 интеграционных тестов — дуплейт, удаление, move up/down, comment<->uncomment round-trip, toggle, indent<->unindent round-trip, undo.
- **Меню Execute закрыто до паритета:** Build → Rebuild All (`F12`,
  как в Dev-C++), Build → Clean и Build → Syntax Check, плюс те же
  три пункта в контекстном меню редактора. Ядро получило режимы
  `RunMode::{Rebuild, Clean, SyntaxCheck}`: `make clean all`,
  `make clean` и прямая компиляция первого юнита с `-fsyntax-only`.
  CLI повторяет меню: `devcpp build --rebuild`,
  `devcpp build --clean` и `devcpp check`. Многоцелевые режимы идут
  без `-j`, иначе `make clean all` гонится сам с собой.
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
- `make -j N clean all` в одном процессе строит цели в неопределённом
  порядке: Rebuild All мог решить, что всё актуально, пока clean ещё не
  удалил артефакты. Многоцелевые режимы теперь идут без `-j`.

### Changed
- `devcpp build --clean` теперь означает «только очистить» (Clean в
  оригинале), а не «собрать с нуля»; прежнее поведение — `--rebuild`.
- Статус завершения джоба для Clean/Syntax Check говорит
  «Build succeeded/failed», панель пока не различает вид джоба.

### Documents
- `docs/adr/14-execute-menu-rebuild-clean-syntax-check.md` — решение,
  последствия, альтернативы, результаты проверок.
- Обновлены `README.md` (шорткаты, счётчик тестов 111, таблицы компонентов
  и крейтов), `docs/adr/README.md` (индекс 01–14),
  `crates/devcpp-core/README.md` (модуль `format`),
  `crates/devcpp-gtk/README.md` (lib-таргет, пробы, состав модулей),
  `crates/devcpp-cli/README.md` (флаги `build`, команда `check`).

[Unreleased]: https://github.com/Githab-capibara/Dev-Cpp/compare