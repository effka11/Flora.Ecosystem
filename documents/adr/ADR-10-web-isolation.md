# ADR-10 — Web isolation: messaging origin, media origin, wasm provenance

- Статус: `accepted` (content approved 2026-11-22; named sign-off: владелец Web + владелец безопасности — `<fill>`)
- Дата: 2026-11-10; принято: 2026-11-22
- Владелец: владелец Web совместно с владельцем безопасности
- Supersedes (частично): [`ADR-06`](ADR-06-web-shell-session.md) (`SameSite` access), [`ADR-07`](ADR-07-shell-errata.md) (deep-link errata)
- Связанные разделы: [`next-architecture.md`](../../next-architecture.md) §7.2, §8.3, §9.2, W7a/W7b2b; [`ADR-06`](ADR-06-web-shell-session.md), [`ADR-07`](ADR-07-shell-errata.md)

## Acceptance record

- **Решение:** принято без изменения target (rev 21.2 + поправки [`ADR-15`](ADR-15-target-v13-closure.md)).
- **Условия:** messaging origin и media origin — отдельные origin/trust boundaries; access `SameSite=Lax`, refresh `Strict`; media — signed URL без cookies; wasm provenance; waiver для production chat не допускается.
- **Named sign-off:** владелец Web + владелец безопасности — `<fill>`; дата подписи — `<fill>`.

## Контекст

ADR-06/07 приняли BFF-lite: браузер ходит только в shell, access/refresh — `__Host-` HttpOnly cookie, `SameSite=Strict`, media — через shell с access-cookie → Bearer. Ревизия 6 честно зафиксировала residual XSS: non-extractable `CryptoKey` не мешает same-origin XSS использовать ключ и читать plaintext, а wasm linear memory — обычная память страницы.

Три места, где текущая модель оставляет структурную дыру:

1. **Messaging и остальной UI делят origin.** CSP и Trusted Types снижают вероятность XSS, но не ограничивают доступ к ключам и plaintext при успешной инъекции.
2. **Media отдаётся с cookie-аутентифицированного origin.** Загруженный SVG/HTML/полиглот — классический вектор; `Content-Type` и `Content-Disposition` не зафиксированы.
3. **Hash-pin wasm не имеет провенанса.** Хэш защищает от подмены артефакта, но не от подмены загрузчика; не описано, как manifest попадает в сборку и как Service Worker сочетает версии loader/wasm.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Оставить same-origin + CSP/TT | Нет изменений cookie/топологии | XSS = компрометация plaintext; media-XSS не закрыт |
| B. Messaging origin + media origin + access `Lax`/refresh `Strict` + wasm provenance | Структурная изоляция E2E; media не на cookie-origin; предсказуемые релизы wasm | Дороже: отдельный origin, session exchange, nginx route table |
| C. Полный отказ от E2E в браузере | Снимает XSS-риск | Уничтожает продукт; не рассматривается |

## Решение

Принимается **вариант B**, с исполнением по волнам:

- **Messaging origin (W7b2b gate).** E2E-чат живёт на отдельном origin (или в sandboxed iframe с `credentialless`): собственный CSP без сторонних скриптов, без доступа к shell-cookie. Сессия — короткоживущий bridge-token через shell (одноразовый exchange или `postMessage`), refresh-cookie на messaging origin не появляется; продление — `bridge:renew` через `postMessage`, ticket — в POST body, `no-store`/`no-referrer`. **Bridge-token даёт доступ только к shell-прокси messaging, не к `flora-api` напрямую;** `flora-api` остаётся browser-free. **Ключи:** messaging origin делает независимый unlock (свой Argon2id + key backup через bridge-token); E2E-ключи не пересекают origin и не передаются через `postMessage`. Протокол bridge (one-time ticket, TTL, `targetOrigin`/`event.origin`/`event.source`, replay) — [`next-architecture.md`](../../next-architecture.md) §9.2.2; реализация и тесты — W7a. Если изоляция отклоняется — это **записанный принятый риск** в этом ADR, а не «отдельное решение потом».
- **Media origin (W7a).** User content отдаётся с отдельного origin. Если media остаётся на shell-origin, обязательны `Content-Disposition: attachment` (или `inline` только для allow-list изображений), `X-Content-Type-Options: nosniff`, allow-list `Content-Type`, CSP `sandbox`; inline SVG/HTML запрещён. Egress и concurrent streams — в бюджете W7a.
- **Cookie-контракт (errata ADR-06/07).** `__Host-flora_access` — `SameSite=Lax` (top-level GET и deep link), `__Host-flora_refresh` — `SameSite=Strict`. CSRF не ослабляется: state-changing GET запрещены, мутации проверяют CSRF/`Origin`/`Sec-Fetch-Site`. **CSRF token lifecycle — stable per session (ADR-16/20); это изменяет ADR-06 «токен ротируется при login/refresh»; rotation не требуется для session-bound double-submit.**
- **Wasm provenance (W7a).** Reproducible build (pinned rustc/wasm-opt, без timestamps); SHA-256 manifest генерируется из сборки, checked-in и проверяется CI; hash-pin до `instantiate`; SRI — для JS-загрузчика; artifact provenance (SLSA/sigstore) на release; Service Worker кэширует versioned URL и не смешивает loader/wasm разных версий.
- **Границы.** Argon2id-минимум, Web Locks и `ClientStateEnvelope` — SEC-1 (`next-architecture.md` §8.3), не часть этого решения; ADR-10 их не меняет.

## Последствия

- ADR-06 в части `SameSite=Strict` для access изменён этим ADR; ADR-07 дополняется deep-link-сценарием.
- Появляется отдельный hostname/route table для messaging и media; shell выполняет обмен тикета на bridge-token и проксирует messaging API; `flora-api` не получает CORS-поверхность для messaging origin.
- W7a DoD дополняется media-origin/заголовками, hash-manifest и `traceparent`; W7b2b DoD — решением по messaging origin.
- CSP/Trusted Types остаются обязательной базой, но перестают быть единственной защитой plaintext.
- Если messaging-origin не принят, продукт сохраняет текущую модель; это фиксируется как остаточный риск с явным owner.

## Пересмотр

Триггеры: W7a/W7b2b gate; XSS-инцидент; изменение browser matrix (Safari/WebKit `credentialless`); рост стоимости origin-инфраструктуры > 30%. Пересмотр — до W7b2b.

## Примечание ревизии 13

[`ADR-15`](ADR-15-target-v13-closure.md) (`proposed`) фиксирует topology: `credentialless` iframe — primary where supported; separate origin/window — fallback с `COOP: same-origin-allow-popups` на shell и сохранённой window reference; одна топология на браузер. `COOP: same-origin` на shell совместим с iframe и несовместим с popup/opener-путём.

## Rev 20.4 errata (product decision 2026-11-12)

- **Messaging origin — mandatory для committed chat.** Web `/messages` — Rust UI на messaging origin (W7b2a); waiver/risk acceptance для chat не допускается.
- E2E keys не живут на shell origin; media signing — per media-owning module (`flora-content` — general, `flora-messaging` — chat attachments); shared `media-signing-contracts`; combined public ring на media origin.
- Детали — [`next-architecture.md`](../../next-architecture.md) §0.6, §8.3; [`signed-urls.md`](../media/signed-urls.md) §3.
