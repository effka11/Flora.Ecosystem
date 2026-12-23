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
[«Закрыто и не тащить обратно как дыру»](#закрыто-и-не-тащить-обратно-как-дыру).

---

## FSCP / E2E (FCS-2)

| ID | Суть | Риск / следствие | Источник | Статус |
| --- | --- | --- | --- | --- |
| `fscp-web-fork` | Две клиентские поверхности: `apps/web/lib/fscp/*` и Rust/TS SoT (`products/fscp`, `products/flora_client`, `@flora/fscp` / `@flora/client-core`) | Дрейф байт-критичных путей; parity покрывает часть модулей, не всю консолидацию | [`fscp_v2.md`](../security/fscp_v2.md); [`architecture.md`](../../architecture.md) | открыто |
| `fscp-vault-xss` | SEC-1: ключи at-rest в sealed IndexedDB, не plaintext `localStorage`; живой XSS всё ещё может вызвать decrypt, пока вкладка открыта | Hardening at-rest ≠ XSS-proof; вытеснение IDB → restore из backup | [`security.md`](../../security.md) posture SEC-1 | остаточный риск |
| `fscp-multitab-mutex` | Мьютекс resolve key backup и logout wipe — один JS-realm в legacy TS-пути `apps/web`; Rust messaging origin использует `WebLocksExecutor` (`navigator.locks.request`) | Гонка между вкладками остаётся только на переходном TS-клиенте | [`origin_bridge.md`](../security/origin_bridge.md) §3; [`e2e_security.md`](../security/e2e_security.md) | остаточный риск (legacy TS) |
| `fscp-backup-not-found-ux` | При `backup_not_found` UI может запросить пароль, хотя пароль не поможет (нужны recovery / trusted device) | Ложный UX-путь восстановления | [`e2e_security.md`](../security/e2e_security.md) | открыто |
| `fscp-verified-contact` | Safety number в UI 1:1 есть; локальный «verified contact» — future work | TOFU без явной пометки «проверено вручную» | [`fscp_v2.md`](../security/fscp_v2.md) §3.4, §14; [`e2e_security.md`](../security/e2e_security.md) | открыто |
| `fscp-device-recovery-ui-removed` | UI/API управления устройствами и восстановления (`me/devices*`, recovery phrase, `recovery-backup*`) временно убраны; auto-approve устройств отключён (`403 auto_approve_disabled`) | Восстановление на новом устройстве и подтверждение доверия доступны только через оставшийся контур (email-код / ручная fingerprint-подтверждённая передача) | [`fscp_v2.md`](../security/fscp_v2.md) §3.4, D74 | открыто (временное закрытие) |

---

## Клиенты / цепочка поставки

| ID | Суть | Риск / следствие | Источник | Статус |
| --- | --- | --- | --- | --- |
| `mobile-apk-official-no-sha` | Метка «Официальная» сверяет только `version` + `versionCode` с `releases.json`, не SHA установленного APK | Подмена бинарника с тем же version/versionCode проходит как «официальная» | `apps/mobile/lib/apk_update/channel_officiality.ts` | открыто |
| `web-csp-unsafe-inline` | CSP Next.js-клиентов всё ещё содержит `script-src 'unsafe-inline'` / `style-src 'unsafe-inline'`; Rust shell CSP строже | Расширяет окно XSS при дыре в разметке/скриптах переходного web-клиента | [`security.md`](../../security.md) posture SEC-1; `apps/web/next.config.ts` | открыто |
| `web-auth-tokens-localstorage` | Переходный `apps/web/lib/session_store.ts` хранит access/refresh в `localStorage` (Rust shell использует `__Host-` cookies); перевода legacy-клиента на cookie-сессию нет | XSS в legacy-клиенте получает токены и сессию | `apps/web/lib/session_store.ts`; [`token_lifecycle.md`](../security/token_lifecycle.md) | открыто |

---

## Agent / операционные границы

| ID | Суть | Риск / следствие | Источник | Статус |
| --- | --- | --- | --- | --- |
| `agent-secret-boundary` | В репозитории нет ignore-правил/хуков для AI-агентов; секреты лежат в gitignored `local/`, `.env`, `backend/secrets/`. Агент на host shell с правами пользователя технически может их прочитать по прямой инструкции | Agent loop не равен vault: безопасность держится на правилах `agents.md` и дисциплине оператора, а не на техническом барьере | [`security.md`](../../security.md) § Agent secret boundary; [`documents/zed.md`](../zed.md) | остаточный риск |

---

## Закрыто и не тащить обратно как дыру

Краткий якорь, чтобы онбординг и growth не цитировали устаревшее:

| ID | Что закрыто | Где зафиксировано |
| --- | --- | --- |
| `auth-totp-sealed` | TOTP-секреты в БД не plaintext: `v1:<keyId>:<nonce_b64>:<ct_b64>` (XChaCha20-Poly1305, AAD привязан к `user_uuid`), отдельное кольцо `Auth:TotpKeyRing` | [`security.md`](../../security.md) §TOTP at-rest |
| `SEC-1` | Device private keys на web не в plaintext `localStorage` | [`security.md`](../../security.md) posture |
| `SEC-2` | Серверная криптографическая проверка подписи envelope без расшифровки | [`security.md`](../../security.md); [`fscp_v2.md`](../security/fscp_v2.md) |
| `epochSetHash` | Клиент отклоняет key backup при несовпадении commitment | [`security.md`](../../security.md); [`e2e_security.md`](../security/e2e_security.md) |
| `auth-refresh-hashed` | Refresh в БД как `sha256:` | `flora-auth` |
| `fscp-fcs2` | FCS-2 — единственный crypto suite: PQ-гибрид, Double Ratchet, гибридные подписи, 24-словный recovery | [`fscp_v2.md`](../security/fscp_v2.md); [`security.md`](../../security.md) |

> `auth-totp-sealed` — остаточный риск: компрометация БД **вместе** с конфиг-ключом (secret store) снова даёт
> рабочий второй фактор; потеря ключа → ручной сброс 2FA. Это hardening at-rest, не снятие класса угрозы
> «утечка БД + утечка секретов».

---

При эксплуатации с чувствительными данными учитывать открытые и `допущение` строки выше. Disclosure уязвимостей — только по [`security.md`](../../security.md) (не публичные issue).
