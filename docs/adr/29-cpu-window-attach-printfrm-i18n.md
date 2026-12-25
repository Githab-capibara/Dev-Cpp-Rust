# 29. Батч L: окно CPU, Attach to Process, PrintFrm с превью и каркас переводов

- **Статус:** Accepted
- **Дата:** 2026-12-25

## Контекст

Отчёт сравнения UI (P2, строки 252–256): «Ассемблерная отладка: окно CPU /
пошаговое выполнение инструкций / Attach to Process», «PrintFrm с
предпросмотром», «Локализация: каркас переводов». В клоне отладка умела
только останов/шаг/следующий на уровне строк исходника: регистры и
дизассемблирование GDB отдавал, но приложение их выбрасывало; печати не
было предпросмотра; ключи интерфейса не проходили ни через какой каталог.

Ограничения платформы и MI, выясненные на живом GDB 18:

1. `-data-list-register-values --frame N` падает с «Cannot specify --frame
   without --thread» — кадр, нужный CPU-окну, это текущий кадр inferior'а,
   поэтому значения запрашиваются без `--frame`.
2. Хвостовой аргумент `-data-disassemble -s A -e B -- N` — это **режим**
   дизассемблирования (0–5), а не число строк: `-- 16` даёт
   «Mode argument must be in the range 0-5». Глубина окна выражается
   диапазоном адресов (`$pc+16·count`).
3. GDB отдаёт список инструкций в `asm_insns` (поля `address`, `func-name`,
   `inst`), а не в `asm_values`; парсер принимает оба имени.
4. Значения векторных регистров содержат `{...}` и `=` **внутри кавычек**
   (`{v8_bfloat16 = {0x0, ...}}`) — регрессионный тест в `mi.rs` фиксирует,
   что сканер не путает их со структурой.
5. Menu-бар кастомный: Alt-менюники не работают, а D-Bus-экспорт window
   actions пуст — живая проверка действий возможна только через
   `DEVCP_OPEN_ACTION`.

## Решение

- **События отладки.** `DebugEvent` дополнен `RegisterNames(Vec<String>)`,
  `RegisterValues(Vec<(String, String)>)` и `Disassembly(Vec<AsmLine>)`
  (`AsmLine{addr, func, inst}`); `handle_record` разбирает их в ветке
  `^done`. `Debugger` получает `step_instruction`/`next_instruction`
  (`-exec-step-instruction`/`-exec-next-instruction`) и починенный
  `disassemble`.
- **Окно CPU.** Новый модуль `cpu.rs`: `CpuWindow` — `TreeView` регистров
  (Register/Value) над `TreeView` дизассемблирования (Address/Function/
  Instruction, monospace-рендерер), тулбар «Step Into Instruction» /
  «Step Over Instruction» / «Refresh». Колбэки — `Rc`-замыкания на
  `AppState`: окно не знает о GDB. `poll_debugger` прогоняет события через
  окно и на каждом `State(Stopped)` перезапрашивает регистры и дизассемблер
  (как Dev-C++). Меню Debug: «_CPU Window…» и «_Attach to Process…».
- **Attach to Process.** В GUI-оригинале формы нет (только CLI-трюк),
  поэтому клон даёт минимальный диалог PID: `Debugger::start` +
  `debugger.attach(pid)` + тот же `poll_debugger`.
- **PrintFrm.** File → Print теперь открывает окно превью: `DrawingArea`
  рисует лист A4 (cairo, monospace-текст постранично, поля 0.78″), тулбар
  «Print / ◀ / Page N/M / ▶»; кнопка Print вызывает
  `run_print_dialog` — тот же `PrintOperation`, что и печатался раньше.
- **Каркас переводов.** Модуль `i18n.rs`: `t(key)` ищет ключ в каталоге
  активной локали (`LC_ALL`/`LANG` → код языка), неизвестный ключ или локаль
  отдают ключ как есть. Полноценный gettext требует libgettext и `.mo`-файлы,
  которых сборочное окружение не гарантирует, поэтому каталоги —
  встроенная таблица; подключение ключей инкрементально.
- **Dev-хуки.** `DEVCP_OPEN_ACTION` принял список действий через запятую
  (активация по очереди) и интервал шага `DEVCP_HOOK_STEP_MS` — сценарии
  живой проверки печатают в диалоги, открытые цепочкой.

## Результаты

- Живая проверка (grim): окно CPU с регистрами (`rax…r15, rip, eflags…`) и
  дизассемблером `main()`/`_fini` на останове по breakpoint'у; превью печати
  с листом и навигацией; диалог Attach to Process.
- +1 интеграционный тест ядра (`reports_registers_and_disassembly`, живой
  gdb) и +1 юнит-тест парсера MI (вложенные фигурные скобки).
- Гейты: fmt/clippy `-D warnings`/254 теста/doc 0 warnings.