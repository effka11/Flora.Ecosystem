# security — открытые известные проблемы и допущения

Живой реестр security-слонов. Не техдолг: каждый пункт — либо **осознанное допущение** модели/MVP, либо **открытая известная проблема**, которую нельзя называть закрытой.

Политика disclosure и список уже закрытого — [`security.md`](../../security.md). Источники ниже остаются нормативными; этот файл сводит открытое в одном месте.

Статусы: `открыто` · `допущение` · `остаточный риск` (hardening есть, класс угрозы не снят).

---

## Auth / секреты в БД

| ID | Суть | Риск / следствие | Источник | Статус |
| --- | --- | --- | --- | --- |
| `auth-totp-survives-password-reset` | `PasswordResetService::complete` меняет пароль и отзывает сессии, но не ротирует `two_factor_secret` | Клон TOTP-секрета переживает сброс пароля: второй фактор остаётся у того, кто его скопировал | [`security.md`](../../security.md); `flora_auth/application/password_reset.rs` | открыто |

TOTP at-rest закрыт: см. `auth-totp-sealed` в разделе
[«Закрыто недавно»](#закрыто-недавно-не-тащить-обратно-как-дыру).

---

## FSCP / E2E (протокол и платформа)

| ID | Суть | Риск / следствие | Источник | Статус |
| --- | --- | --- | --- | --- |
| `fscp-no-ratchet` | Нет Double Ratchet / per-message FS; одна bootstrap key-эпоха и sentinel device UUID в v1 | Нет forward secrecy и post-compromise security между сообщениями; компрометация agreement-ключа эпохи раскрывает сообщения эпохи | [`security.md`](../../security.md); [`fscp.md`](../security/fscp.md) §Forward secrecy, Known MVP limitations; [`e2e_security.md`](../security/e2e_security.md) | допущение (v1) |
| `fscp-sig-authenticity` | Клиентская проверка подписи — ключом из самого конверта; целостность, не identity-binding против активного сервера | Активный сервер / подмена identity вне модели v1 authenticity | [`fscp.md`](../security/fscp.md) §Signature authenticity; [`fscp_review.md`](../fscp_review.md) | допущение (v1) |
| `fscp-canonical-malleability` | Подпись покрывает canonical JSON, не сырые байты wire | Два wire с одной семантикой → одна подпись; для v1 смягчено AAD + серверной криптопроверкой; полная фиксация байтов — v2 | [`fscp.md`](../security/fscp.md) §Canonical encoding; [`fscp_review.md`](../fscp_review.md) п.4 | допущение (v1) |
| `fscp-dual-wire` | Legacy dual-ciphertext API: `encryptedForReceiver` / `encryptedForSender` обязаны быть идентичны | Мост к единому `fscp1:`; лишняя поверхность до выпила | [`fscp.md`](../security/fscp.md) Known MVP limitations | открыто (мост) |
| `fscp-device-policy-bootstrap` | Device-policy на send-пути не срабатывает на bootstrap sentinel (bindings нет) | Полный enforcement — с per-device UUID в wire (v1.1+) | [`fscp.md`](../security/fscp.md) Known MVP limitations | допущение (v1) |
| `fscp-web-fork` | Две клиентские поверхности: `apps/web/lib/fscp/*` и SoT `@flora/fscp` (реэкспорт `@flora/client-core`) | Дрейф байт-критичных путей; parity покрывает часть модулей, не всю консолидацию | [`fscp.md`](../security/fscp.md) Known MVP limitations; [`security.md`](../../security.md) (Web-копия `key_backup.ts`); [`architecture.md`](../../architecture.md) | открыто |
| `fscp-vault-xss` | SEC-1: ключи at-rest в sealed IndexedDB, не plaintext `localStorage`; живой XSS всё ещё может вызвать decrypt, пока вкладка открыта | Hardening at-rest ≠ XSS-proof; вытеснение IDB → restore из backup | [`security.md`](../../security.md) posture SEC-1 | остаточный риск |
| `fscp-multitab-mutex` | Мьютекс resolve key backup и logout wipe — один JS-realm вне Stage 2B; legacy TS-путь до `P6-3a` | Stage 2B messaging origin закрыт: `WebLocksExecutor` (`navigator.locks.request`, имя `flora.fscp.profile.<owner_norm>`) сериализует resolve и wipe между вкладками; остаточное — только legacy TS `/messages` до `W2c1b-security` | [`origin_bridge.md`](../security/origin_bridge.md) §3; [`e2e_security.md`](../security/e2e_security.md) | закрыто (web Stage 2B); legacy TS — до `P6-3a` |
| `fscp-backup-not-found-ux` | При `backup_not_found` UI может запросить пароль, хотя пароль не поможет (нужны recovery / trusted device) | Ложный UX-путь восстановления | [`e2e_security.md`](../security/e2e_security.md) | открыто |
| `fscp-verified-contact` | Safety number в UI 1:1 есть; локальный «verified contact» — future work | TOFU без явной пометки «проверено вручную» | [`fscp.md`](../security/fscp.md) Known MVP limitations | открыто |

> Заметка соответствия: таблица Known MVP limitations в [`fscp.md`](../security/fscp.md) всё ещё помечает «E2E-ключи на вебе в localStorage» как известный риск — факт кода: SEC-1 закрыт (sealed vault). Норма здесь и в корневом SECURITY posture; строку в FS.md нужно синхронизировать отдельно.

---

## Клиенты / цепочка поставки

| ID | Суть | Риск / следствие | Источник | Статус |
| --- | --- | --- | --- | --- |
| `mobile-apk-official-no-sha` | Метка «Официальная» сверяет только `version` + `versionCode` с `releases.json`, не SHA установленного APK | Подмена бинарника с тем же version/versionCode проходит как «официальная» | `apps/mobile/lib/apk_update/channel_officiality.ts` | открыто |
| `web-csp-unsafe-inline` | Ужесточение CSP (убрать `unsafe-inline`) — отдельный hardening-проход | Расширяет окно XSS при дыре в разметке/скриптах | [`security.md`](../../security.md) posture SEC-1 | открыто |
| `web-auth-tokens-localstorage` | `apps/web/lib/session_store.ts` хранит access/refresh в `localStorage`; ADR-06 переводит на HttpOnly `__Host-` cookie, реализация — W2b | XSS получает токены и сессию | [`ADR-06`](../adr/adr_06_web_shell_session.md); `apps/web/lib/session_store.ts` | открыто |

---

## Agent / операционные границы

| ID | Суть | Риск / следствие | Источник | Статус |
| --- | --- | --- | --- | --- |
| `agent-lethal-triad` | Cursor Agent: нога «приватные данные» ломается ignore/hooks; остаточные обходы (obfuscation argv, секрет во вкладке, user terminal, cloud/другие IDE, секреты уже в чате) | Agent loop не равен vault | [`security.md`](../../security.md) §Agent lethal triad | остаточный риск |

---

## Закрыто недавно (не тащить обратно как «дыру»)

Краткий якорь, чтобы онбординг и growth не цитировали устаревшее:

| ID | Что закрыто | Где зафиксировано |
| --- | --- | --- |
| `auth-totp-sealed` | TOTP-секреты в БД не plaintext: `v1:<keyId>:<nonce_b64>:<ct_b64>` (XChaCha20-Poly1305, AAD привязан к `user_uuid`), отдельное кольцо `Auth:TotpKeyRing`; бэкфилл — воркер модуля | [`security.md`](../../security.md) §TOTP at-rest |
| `SEC-1` | Device private keys на web не в plaintext `localStorage` | [`security.md`](../../security.md) posture |
| `SEC-2` / errata-5 | Серверная Ed25519-проверка подписи envelope | [`security.md`](../../security.md); [`fscp.md`](../security/fscp.md) Algorithm C шаг 12 |
| `epochSetHash` | Клиент отклоняет key backup при несовпадении commitment | [`security.md`](../../security.md); [`e2e_security.md`](../security/e2e_security.md) |
| `auth-refresh-hashed` | Refresh в БД как `sha256:` | `flora-auth` |
| FSCP-REVIEW 1–3, 5 | Unsigned reject, random signing fallback, FSM DoS, unknown blocks | [`fscp_review.md`](../fscp_review.md) §Remediation |

> `auth-totp-sealed` — остаточный риск: компрометация БД **вместе** с конфиг-ключом (secret store) снова даёт
> рабочий второй фактор; потеря ключа → ручной сброс 2FA. Это hardening at-rest, не снятие класса угрозы
> «утечка БД + утечка секретов».

---

При эксплуатации с чувствительными данными учитывать открытые и `допущение` строки выше. Disclosure уязвимостей — только по [`security.md`](../../security.md) (не публичные issue).
