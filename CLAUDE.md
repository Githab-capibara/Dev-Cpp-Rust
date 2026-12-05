# CLAUDE.md

Project instructions live in [AGENTS.md](AGENTS.md). Read that file first.

Short version:

- Разведка перед правкой — GitNexus: `impact` перед редактированием
  символа, `query`/`context`/`trace` чтобы понять код. Grep и read —
  только когда граф не ответил. Граф индексирует код, не прозу.
- `node .gitnexus/run.cjs detect-changes --scope all --repo .` перед
  каждым коммитом.
- Сначала тест, потом код, потом гейты: `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, `cargo doc --workspace --no-deps`.
- Не удаляй тесты и не ослабляй гейты ради зелёного.
- Документация обновляется вместе с кодом: README, CHANGELOG, ADR
  (`docs/adr/README.md` — индекс).
- Автор коммитов — `Githab-capibara`.
</content>