# 27. Контекстные меню: EditorPopup паритета, MessagePopup панелей, File Properties

- **Статус:** Accepted
- **Дата:** 2026-12-25

## Контекст

Отчёт сравнения UI (P2, строка 253): «Контекстные меню: EditorPopup до 22+
пунктов (Goto Declaration/Definition, Close All Except This, Open Containing
Folder, Insert, Bookmarks, Add To-Do, Properties), UnitPopup для дерева
проекта, MessagePopup (Copy All/Clear) для панелей вывода». В клоне уже был
EditorPopup из 8 пунктов (сборка + breakpoints + completion), привязанный к
окну целиком; MessagePopup и File Properties отсутствовали.

Ограничения:

1. Окно--level жест SecondaryButton перехватывал правый клик и на панелях
   вывода: два popover-меню накладывались бы друг на друга.
2. GTK 4.24 в этой системе не знает свойства `GtkPopover:max-height`
   (паньет `set_property`), а PopoverMenu не скроллит содержимое: меню на
   24 строки при стандартной высоте строк 28 px (~976 px) не влезало в вид
   редактора (~910 px) и обрезалось снизу.
3. Эмуляции мыши в окружении нет (wtype — только клавиатура), поэтому
   живая проверка по скриншоту требует dev-хука, как `DEVCP_OPEN_ACTION`.

## Решение

- **Жест — на виде редактора.** `install_editor_context_menu` вешает
  SecondaryButton-жест на `editor.view` при создании вкладки (`open_file`,
  `open_new_editor`); оконный жест убран, панелям остаётся MessagePopup.
  PopoverMenu получает родителя-вид, координаты клика остаются локальными.
- **EditorPopup паритета (24 пункта + 2 подменю):** Undo/Redo; Cut/Copy/
  Paste/Delete/Select All; Go to Line/Function, Complete Code; Toggle
  Bookmark + подменю Goto Bookmark 0–9, Toggle Breakpoint; Add To-Do;
  Compile/Compile and Run/Rebuild All/Clean/Syntax Check; Insert Snippet
  (существующий `append_snippet_menu`); Close, Close All Except This, Open
  Containing Folder, File Properties…
- **Три новых экшена:** `close-all-except-this` (закрывает вкладки с конца,
  пропуская текущую, с подтверждениями как `close_tab`),
  `open-containing-folder` (`xdg-open` на parent пути),
  `file-properties` (модальное окно: имя, путь, размер, время модификации
  через `date -d @secs` — тот же приём, что `insert_date`, кодировка/EOL,
  число строк).
- **MessagePopup:** `install_message_popup` на Compiler Output, Compile Log
  и Console: правый клик → popover с Copy All (select_range +
  copy_clipboard) и Clear; жест claim-ится, чтобы не смешиваться с остальным.
- **Кламп якоря:** высота меню (~560 px после компактных строк)
  сравнивается с высотой вида; якорь съезжает вверх, чтобы меню не
  обрезалось (`MENU_HEIGHT` в `show_context_menu`).
- **Компактные строки меню (CSS):** `popover modelbutton/menuitem` с
  `min-height: 0; padding: 2px` и уменьшенные маргины `separator` — строки
  ~21 px, как в VCL-меню (паритет и вписывание в вид).
- **Dev-хук:** `DEVCP_CONTEXT_MENU=1` показывает EditorPopup первой
  вкладки, `=panel` — MessagePopup панели вывода; Tips при этом не
  показывается (не stacking). Хук-компаньон `DEVCP_OPEN_ACTION`.

## Последствия

- Правый клик в редакторе даёт полный Dev-C++-подобный набор; правый клик на
  панелях вывода — Copy All/Clear вместо наложения двух меню.
- Строки всех popover-меню (включая меню File/Edit) становятся компактнее —
  ближе к VCL-плотности; светлая тема без своего CSS остаётся на дефолте.
- На видах ниже ~576 px меню всё равно обрежется снизу: скролла у
  PopoverMenu нет, а `max-height` в этой GTK отсутствует; задокументированное
  отклонение.
- UnitPopup дерева проекта (P2-строка 253) остаётся открытым пунктом.