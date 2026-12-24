# 21. П1-батч D: Project Options — вкладки Files и Version

- **Статус:** Accepted
- **Дата:** 2026-12-24

## Контекст

Отчёт сравнения UI (§6.2): оригинальный `ProjectOptionsFrm` имеет восемь
вкладок — General, **Files** (список юнитов с переключателями компиляции/
линковки каждого), Compiler, CompOpts, FilesDir, OutputDir, Makefile,
**Version** (редактор сведений о версии EXE). Клон имел четыре: General,
Compiler, Output, Makefile; `VersionInfo` уже хранился в `.dev`, но не
редактировался нигде, и юнит-флаги `compile`/`link` не показывались.

Ограничения:

1. `Pages::collect` возвращал только `ProjectOptions`, а флаги юнитов
   живут в `Project::units` — Apply-замыканию нужен второй путь записи.
2. `build_pages` знал только опции; строки Files требуют списка юнитов.
3. Числовые поля версии (major/minor/release/build, language/charset id)
   — u32; GTK4-спин не принимает u32 напрямую.

## Решение

- **Files:** страница с построчной таблицей `[имя юнита, ☑ Compile, ☑ Link]`
  (эллипсис имени, hexpand); пустой проект — подпись-заглушка.
  `Pages::apply_units(&mut [Unit])` сопоставляет строки с юнитами по
  `file_name` и пишет оба флага; Apply-замыкание вызывает его после
  `project.options = fresh`.
- **Version:** сетка `VersionInfoFrm` — четыре спина версии, Language/
  Character set id, девять строк (company … product version), два
  чекбокса (автоинкремент сборки, синхронизация версий). `collect_version`
  собирает `VersionInfo` из виджетов; `collect` больше не копирует его из
  `preserved`.
- **Порядок вкладок:** General, Files, Compiler, Output, Makefile, Version —
  Files сразу за General, Version последней, как в оригинале.
- **Dev-хук:** `DEVCP_TAB` читается и этим диалогом (ADR-19).

## Альтернативы

- *Один общий `collect` с юнитами* — отбросили: `ProjectOptions` и
  `Project::units` разные уровни; apply_units держит их разделение.
- *ListBox с модалкой правки юнита* — отбросили: флаги переключаются
  инлайн, модалка не нужна.
- *Рескрипты (private_resource/resource_includes) на Files* — отложили:
  Windows-only данные уже round-trip-ятся через preserved-копию.

## Последствия

- `+1` тест (`files_page_toggles_write_back_to_units`), существующий
  round-trip-тест покрывает Version-виджеты; гейты зелёные (241 тест).
- Сведения о версии теперь правятся из IDE и сохраняются в `.dev`
  (`[VersionInfo]`), как у оригинала.