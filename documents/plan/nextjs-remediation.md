# Next.js security remediation — 16.4.6 patch

**Статус:** план + выполнение (агент). Owner: web + security (P0-D6 SLA). Non-blocking для P2 exit по формулировке, но критично для security posture.
**Источник:** `npm audit --omit=dev` (2026-11-17): Web 5 vulns (1 critical), Gov 1 critical.

## 1. Findings

| App | Advisory | Severity | Fix |
| --- | --- | --- | --- |
| Web/Gov | Next.js unauthenticated RCE in `use cache` returning typed arrays — `GHSA-673q-mjm6-r5xr` | critical | `next@16.4.6` |
| Web/Gov | Next.js DoS in App Router using Server Actions — `GHSA-p3m5-59mp-jv5r` | high | `next@16.4.6` |
| Web/Gov | Information disclosure across root params (`use cache`) — `GHSA-mfr8-8qww-v76h` | high | `next@16.4.6` |
| Web/Gov | Cache leak across root param values — `GHSA-vc7v-qv4w-wrv8` | moderate | `next@16.4.6` |
| Web | `source-map-js` event-loop DoS via indexed source-map offsets — `GHSA-68fv-2mgg-jv7q` | high | `npm audit fix` (transitive) |

Текущее состояние: Web `next@16.4.2` (package `^16.4.0`), Gov `next@16.4.2` при package `16.4.0` (lock/package mismatch). Цель — `16.4.6`.

## 2. Шаги

1. Web: `npm --prefix apps/Web install next@^16.4.6` (сохраняет caret-стиль).
2. Gov: `npm --prefix apps/Gov install next@16.4.6 --save-exact` (сохраняет exact-pin).
3. `npm --prefix apps/Web audit --omit=dev` и `npm --prefix apps/Gov audit --omit=dev` — ожидается 0 critical/high по Next.js; `source-map-js` — через `npm audit fix` (transitive).
4. `npm --prefix apps/Web run typecheck && npm --prefix apps/Web run test && npm --prefix apps/Web run lint`.
5. `npm --prefix apps/Gov run typecheck && npm --prefix apps/Gov run test && npm --prefix apps/Gov run lint`.
6. Smoke `next build` (и/или dev-сервер) — отдельный шаг, если окружение позволяет.

## 3. Откат

- Вернуть `apps/Web/package.json`, `apps/Gov/package.json` и `package-lock.json` из предыдущего commit (`0072269`), `npm ci` в обоих приложениях.
- Patch-версия в пределах 16.4.x; схема/БД/wire не меняются — откат данных не требуется.

## 4. Риски

- Patch 16.4.x может изменить bundling/edge-runtime поведение; покрывается typecheck/test/lint и smoke-build.
- `npm audit fix` может поднять транзитивные пакеты; фиксируется в lockfile, проверяется тестами.
- Gov exact-pin обновляется осознанно (16.4.6), чтобы убрать invalid-состояние lock/package.

## 5. Результат выполнения (2026-11-17)

- Web: `next@16.4.6` (package `^16.4.6`), `npm audit --omit=dev` → **0 vulnerabilities**; `npm audit fix` закрыл транзитивные PostCSS/source-map-js в production-графе.
- Gov: `next@16.4.6` (package exact `16.4.6`), `npm audit --omit=dev` → **0 vulnerabilities**.
- `security-audit` workflow использует `npm audit --audit-level=high --omit=dev` → оба job-а зелёные по production-графу.
- Web: typecheck / test **154** / lint **0 errors**; Gov: typecheck / test **68** / lint **0 errors**.
- Dev-граф: `npm audit` без `--omit=dev` всё ещё показывает dev-only уязвимости (15 в Web, из них 1 low / 14 high) — вне production и вне security-audit job; отдельного owner/date требует только dev-зависимость.
- Не выполнялось: `next build` smoke (окружение без полного backend/env); отметить как отдельный ручной шаг перед релизом.
