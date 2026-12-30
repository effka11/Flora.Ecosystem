# Origin bridge — messaging origin (web)

**Статус:** target-normative. Карта — `architecture.md`; CSP — [`csp.md`](csp.md); токены — [`token_lifecycle.md`](token_lifecycle.md).

**Назначение:** описать handshake shell ↔ messaging origin без переноса E2E-ключей и без второго browser auth edge.

## 1. Топология

- Shell (`shell.<domain>`) — единственная browser auth edge.
- Shell `/messages` — **opener-страница**, а не чат: SSR-only chrome (live-session gate, CSRF, ticket mint) и iframe с messaging origin. Chat state и E2E-ключи живут только на messaging origin; opener не второй auth edge и не несёт chat-артефакт.
- Messaging origin (`messaging.<domain>`) — отдельный origin с собственным `wasm-entry`/артефактом (`chat` profile) и отдельным IndexedDB namespace.
- Messaging origin не получает refresh-cookie; получает short-lived bridge token через ticket exchange.
- COOP: shell opener отдаёт `same-origin-allow-popups`; messaging `/messages` отдаёт `unsafe-none`, потому что собственный COOP попапа рвёт `window.opener` (проверено в Chromium/Firefox/WebKit).
- Media origin (`media.<domain>`) — отдельно; см. [`signed_urls.md`](../media/signed_urls.md).

Messaging origin — отдельный route group/deployment entry. Он учитывается в route-group бюджете и CI отдельно; переиспользование shell-артефакта допускается только с записанным CORS/provenance-решением и ADR.

## 2. Ticket и bridge token

1. Shell создаёт one-time `bridge_ticket`: 128-bit random, TTL ≤60 s, привязан к user/session/origin, single-use.
2. Shell передаёт ticket через `postMessage` с точным `targetOrigin`:
   - iframe: messaging проверяет `event.origin === shellOrigin` и `event.source === parent`;
   - separate window: shell ставит `COOP: same-origin-allow-popups`, сохраняет window reference; messaging проверяет `event.origin === shellOrigin` и `event.source === opener`; собственный COOP messaging-страницы — `unsafe-none`.
   - Ticket не попадает в URL.
3. Messaging обменивает ticket на bridge token (≤5 min) через HTTPS endpoint shell: `POST`, JSON, ticket в body. Shell проверяет `Origin`, отвечает CORS allow-list для messaging origin, credentials omitted; `Cache-Control: no-store`, `Referrer-Policy: no-referrer`.
4. Bridge token: `aud=messaging`, route allow-list (`/api/messaging/*`, `/api/fscp/epoch-check` и две messaging-owned E2E-ручки `/api/auth/me/e2e-public-key` + `/api/auth/users/{uuid}/e2e-public-key`), не даёт доступа к `flora-api` напрямую. E2E-ручки совпадают по точной форме: один канонический lowercase UUID-сегмент, без query; остальной `/api/auth/*` вне scope. Shell проверяет token и проксирует с `flora_access` → Bearer. Голосовые ассеты (`POST /api/messaging/voice-assets` multipart `toUserUuid`/`durationMs`/`file`, `GET /api/messaging/voice-assets/{uuid}`) входят в тот же scope: прокси не буферизует тело (лимит upstream 14 MiB), применяет тот же allow-list заголовков и отдаёт ciphertext как `application/octet-stream`; ключ ассета передаётся только в FSCP `voice`-блоке, сервер его не видит.
5. Ticket потребляется атомарно через shell `ReplayStore` (Redis `SET NX PX`; in-memory — dev/single-node only); повтор/истечение → 401 + security event; store unavailable → 503/401 fail closed, ticket not accepted. Endpoint rate-limited per user/origin.
6. Realtime. Браузерный SSE edge — shell `GET /api/events`. Messaging origin подключается cross-origin с bridge token (`Authorization: Bearer`, `Last-Event-ID`), credentials omitted; cookie-путь — только same-origin shell-страницы. Shell держит один upstream-поток `/api/auth/signals/stream` на сессию, выдаёт собственный `u64` cursor (окно 256 событий / 256 KB), при потере истории или реконнекте upstream отдаёт `resync`, после которого клиент перезапрашивает данные через bridge. Стрим рециклится не позже 300 s и не позже access-token `exp`; SSE-кадры не несут plaintext — только сигналы (`message.conversationUuid`, `resync`, `connected`).

## 3. Продление и lease

- За 60 s до истечения messaging отправляет `postMessage({type: "bridge:renew"})` в shell (iframe — `parent`; separate window — сохранённая ссылка/`event.source`).
- Shell проверяет origin/source и rate-limit, выдаёт новый one-time ticket; messaging обменивает его тем же endpoint. Один retry допустим, если новый ticket не пришёл; без нового token к `exp` messaging блокируется.
- Messaging сообщает shell `bridge:connected` (token живой, proxy ответил) и `bridge:error` (exchange/proxy failure); opener repaints статус только по этим ack, а не по факту выдачи ticket.
- `bridge:lock`/`bridge:logout` подтверждаются `bridge:locked`/`bridge:logged-out`. Shell повторяет lock до ack (ограниченное число попыток) и после ack не выдаёт новые тикеты автоматически; новый handshake — только явным действием пользователя (перезагрузка страницы, открытие/закрытие отдельного окна). `bridge:logged-out` отправляется только после wipe профиля, неудача wipe — `bridge:error`.
- Если shell недоступен/окно закрыто — re-auth, не тихая потеря сессии; refresh-cookie на messaging origin не появляется.
- Unlock lease: messaging origin держит unlocked-состояние не дольше TTL bridge token и idle-порога; при истечении или `renew` failure — zeroize plaintext/keys, очистка DOM, re-auth. Idle-порог — server-rendered `data-flora-idle-seconds` (≤ TTL токена; default 300 s): по истечении ключи и plaintext закрываются, composer запирается, bridge token может остаться; повторный unlock открывает sealed-профиль без нового ticket. Renewal после idle не открывает ключи автоматически.
- `bridge:lock` — дополнительный сигнал, не единственный триггер.
- **Multi-tab.** Каждый messaging-документ держит собственный bridge token и idle lease; профиль FSCP и shell-сессия общие для origin. Resolve профиля и logout wipe выполняются под `navigator.locks.request` с именем `flora.fscp.profile.<owner_norm>` (`client_state_envelope.md` §5.4): вкладки не проходят через read/decide/write одновременно, а wipe не может быть перезаписан отложенным resolve. Завершённый wipe и отклонённая сессия (`401`/`403` на exchange или proxy) объявляются на same-origin `BroadcastChannel` (`flora.messaging.lifecycle.v1`, закрытый набор `profile-wiped`/`session-ended`): пиры закрывают ключи, plaintext и token и подтверждают lock своему shell. Канал — уведомление, не полномочие: подделанное сообщение может только сократить поверхность. При отсутствии `navigator.locks`/`BroadcastChannel` действует in-realm fallback (записан в `known/security.md`).

## 4. Ключи и первый вход

- Bridge token — только auth. Plaintext/raw E2E-ключи и non-extractable `CryptoKey` не передаются через `postMessage`/ticket.
- Messaging origin делает независимый unlock; ключи живут в IndexedDB этого origin.
- Первый вход (`W7b2a2` bootstrap): origin генерирует device keys, регистрирует device и получает approve от active-устройства той же epoch; approve UI показывает fingerprint нового device key, пользователь сверяет его, approve подписывается active device (`e2e_security.md` §Devices). E2E material восстанавливается из encrypted device-recovery envelope, адресованного новому device public key, либо через re-unlock + key-backup restore. Передаётся только encrypted envelope, server-mediated, после approve.
- После approve shell-origin chat keys wipe-ятся; `/messages` редиректит на messaging origin; dual-origin chat запрещён.
- Если active-устройства нет или approve недоступен: fallback — re-unlock + key-backup restore; UX обязан явно показать это до входа, а не после failed bootstrap. Timeout/fallback и восстановление после неудачи — обязательные тесты.
- Единый unlock через wrapped-key handoff — только отдельный ADR с threat model.

## 5. Logout / account switch

- Shell отправляет `bridge:lock`/`bridge:logout` в messaging origin.
- Messaging origin блокирует keys/state в памяти и очищает plaintext-кэши, отклоняет bridge token с чужим `account_id`/`session_id`. Sealed v2 store владельца (`social.web.v2:<owner>`) переживает logout, как на Android: другой аккаунт открывает свой namespace и не может прочитать чужой конверт (AAD владельца), а тот же аккаунт открывает свой store без пароля.
- Bridge token привязан к `session_id`/epoch; shell отзывает при logout; lock/logout — `bridge:locked`/`bridge:logged-out` ack + retry; messaging origin locks on 401/renew failure.
- После нового unlock чужой namespace недоступен. Если на сервере у владельца осталась строка устройства (`active`/`pending`), а локальный material потерян (очищенное хранилище или legacy single-slot store), браузер регистрирует новый device id этого владельца и восстанавливает key backup паролем аккаунта.
- `Clear-Site-Data` на shell дополняется bridge-lock, не заменяется.

## 6. Тесты

- wrong origin/source, replay, expired, cross-tab, missing ticket, renewal, rate limit; opener mint failure → lock; token expiry без renewal → lock и очистка token/state; lock/logout ack + retry; idle lease закрывает ключи при живом bridge token.
- multi-tab: две вкладки messaging origin — Web Lock виден (`navigator.locks.query`), второй resolve ждёт и не создаёт второй identity; logout в одной вкладке (`profile-wiped`) закрывает plaintext/keys/token/opener в другой; reload того же аккаунта открывает его owner-scoped sealed store без пароля и без новой identity, другой аккаунт открывает свой namespace (чужие store/device id не затрагиваются); отклонённый renewal (`session-ended`) блокирует обе вкладки без wipe профиля; после reload профиль восстанавливается локально.
- ReplayStore unavailable/restart/multi-instance; ticket not accepted on store failure.
- ticket-in-URL absence, wrong audience/scope, epoch-check allowed under `aud=messaging`, denied under other scope.
- pagination: cursor уходит только escaped query value (`%2B`, `%2F`, `%3D`); вторая страница списка/треда — один запрос; refresh списка после read-marker не сбрасывает уже открытую страницу; старые сообщения вставляются выше без скачка scroll; `hasMore=false` убирает control.
- realtime: `/api/events` auth matrix (same-origin cookie; messaging-origin bridge token; foreign origin → `403`; missing/expired token → `401`; malformed `Last-Event-ID` → `400`); cursor внутри окна — replay, вне окна/впереди — один `resync`; per-user ≤4 / per-IP ≤32 соединений и отдельный connect rate; стрим закрывается по `≤300 s`/access-exp и клиент переподключается с `Last-Event-ID`; upstream drop → shell reconnect → `resync` refetch, следующий сигнал доставляется; live refresh вставляет новую строку и обновляет preview, не сворачивая older pages и их cursor.
- separate window: shell `COOP: same-origin-allow-popups`, messaging `unsafe-none`, popup keeps `window.opener`, renewal from the popup, closing it restores the embedded frame, blocked popup leaves the frame working, mint failure locks the popup.
- voice: `POST /api/messaging/voice-assets` multipart (fields + file streamed through the proxy, 14 MiB), `GET` returns ciphertext; the FSCP `voice` block carries `assetUuid`/`durationMs`/`waveform`/`contentType` and the AES-GCM key/nonce, never the bytes; the bubble fetches on first play, decrypts in wasm and plays a `blob:` URL (`media-src blob:`); `Permissions-Policy` delegates `microphone` only to the messaging origin, recorder constraints are mono without AGC/NS/echo cancellation; recording is unsupported in WebKit evidence (no fake capture) and covered in Chromium/Firefox.
- photo: the composer picks `image/jpeg|png|webp` through a hidden file input, re-encodes it on a canvas (longest edge 2048 px, quality 0.85, metadata and EXIF orientation normalised) into a JPEG under the 5 MiB server ceiling, encrypts the asset with AES-256-GCM and posts the ciphertext to `POST /api/messaging/image-assets`; the FSCP `image` block carries `assetUuid`/`contentType`/`encryption` and the send request binds `imageAssetUuids`. The bubble fetches on first open through the bridge, decrypts in wasm and paints an `img` from a `blob:` URL (`img-src blob:`), with a bounded (8) object-URL cache revoked on conversation switch/lock. FRC-I photos from native clients are not decodable by the web shell (native parity — `P7-4`) and render the localized unsupported label.
- no direct `flora-api` CORS.
- first-use: approve active device, no active device, recovery phrase, stale key backup, bootstrap timeout.
- logout → old plaintext/keys unavailable; closed shell/crash + idle → keys locked; account switch → lock + re-unlock.
- messaging artifact: own wasm-entry, one artifact, budget/CI; no shell-origin chat keys.

## 7. Non-goals

- Не переносит E2E-ключи между origin.
- Не вводит refresh-cookie на messaging origin.
- Не создаёт второй browser auth edge.
