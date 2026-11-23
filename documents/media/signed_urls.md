# Media origin — short-lived signed URLs

**Статус:** target-normative (rev 21.2); [`ADR-10`](../adr/adr_10_web_isolation.md) accepted 2026-11-22 (content; named sign-off pending) — hard gate для W7b2a2/W7a3 satisfied in content; current — после named sign-off media + security. Нормативная спецификация для user content на отдельном media origin; закрепляется [`ADR-10`](../adr/adr_10_web_isolation.md) + [`ADR-16`](../adr/adr_16_target_v14_stage1_product.md) rev 20. **Product decision 2026-11-12:** signing key per media-owning module; media origin — combined public ring. **Rev 20.6:** native media sign route (`§4.1`); W0a sign-off media + security. **Rev 21.2:** `media-signing-contracts` создаётся W2a1s; batch sign для list/feed; expiry refresh-on-403. Карта — [`next_architecture.md`](../../next_architecture.md) §7.2, §9.2, §9.2.1.

**Назначение:** закрыть противоречие «same-origin media с `Content-Disposition: attachment`» vs «inline media на отдельном origin без auth». Решение: **отдельный media origin + short-lived signed URL**; media-cookie не выпускается, shell не проксирует произвольные URL.

## 1. Topology

```text
browser ── HTML/SSR ──> shell.<domain>
browser ── <img>/<video>/<audio> ──> media.<domain>/m/<media_id>?exp=…&kid=…&sig=…
shell ── Bearer request ──> flora-api internal route ──> media-owning module (flora_content/flora-messaging) sign
media-owning module ── signed URL issuance ──> shell ──> browser (после auth)
media.<domain> ── verify sig ──> stream from object storage / flora-api media route
```

- `media.<domain>` — отдельный origin, отдельный TLS/host, без cookies и без `Set-Cookie`. **Deployable/owner — `infrastructure/media-origin` (edge service + object storage); он владеет TLS/host, ring endpoint и byte route; media-owning modules владеют только signing keys/`kid` ring и access check.**
- **Media-byte route:** байты отдаёт object storage с приватным доступом или internal route `flora-api`, доступный только media-origin/shell; на native public listener этого route нет (404/403). Signed URL проверяется до отдачи байтов; `media_id` без валидной подписи не отдаёт контент.
- **Media ownership resolution:** `media_id` несёт owner namespace (`cnt_` — `flora-content`, `msg_` — `flora-messaging`); owner выбирается префиксом, registry не вводится. Kind резолвится **внутри модуля-владельца** по его таблицам: `flora-content` — post image / post video / poster / avatar (user/community); `flora-messaging` — image / voice / video. Unknown/ambiguous kind, prefix mismatch или чужой `media_id` → 404/403; fallback «в `flora-content` по умолчанию» запрещён.
- Shell запрашивает signed URL через internal route `flora-api` после auth (`__Host-flora_access` → Bearer), но URL не содержит токенов. **Signing key живёт в KMS media-owning module (`flora-content`/`flora-messaging`); `flora-api` только маршрутизирует internal endpoint; shell ключ не хранит.** Internal endpoint требует auth shell и rate-limit; извне не маршрутизируется.
- **Native media (mobile/Desktop):** клиент вызывает `POST /media/sign` на **native public listener** `flora-api` с Bearer; тот же `media-signing-contracts`; media-owning module проверяет requester→media_id access и подписывает URL; media origin остаётся cookie-free; media-byte route на native listener не публикуется; browser CORS отсутствует.
- Media origin не читает `__Host-` cookie и не имеет CORS-поверхности для API; только media-байты.
- **URL — bearer-capability:** кто получил URL, может использовать его до `exp`; media origin не аутентифицирует получателя. `uid` — claim о владельце media, не привязка к запросу. **Query string не попадает в access logs/analytics; `uid`/`sig`/`exp` redacted.**

### 1.1. Media-origin topology (2026-11-22, content; provisioning pending)

- **Один origin `media.flora-s.net`** для Social и Gov; TLS/host — `infrastructure`; origin cookie-free, без `Set-Cookie`.
- **Combined public ring:** `GET /internal/media/keys` (loopback/mTLS), owner — `infrastructure/media-origin`; `kid` namespaced (`content:<id>`/`messaging:<id>`); cache ≤ 60 s; unknown `kid` → refetch один раз, затем 403; revoked → reject. Private key не покидает KMS модуля.
- **Bytes v1:** internal `flora-api` media-byte route (без object storage), доступ только media-origin/shell; Range/206 — требование к route; на native/browser listener route отсутствует (404/403). Object storage — target, если egress/Range бюджеты не сойдутся.
- **Browser policy:** `CORP: cross-origin`; CORS allowlist — `https://social.flora-s.net` + `https://gov.flora-s.net`, без credentials; `Referrer-Policy: no-referrer`; `X-Content-Type-Options: nosniff`; CSP `sandbox`; `frame-ancestors 'none'`.
- **Entry evidence:** DNS/TLS, origin allowlist, ring snapshot, byte route 404 на native/browser, отсутствие `Set-Cookie`. Owner: web + infrastructure — `<fill>`; date — `<fill>`.

## 2. URL format

```text
https://media.<domain>/m/<media_id>?exp=<unix_seconds>&kid=<key_id>&scope=<scope>&uid=<user_id>&sig=<base64url>
```

Canonical string для подписи (Ed25519 primary; HMAC-SHA256 fallback):

```text
media_id || "\n" || scope || "\n" || exp || "\n" || user_id
```

- `media_id` — opaque id из `flora-api`; не путь и не URL.
- `scope` — `user` (приватный media) или `public` (публичный media).
- `exp` — unix seconds; **private `scope=user`: TTL ≤ 300 s; public `scope=public`: TTL ≤ 3600 s**; `exp` обязателен; `exp` дальше TTL — 403.
- `user_id` — для `scope=user`; для `public` — пустая строка. **`uid` передаётся в URL и входит в подпись**; media origin не угадывает `user_id` из `media_id`. Если `uid` отсутствует для `scope=user` — 403. **Media origin не читает metadata и не сравнивает `uid` с metadata; `uid` — информационный claim; requester→media_id access проверяется media-owning module до подписи.** **`uid` не привязывает URL к получателю:** утёкшая ссылка действует до `exp`; для привязки к запросу нужен shell-прокси или fetch+`Authorization`. **`uid` — не authorization claim; для `public` он пустой; access logs/analytics редактируют query (`uid`/`sig`/`exp`).**
- `kid` — id signing key; позволяет ротацию и выбор алгоритма без смены URL-формата. Key ring хранит `kid → { ed25519_public | hmac_secret }`; unknown/retired `kid` — 403.
- `sig` — `base64url(Ed25519(media_signing_key[kid], canonical))`; HMAC-SHA256 fallback — `base64url(HMAC-SHA256(media_signing_key[kid], canonical))`.

## 3. Signing keys

- **Signing key — per media-owning module.** `flora-content` подписывает general media; `flora-messaging` — chat attachments. Каждый модуль владеет своим KMS key ring/`kid` ring и проверкой requester→media_id access; **cross-module signing delegation запрещена** (один модуль не подписывает media другого). Shared DTO sign request/response — `media-signing-contracts`; signing key material не покидает KMS модуля-владельца. Media origin держит **combined public ring** (`kid → { ed25519_public | hmac_secret, owner_module }`), собранный из публичных ключей обоих модулей. **`kid` глобально уникален/namespaced по модулю (`content:<id>`, `messaging:<id>`); duplicate/ambiguous `kid` — provisioning error, fail closed.** Unknown `kid` или `kid` с чужим `owner_module` в canonical payload — 403. `flora-api` — internal route for browser + native public `POST /media/sign`; shell и клиент ключ не хранят; не в репозитории. HMAC fallback — shared secret только если media origin не умеет Ed25519.
- **Routing:** sign-запрос несёт `(media_id, requester_id, scope, ttl)`; `flora-api` маршрутизирует по владельцу media в `flora-content` или `flora-messaging`; response содержит `kid` и `owner_module`; media origin проверяет, что `kid` принадлежит тому же `owner_module`. Смешанный ring позволяет ротацию/вывод модуля без смены URL-формата.
- **Ring distribution:** media origin (`infrastructure/media-origin`) получает public keys каждого модуля через внутренний endpoint (`/internal/media/keys`, loopback/mTLS) или KMS; endpoint owner — `infrastructure/media-origin`; media-owning modules публикуют только public keys; cache ≤ 60 s; unknown `kid` → refetch один раз, затем 403; revoked `kid` → reject; снапшот ring версионирован, provisioning двух модулей не блокирует старт media origin (missing module → только его `kid` не валиден). Private key не покидает KMS модуля.
- Keys: `kid` + key material + algorithm; active/retiring/retired.
- **Kind resolution:** kind не входит в canonical string/URL и media origin его не знает. Модуль-владелец резолвит kind по своим таблицам до access check; unknown/ambiguous → 403/404; cross-module delegation запрещена.
- Rotation: новый `kid` активен, старый — verify-only до max TTL (3600 s) + browser cache + 60 s skew; для `scope=public` — дополнительно CDN cache. Private `scope=user` URL не кэшируется shared CDN; overlap для private — TTL + browser cache + skew.
- Verify: `kid` неизвестен/retired → 401/403; `exp` истёк → 403; подпись не совпала → 403; clock skew ≤ 60 s.
- Rate limit issuance per user/route; signing key не логируется.

## 4. Auth flow

1. Browser запрашивает страницу/ленту у shell; shell авторизует и получает media metadata из `flora-api`.
2. Shell запрашивает подпись через internal route `flora-api` для каждого media-id **или batch endpoint для list/feed** (`POST /internal/media/sign` возвращает подписанные URL); sign-запрос несёт requester identity/claims; signing key остаётся в KMS media-owning module (`flora-content` — general media, `flora-messaging` — chat attachments); browser endpoint требует auth shell + rate-limit и не маршрутизируется извне; native public sign — §4.1. **Модуль-владелец проверяет requester→media_id access до подписи; `uid` — claim о владельце из metadata, не authorization.** Чужой `media_id` → 403; media другого модуля → 403 (no cross-module delegation); negative-тест обязателен. **Batch sign обязателен для list/feed; page-level p95 — `budgets.md`.**
3. Browser использует URL в `<img>`, `<video>`, `<audio>`, `<source>`; cookies не отправляются.
4. Media origin проверяет `kid`/`exp`/`scope`/`sig` и стримит байты; получателя не аутентифицирует.
5. Истечение URL — браузер запрашивает новый у shell; shell перевыпускает через `flora-api`; **silent retry запрещён для 403**; refresh-on-403 — явный (JS) или новый SSR-рендер; no-JS — public scope/короткая страница; поведение фиксируется в W7b2a2.

### 4.1. Native media sign (mobile/Desktop)

1. Native client вызывает `POST /media/sign` на native public listener `flora-api` с Bearer; body `(media_id, scope, ttl)`; rate-limit per user/device. **Bearer→DPoP — переход на `W9a` gate:** до гейта — plain Bearer + rate-limit; после гейта — DPoP-bound (per-device non-exportable key, proof на каждом native public запросе), plain Bearer отклоняется.
2. `flora-api` маршрутизирует по owner media в `flora-content`/`flora-messaging`; модуль проверяет requester→media_id access и подписывает URL; response `{ url, kid, owner_module, exp }`.
3. Client использует URL в native image/audio/video; media origin проверяет подпись; cookies не отправляются; browser CORS отсутствует.
4. Foreign `media_id` → 403; internal/media-byte route на native listener → 404/403; browser path — только shell-mediated sign.

## 5. Response policy

- `Content-Type` — allow-list:
  - inline: `image/jpeg`, `image/png`, `image/webp`, `image/avif`, `video/mp4`, `video/webm`, `audio/mpeg`, `audio/ogg`, `audio/wav`, `audio/webm`.
  - `Content-Disposition: inline` — только для inline allow-list.
  - остальное — `Content-Disposition: attachment`.
- `X-Content-Type-Options: nosniff`.
- `Referrer-Policy: no-referrer` — signed query не уходит в Referer.
- Inline SVG/HTML запрещён; SVG — `attachment` или отклоняется.
- `Content-Security-Policy: sandbox` на media origin; `frame-ancestors 'none'`.
- `Cross-Origin-Resource-Policy: cross-origin` (или CORS allow-list shell origin); `Access-Control-Allow-Origin` — только shell origin, без credentials.
- `Range`/`If-Range`/`If-None-Match` pass-through; `206`/`Content-Range`/`Accept-Ranges`/`ETag`; без полной буферизации.
- `Cache-Control: private, max-age=<min(exp-now, 300)>` для `scope=user`; без `Vary: Cookie`; `no-store` не обязателен, если URL короткоживущий и private. `scope=public` может использовать `public, max-age=<min(exp-now, 3600)>` и shared CDN; `uid` для public пустой.
- Лимиты размера/read timeout/upstream timeout; decoder limits до decode; egress — `documents/perf/budgets.md`.

## 6. CSP matrix

- Shell: `img-src 'self' blob: https://media.<domain>`; `media-src 'self' https://media.<domain>`; `connect-src 'self'` (если fetch media — добавить media origin). **`data:` в `img-src` для user content запрещён; `data:` — только trusted build-time/generated assets через отдельную политику.**
- Messaging origin: `img-src`/`media-src` включают media origin; `connect-src` — shell + media origin при fetch.
- Media origin: `default-src 'none'`; `script-src 'none'`; `style-src 'none'`; `frame-ancestors 'none'`; `Content-Disposition`/`nosniff`/`CORP`; `Referrer-Policy: no-referrer`.
- COEP: credentialless iframe требует `COEP: credentialless` на shell; если shell включает `require-corp`, media origin обязан отдавать `CORP: cross-origin` или CORS.

## 7. Тесты

- **Kind/owner:** unknown/ambiguous `media_id` → 404/403; `media_id` prefix mismatch → 403; cross-module sign request → 403; fallback «content по умолчанию» отсутствует.

- Expired URL → 403; tampered `sig` → 403; wrong `kid` → 403; wrong `scope`/`user_id` claim → 403; **URL claim mismatch (валидная подпись, чужой `uid` в canonical) → 403**; missing `uid` for `scope=user` → 403; `uid` для `scope=public` — пустой/отклонён. **Тест не утверждает, что чужой получатель не может использовать утёкшую ссылку:** URL — bearer-capability до `exp`. **Batch sign:** page-level p95 + N+1 отсутствует; refresh-on-403 явный; no-JS поведение проверено.
- Foreign `media_id` → 403 at sign time; **owner namespace mismatch/unknown owner → 404/403; cross-module sign request → 403**; native public listener media-byte route → 404/403; **native `POST /media/sign` valid Bearer → signed URL; foreign media_id → 403; rate-limit; no browser CORS; browser path не использует native sign**.
- Range/seek: `206`, `Content-Range`, `Accept-Ranges`, `ETag`, `If-Range`.
- Inline image/video/audio renders; SVG/HTML — download/deny; no inline script execution.
- No cookies on media request; no `Set-Cookie`; no `Authorization` in URL; `Referrer-Policy: no-referrer`.
- Key rotation: old `kid` verify during overlap; retired → 403; new URL uses new `kid`.
- Ed25519 public-key ring: valid signature with matching `kid`; combined ring resolves `kid` → `owner_module`; `kid`/`owner_module` mismatch → 403; HMAC fallback only with matching algorithm; algorithm/key mismatch → 403; **cross-module sign request (media принадлежит другому модулю) → 403**; media origin verifies with the combined public ring.
- Clock skew ±60 s; future `exp` > TTL rejected; private `scope=user` > 300 s rejected; public `scope=public` > 3600 s rejected.
- CSP matrix on shell/messaging/media; Playwright network assertions; `data:image/svg+xml` из user content невозможен; COEP `credentialless` проходит browser matrix.
- Egress/concurrent streams — `documents/perf/budgets.md`; `cargo test` shell + media origin tests.

## 8. Non-goals

- Не заменяет messaging origin isolation для E2E plaintext.
- Не вводит media-cookie/`__Host-flora_media_access`.
- Не проксирует произвольные URL; только `media_id`.
- Не делает media origin доверенным для API/HTML; только байты.
- Не привязывает signed URL к получателю; для этого нужен shell-прокси или fetch+`Authorization`.
