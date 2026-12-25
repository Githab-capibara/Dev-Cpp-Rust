# 28. UnitPopup дерева проекта и диалоги New Function/Variable

- **Статус:** Accepted
- **Дата:** 2026-12-25

## Контекст

Отчёт сравнения UI (P2, строки 253–254): «UnitPopup для дерева проекта» и
«диалоги New Class/Function/Var» в связке со сниппетами. В клоне дерево
проекта реагировало только на двойной клик (открыть юнит); File → New имел
только «Class…»; File Properties умел показывать лишь свойства активного
редактора.

Ограничения платформы и окружения:

1. `gio::MenuItem` в GTK4 — элемент модели, не виджет: колбэков у него нет
   (попытка `connect_activate` не компилируется). Пер-юнитные замыкания
   (путь юнита) должны жить в action-группе, как `win.*` у главного меню.
2. `TreeView::path_at_pos` возвращает
   `Option<(Option<TreePath>, Option<TreeViewColumn>, i32, i32)>` — кортеж.
3. В gtk4-rs 0.11.5 нет `Window::set_default` (имя уходит в
   `ApplicationExt::set_default`), а ручно всплывающий Popover не получает
   фокус: клавиатурная навигация по нему не работает в этом окружении
   (проверено wtype'ом), поэтому живая проверка экшена требует
   программной активации.
4. Эмуляции мыши нет (wtype — только клавиатура) — как и в батчах F/J.

## Решение

- **UnitPopup.** `install_project_popup` вешает SecondaryButton-жест на вид
  дерева; `project_popup` резолвит строку в путь (та же логика, что у
  `row_activated`: относительное имя к каталогу проекта) и показывает
  PopoverMenu:
  - файл юнита: «Open», «Remove from Project», «File Properties…»;
  - папка/корень: «Add File to Project…».
  Колбэки — одноразовая `gio::SimpleActionGroup` с именем `unit`,
  вставленная в вид дерева перед popup'ом; пункты меню ссылаются на
  `unit.open`/`unit.remove`/`unit.props`/`unit.add`.
- **Рефакторинг свойств.** `show_file_properties` разложено на
  `properties_rows` (ФС-строки: имя, путь, размер, дата через `date -d`),
  `disk_doc_rows` (кодировка/EOL/строки, декодированные с диска) и
  `show_properties_dialog` (виджет диалога). Диалог из дерева
  (`show_file_properties_at`) работает для закрытых файлов; диалог из
  редактора сохраняет живые `doc_utf8`/`doc_eol`.
- **Рефакторинг удаления.** `remove_project_unit(ui, state, path)` —
  общий для экшена `remove-file` (активный редактор) и UnitPopup (путь из
  строки дерева): retain по `relative_to`, перерисовка дерева, сохранение
  `.dev`.
- **New Function/Variable.** `stub_dialog` — общий каркас (имя + тип,
  Cancel/Create, Enter в полях через `connect_activate`, логика создания в
  `Rc`-замыкании); `new_function_dialog` вставляет
  `<ret> <name>(void)\n{\n}\n`, `new_variable_dialog` — `<type> <name>;\n`
  в курсор активного редактора; пункты File → New → «Function…» /
  «Variable…» и экшены `win.new-function`/`win.new-var`.
- **Dev-хуки.** `DEVCP_CONTEXT_MENU=tree` показывает UnitPopup над первым
  юнитом (спуск до самого глубокого первого потомка стора),
  `=tree-act=remove|props` дополнительно программно активирует экшен —
  единственный способ проверить wiring без мыши и без фокуса popover'а.

## Последствия

- Правый клик по дереву даёт полный набор Dev-C++'ского UnitPopup; удаление
  юнита из дерева обновляет `.dev`-файл на диске.
- File Properties доступен для любого файла проекта, а не только открытого.
- File → New дополнен Function/Variable; вставка идёт в курсор, undo
  учитывается (`insert_at_cursor` делает snapshot).
- Клавиатурная навигация по ручному PopoverMenu не работает в этом
  окружении (нет фокуса у popover'а); меню по-прежнему открывается и
  закрывается, активация — мышью в реальном использовании. Отклонение
  задокументировано.
- Демонстрационный формат `.dev`: секции `[UnitN]` с `FileName`, как у
  Dev-C++; старый самопальный `Units=` в демо-файле не парсился.