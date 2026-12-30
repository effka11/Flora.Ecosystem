# Cross-doc — green fixture

Suffixed phases, aggregate labels and negated `apps/_shared` paths are clean.

`W2c1b-security` — non-chat TS removal.
`W2c1b-chat` — 30-day canary + chat TS removal.
`W2c1b` — aggregate label (ADR-22); two phases below.
`W2c1b` split into security and chat phases.
W2c1b без суффикса — исторический aggregate.
`W2c1b` — алиас агрегата.
Gate W2c1b: `W2c1b-security` first, then `W2c1b-chat`.
`apps/_shared/web` и `apps/_shared/desktop` не создаются.
Канонический путь — `apps/_shared/server` (не `apps/_shared/web/server`).
`apps/_shared/web` не вводится; только `apps/_shared/server`.
No `apps/_shared/desktop` tree; Desktop — reserved.
`apps/_shared/web/server` без каталога — not created.
