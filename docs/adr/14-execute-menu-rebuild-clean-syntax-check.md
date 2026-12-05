# 14. Меню Execute: Rebuild All, Clean и Syntax Check через `RunMode`

- **Status:** Accepted
- **Date:** 2026-12-05
- **Deciders:** @Githab-capibara
- **Related:** [04. Makefile-пайплайн](04-makefile-pipeline.md),
  [08. Compile & Run в том же джобе](08-build-and-run-streaming.md),
  [аудит паритета UI](../design/02-ui-parity-audit.md)

## Context

Аудит паритета (docs/design/02) зафиксировал: меню Execute оригинала
(`Source/MainFrm.pas`) содержит Compile, Run, Compile&Run, **Rebuild all**,
**Syntax check**, Exec params, Makefile, **Clean**; клон имел только
Compile, Compile and Run и Debug. Разработка на C/C++ без «пересобрать
всё» и без проверки синтаксиса одного файла неполноценна — после правки
заголовка нужен Rebuild All, а быстрая проверка файла без линковки
экономит минуты на большом проекте.

При этом в ядре уже была нужная механика: `RunMode` описывает, что
делать после успешной сборки, а `makefile::write` генерирует цель
`clean`. Оставалось провести режимы до make и добавить UI/CLI.

## Decision

**Три новых режима `RunMode` в `devcpp-core::build`:** `Rebuild`
(`make clean all`), `Clean` (только `make clean`) и `SyntaxCheck`
(компиляция одного юнита напрямую, мимо make). Чистая функция
`make_targets(mode) -> &'static [&'static str]` отображает режим на
цели make — это единственное место, которое знает, какие цели просит
режим, и она покрыта юнит-тестами. `SyntaxCheck` не просит целей
вовсе: он зовёт компилятор проекта с `-fsyntax-only -Wall` по первому
юниту (как Dev-C++ проверяет видимый файл), стримит диагностики в тот
же канал `BuildMessage` и возвращает `Finished(ok)` — проект без
юнитов или несобравшийся файл даёт ошибку джоба, а не фальшивый
успех.

**Rebuild не гонится с самим собой.** `make -j N clean all` в одном
процессе строит цели в неопределённом порядке, и `all` может решить,
что всё актуально, пока `clean` ещё не удалил артефакты. Многоцелевые
режимы поэтому запускаются без `-j` — ровно как `make -f … clean all`
в оригинале (`TCompiler.RebuildAll`). Одноцелевые сборки сохраняют
параллелизм.

**GUI и CLI — один пайплайн.** `start_build(ui, state, mode, status)`
собирает общую форму Compile/Run/Rebuild/Clean/Syntax Check: проверка
проекта, очистка панели, статусная строка, джоб и его опрос. Пять
действий `win.*` (build, run, rebuild, clean, check) отличаются только
режимом и подписью статуса. Акселератор Rebuild — `F12`, как в
Dev-C++ (Compiling wiki); Compile/Run сохраняют `Ctrl+F9`/`Ctrl+F10`,
чтобы не ломать F9/F10 в терминале. CLI повторяет меню:
`build --rebuild`, `build --clean` (взаимоисключающие) и
`check <file.dev>`.

## Consequences

- **Easier:** паритет Execute-меню замкнут на три пункта; rebuild и
  check доступны из меню, контекста редактора, CLI и тестов.
  `make_targets` тестируется без компилятора.
- **Harder:** `SyntaxCheck` компилирует только первый юнит — для
  многофайлового проекта это проверка «текущего файла», как в
  оригинале, но не всего проекта; профилирование (Profile analysis)
  по-прежнему не реализовано.
- **Given up:** статус завершения для Clean/Syntax Check говорит
  «Build succeeded/failed» — панель не различает вид джоба; отдельные
  сообщения дали бы больше, но потребуют таскать режим в `poll_build`.
- **Migration:** флаг `devcpp build --clean` меняет смысл с
  «собрать с нуля» на «только очистить» (как Clean в оригинале);
  прежнее поведение берёт `--rebuild`. Флаг описан в README и CLI
  README; тест `build_clean_removes_the_binary` фиксирует новое
  поведение.

## Alternatives considered

- **Option A:** два вызова make (`clean`, затем `all`) в одном джобе.
  Отвергнуто: два процесса и два цикла парсинга вывода вместо одной
  команды `make clean all`, которой достаточно при последовательных
  целях.
- **Option B:** `make -j 1 clean all`. Отвергнуто: работает, но
  мешает пользователю включить параллелизм обратно; отказ от `-j`
  только для многоцелевого режима честнее и документирован
  комментарием в коде.
- **Option C:** `-fsyntax-only` через Makefile-цель `check:`.
  Отвергнуто: оригинал зовёт компилятор напрямую
  (`TCompiler.SyntaxCheck`), и генератор остаётся простым — сборка
  проекта не знает про проверку одного файла.