# 16. Editor Options — диалог с применением и инкрементальный поиск

- **Status:** Accepted
- **Date:** 2026-12-06
- **Deciders:** @Githab-capibara
- **Related:** [12. Find/Replace](12-find-replace-bar.md), [15. To-Do](15-todo-list-core-parser-gtk-panel.md)

## Context

View → Editor Configuration… открывал диалог с пятью галочками, но OK
не применял ничего: галочки читали `EditorConfig` из состояния, никто не
записывал результат обратно. Dev-C++'s Editor Options — это 11 вкладок
настроек, каждая из которых меняет поведение редактора сразу.

Параллельно нашёлся баг правого поля: `apply_editor_config` передавал в
`set_show_right_margin` флаг `show_minimap`, поэтому колонка правого поля
из опций не появлялась никогда, а `right_margin_position` не
использовался вообще.

## Decision

**Диалог реально применяет.** ОК собирает `Config` из виджетов и отдаёт
его в `AppState::apply_editor_settings(&EditorConfig)`: поле состояния
перезаписывается, `Config::save()` пишет на диск (ошибка записи —
`eprintln`, но настройки уже применены — unavailable config не должен
отменять выбор пользователя), и `Editor::apply_editor_config` вызывается
для каждого открытого редактора, чтобы изменение было видно без
перезапуска.

**Состав диалога — только то, что читается.** Девять переключателей:
insert spaces, word wrap, whitespace, line numbers, auto save, right
margin, smart home/end, matching braces, trailing-whitespace trim, плюс
два spin'а: интервал автосохранения и столбец правого поля. Одиннадцать
вкладок оригинала показывать нечем — галочка, которую никто не читает,
хуже отсутствующей галочки.

**Правый маржин чинится всерьёз:** `set_show_right_margin(right_margin_visible)`
и `set_right_margin_position(right_margin_position)`. Слот `show_minimap`
в `EditorConfig` остаётся полем конфига, но редактор его больше не читает
как флаг маржина.

**Поиск по мере набора** (`find_entry.connect_changed`): каждый символ
сбрасывает `SearchContext` и вызывает `find_next`, пустая строка гасит
подсветку. Dev-C++'s Search → Incremental ведёт себя так же; кнопка Next
осталась для явного перехода.

## Consequences

- **Easier:** диалог Editor Options перестаёт быть декорацией — правка
  видна сразу и выживает перезапуск; инкрементальный поиск убирает лишнее
  нажатие Return при наборе.
- **Harder:** `install_menu` пересобирается при открытии проекта, а
  `AppState` теперь мутируется через `&mut self` — вызывающий обязан
  держать `borrow_mut()` рефселла, а не `borrow()`.
- **Migration:** `set_minimap` в `Editor` больше не привязан к правому
  маржину; флаг `show_minimap` в конфиге помечен как непрочитанный
  редактором.

## Alternatives considered

- **Option A:** 11 вкладок как в оригинале. Отвергнут: половина вкладок
  управляет поведением, которого в клоне нет; это фасад.
- **Option B:** применять только к активному редактору. Отвергнут:
  переключение вкладки показывало бы старый шрифт.