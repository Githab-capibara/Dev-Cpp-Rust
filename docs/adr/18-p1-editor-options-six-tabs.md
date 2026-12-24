# 18. П1-батч B: Editor Options — шесть вкладок, сниппеты и живая палитра цветов

- **Статус:** Accepted
- **Дата:** 2026-12-24

## Контекст

Отчёт сравнения UI (§6.1, §11.2) фиксирует: оригинальный `EditorOptFrm`
имеет шесть вкладок (General, Fonts, Colors, Snippets, Completion, Autosave)
и открывается из **Tools**, а не из View; вкладка Colors редактирует палитру
синтаксиса поэлементно с живым превью. Клон на момент батча имел один
плоский диалог «Editor options» в View без Fonts/Colors/Snippets/Completion.

Три ограничения среды:

1. `gtk4-rs` 0.11.5 не отдаёт публичных геттеров `rgba()` у `ColorButton`
   (есть только у `ColorDialogButton`) — значения цветов нужно вести
   параллельно виджетам.
2. Кастомная палитра должна жить в GtkSourceView: единственный способ
   перекрасить буфер — файл style scheme; переписывать весь bundled-файл
   целиком дороже, чем править атрибуты цветов.
3. GtkSourceView 5 не имеет API сниппетов — список живёт в конфиге, а вставка
   идёт через `insert_at_cursor`.

## Решение

- **Core:** `devcpp_core::snippets` (`Snippet{name,code}`, `default_snippets()`
  из восьми блоков оригинала) и `devcpp_core::scheme`
  (`SYNTAX_ELEMENTS` — 11 строк палитры в порядке Dev-C++,
  `parse_style_colors`, `scheme_with_overrides` — построчная правка
  `foreground`/`color` bundled-схемы). `EditorConfig` получает поля
  completion (enabled/trigger dot/arrow/min chars/symbol index/case
  sensitive), `snippets` и `style_colors`.
- **Colors:** значения копятся в `Rc<RefCell<Vec<String>>>` по индексу
  `SYNTAX_ELEMENTS`; `ColorDialogButton::rgba()` читается в
  `rgba-notify`. Превью — `sourceview::View` с cpp и образцом; при каждом
  изменении пишется `~/.config/devcpp/schemes/devcpp-custom.xml` и
  `StyleSchemeManager::force_rescan()`. Кнопка «Reset to defaults»
  восстанавливает bundled-цвета. При OK: если палитра отличается от
  bundled — `style_scheme = "devcpp-custom"`, иначе пустая строка
  (дефолт `devcpp-dark`, как в `apply_editor_config`).
- **Snippets:** под-ноутбук «Inserts» (ListBox + Add/Edit/Remove + модальный
  редактор имени/кода) и read-only «Default Insert». Индекс выбранной строки
  — через pointer-equality `WeakRef` (у `ListBoxRow` нет `index()`).
  Меню **Edit → Insert Snippet ▸** строится из `config.editor.snippets`
  позиционными действиями `win.insert-snippet.<n>`; при повторном
  `install_menu` устаревшие действия удаляются.
- **Completion:** `CompletionPrefs` в редакторе обновляется из конфига;
  авто-поповер срабатывает только при включённом тригтере (`.`/`->`),
  `min_chars` отсекает короткие префиксы, `case_sensitive` дофильтровывает
  кандидатов (движок дополнения регистронезависим). `Ctrl+Space` остаётся
  ручным и настроек не нарушает.
- **Меню:** «Editor Configuration…» убран из View; «Editor Options…»
  добавлен в Tools после Environment Options (строка 113 отчёта).

## Альтернативы

- *Править bundled-схему на месте* — отбросили: ломает `register_dark_scheme`
  (сверка с `DARK_SCHEME`) и не позволяет сбросить палитру.
- *FontButton для Fonts* — отбросили: геттера `font()` в gtk4-rs нет,
  а Entry+Spin+живое превью покрывают поведение оригинала.
- *Сниппеты в Gio Menu из `gio::Menu`-шаблона* — отбросили: список
  конфигурируемый, нужен rebuild; позиционные действия — уже принятый
  паттерн (Reopen, Template).

## Последствия

- `+11` тестов ядра (snippets/scheme), гейты зелёные.
- Кастомный файл схемы остаётся на диске и после Cancel — безвредно:
  конфиг без отличий продолжает ссылаться на `devcpp-dark`.
- Позиционные действия сниппетов ограничены 64 слотами на очистку;
  больше сниппетов Dev-C++ на практике не держит.
- Живая проверка вкладок шла через dev-хуки `DEVCP_OPEN_ACTION`/`DEVCP_TAB`
  (ADR-19); попутно вскрыли сдвиг индексов из-за скрытой welcome-страницы.