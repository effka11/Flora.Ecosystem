# Политика безопасности Flora Ecosystem (Security Policy)

## Сообщение об уязвимостях (Reporting)

**Пожалуйста, не открывайте публичные GitHub Issue по уязвимостям.** Используйте ответственное
раскрытие (responsible disclosure):

> Направляйте отчёт приватно на **flora.dev.hub@gmail.com** с темой `[SECURITY]`.

Включите в отчёт: описание, шаги воспроизведения (proof of concept), затронутые компоненты и
предполагаемое воздействие. Мы стараемся ответить в разумные сроки и согласовать дату публикации
исправления. Не эксплуатируйте уязвимость на чужих данных и не публикуйте детали до выпуска фикса.

---

## Экстренные security-фиксы при двойном сопровождении

Действует на время сосуществования TS- и Rust-клиентов FSCP. Нормативная спека —
[`documents/security/fscp_v2.md`](documents/security/fscp_v2.md).

- **Обычный путь:** security-фикс сначала в Rust + новый вектор, затем backport TS. TS-only
  крипто-изменение блокируется CI.
- **Emergency:** TS-hotfix разрешён, если уязвимость эксплуатируется или production TS затронут,
  а Rust ETA > 48 часов. Условия: approval security owner + incident ticket; минимальный патч без
  wire-изменений; Rust-вектор и parity-тест — ≤ 5 рабочих дней; Rust-фикс — ≤ 14 дней;
  CI-исключение timeboxed и tracked; post-incident review.
- **Запрещено:** TS-only изменение wire/крипто без вектора; скрытый backport; снятие freeze без отдельного решения.

---

## Что уже реализовано (Security posture)

В рамках подготовки к публичному релизу закрыты release-blocking проблемы:

- **Секреты:** удалены из репозитория и истории; конфигурация — через gitignored-файлы и переменные
  окружения; в репозитории только example-шаблоны с плейсхолдерами.
- **JWT:** убран дефолтный секрет; **fail-fast** при отсутствии или слабости `Jwt:Secret`
  (минимальная длина/энтропия проверяются при старте).
- **Аутентификация:** enforcement **2FA (TOTP)** на логине и step-up; управление 2FA (`/api/auth/me/2fa/setup|enable`, `DELETE /api/auth/me/2fa`); **per-account login lockout**
  (блокировка после серии неудачных попыток, включая неверный TOTP); **timing-safe** сравнение кодов верификации
  (`CryptographicOperations.FixedTimeEquals`). Password reset в той же транзакции сбрасывает `two_factor_secret`/`two_factor_enabled`, поэтому клон TOTP-секрета не переживает сброс пароля.
  **DPoP-bound access-токен** (`cnf.jkt`) проходит слой аутентификации только с проверенным proof того же ключа (`VerifiedDpopJkt`, его кладёт `enforce_dpop` native listener-а); shell-listener bound-токен отклоняет — украденный native-токен не обходит привязку к ключу устройства.
- **Rate limiting:** `UseRateLimiter` + политики на login/register/verify/refresh/account-sensitive/
  write/upload; партиционирование по IP (через `X-Forwarded-For`) и по субъекту JWT.
- **Авторизация:** закрыт IDOR приватных сообществ; повторная аутентификация на удалении аккаунта;
  ограничен доступ к gRPC auth; `ValidateToken` не возвращает все claims; публичная отдача аватара
  заблокированного аккаунта скрыта (как его `avatarUuid` в профиле).
- **Загрузки:** аватары проходят magic-byte валидацию, бюджет пикселей (anti-decompression-bomb) и
  переэнкод; сужены MIME-типы музыки; у ffmpeg/ffprobe — wall-clock timeout и лимиты ресурсов.
- **Web:** security-заголовки (CSP, HSTS, X-Frame-Options, X-Content-Type-Options, Referrer-Policy,
  Permissions-Policy); `NEXT_PUBLIC_DEV_AUTO_AUTH` и dev-байпассы выключаются в production-сборке;
  `DeveloperExceptionPage` — только в Development.
- **FSCP (SEC-2, errata-5):** сервер криптографически проверяет Ed25519-подпись конверта
  (`fscp_core::verify_envelope_signature`) на send-пути после структурного валидатора формы —
  defense-in-depth, без расшифровки содержимого. Норма: [`documents/security/fscp.md`](documents/security/fscp.md)
  §Server-side validation (Algorithm C шаг 12). Клиентская верификация при decrypt сохраняется.
- **FSCP web device keys (SEC-1):** приватные ключи device profile на вебе **не** хранятся plaintext
  в `localStorage`. At-rest: AES-GCM ciphertext в IndexedDB (`flora-fscp-vault`) под
  неэкспортируемым WebCrypto wrap-ключом (`extractable: false`); one-shot миграция с LS.
  Реализация: [`apps/web/lib/fscp/sealed_vault.ts`](apps/web/lib/fscp/sealed_vault.ts),
  [`apps/web/lib/fscp/storage.ts`](apps/web/lib/fscp/storage.ts).
  **Остаточный риск:** при живом XSS злоумышленник всё ещё может вызвать decrypt / адаптер, пока
  вкладка открыта — это hardening at-rest, не XSS-proof. Вытеснение IndexedDB браузером →
  восстановление через password/recovery backup. Ужесточение CSP (`unsafe-inline`) — отдельный
  hardening-проход.
- **FSCP key backup (`epochSetHash`):** после decrypt password/recovery backup клиент пересчитывает
  `epochSetHash` и отклоняет backup при несовпадении с outer metadata.
  Реализация: [`products/fscp`](products/fscp) + Web-копия
  [`apps/web/lib/fscp/key_backup.ts`](apps/web/lib/fscp/key_backup.ts).
- **Auth TOTP at-rest (`auth-totp-sealed`):** `user_accounts.two_factor_secret` не хранится base32
  открытым текстом. Формат `v1:<keyId>:<nonce_b64>:<ct_b64>` (XChaCha20-Poly1305), AAD привязан к
  `user_uuid`, ключ — отдельное кольцо `Auth:TotpKeyRing` в том же secret store, что `Jwt:Secret`.
  Реализация: [`products/flora_social/crates/modules/flora_auth`](products/flora_social/crates/modules/flora_auth)
  (`infrastructure/totp_at_rest.rs`, `application/totp_reseal.rs`). Production без `Auth:TotpKeyRing`
  не стартует; development остаётся plaintext (эфемерный `Jwt:Secret` не может быть стабильным ключом).
  **Остаточный риск:** компрометация БД вместе с конфиг-ключом → клонирование 2FA; потеря ключа →
  2FA недоступна до точечного сброса (см. runbook ниже).

---

## Runbook: TOTP at-rest

Область действия — Production-развёртывание, где Auth обслуживает Rust-модуль (`Auth:ServeNative=true`).
Development без `Auth:TotpKeyRing` работает в plaintext-режиме; проверочный SQL на dev-БД не применяется.

**Pre-flight (до деплоя):** ожидаем `sealed = 0`.

```sql
SELECT count(*) FILTER (WHERE two_factor_secret IS NOT NULL AND two_factor_secret <> ''
                          AND two_factor_secret NOT LIKE 'v1:%') AS plaintext,
       count(*) FILTER (WHERE two_factor_secret LIKE 'v1:%')       AS sealed
FROM flora_core.user_accounts;
```

**Раскатка:**

1. Доставить ключ на сервер: `Auth__TotpKeyRing__ActiveKeyId`, `Auth__TotpKeyRing__KeyIds__0`,
   `Auth__TotpKeyRing__Key__<id>` в systemd-юнит flora-api **или** gitignored
   `appsettings.Production.json` в `FLORA_CONFIG_DIR`. `scripts/deploy_flora_api.ps1` копирует только
   `backend/appsettings.json` — ключ доставляется отдельным шагом, из secret store.
2. Задеплоить бинарь. Без ключа старт намеренно падает (fail-fast).
3. Наблюдать лог `flora_auth::totp_reseal` (только счётчики), повторять SQL до `plaintext = 0`.

**Ротация ключа:**

1. Добавить новый `keyId` в `Auth:TotpKeyRing:KeyIds`, прописать его ключ, сделать активным
   (`ActiveKeyId`). Старый ключ остаётся в кольце для расшифровки.
2. Дождаться прохода ротации (`resealed` в логе) — воркер перепечатывает строки старого id под активный.
3. Гейт вывода старого ключа — `count = 0` для его id:

```sql
SELECT split_part(two_factor_secret, ':', 2) AS key_id, count(*)
FROM flora_core.user_accounts
WHERE two_factor_secret LIKE 'v1:%'
GROUP BY 1;
```

4. Только после `count = 0` удалить старый key id из `Auth:TotpKeyRing`.

**Откат — только вперёд.** После первой `v1:`-строки старый бинарь её не прочитает, и 2FA-вход сломается.
Окно безопасного отката кода — до первого sealed-ряда; после — только restore БД либо новый код.

**Потеря ключа:** 2FA-вход недоступен. Восстановить ключ из бэкапа secret store, иначе точечный сброс:

```sql
UPDATE flora_core.user_accounts
SET two_factor_secret = NULL, two_factor_enabled = false, updated_at = now()
WHERE user_uuid = $1;
```

Доступ возвращается, пользователь проходит повторный enrolment.

---

## Открытые известные проблемы и допущения

Это не техдолг и не список «багов на потом», а **осознанно открытые** security-проблемы и
by-design допущения текущей версии. Полный реестр (со ссылками на профильные документы) —
[`documents/known/security.md`](documents/known/security.md).

Кратко (часто цитируемое):

1. **Двойной FSCP-стек на Web** (`fscp-web-fork`) — `apps/web/lib/fscp` vs Rust/TS SoT
   (`products/fscp`, `products/flora_client`, `@flora/fscp`).
2. **SEC-1 остаточный XSS** (`fscp-vault-xss`) — sealed vault закрывает at-rest plaintext в
   `localStorage`, но не живой XSS в открытой вкладке.
3. **Метка «Официальная» APK без SHA** (`mobile-apk-official-no-sha`) — сверка только
   `version` + `versionCode` с каталогом канала.
4. **CSP переходных Next.js-клиентов** (`web-csp-unsafe-inline`) — `unsafe-inline` в script/style.
5. **Agent secret boundary** (`agent-secret-boundary`) — нет технического барьера для AI-агентов
   на host shell; секреты защищены только правилами и `local/`.

Эксплуатация с чувствительными данными должна учитывать реестр целиком.

---

## Agent secret boundary

**Летальная триада** = приватные данные + недоверенный контент + внешние действия в одном agent loop.
В этом репозитории нет ignore-файлов и хуков для AI-агентов: граница секретов держится на правилах
[`agents.md`](agents.md) и дисциплине оператора. Секреты хранятся только в gitignored `local/`,
`.env`, `backend/secrets/` и secret store; в репозиторий и логи не попадают.

### Правила для агента

- Не читать и не дампить секреты из `local/` / `.env` / `backend/secrets` через Agent.
- JWT и signing seeds — только user-run скрипты (`scripts/ensure_*`).
- Агентский terminal на Windows работает в host shell без OS-песочницы с правами пользователя.
- Zed скрывает secret-пути из индекса (`file_scan_exclusions`) и запрещает правку в user
  `tool_permissions`; это слабее технического барьера.

### Остаточный риск

1. Известный путь секрета всё ещё можно прочитать по прямой инструкции агента.
2. Obfuscation **без** secret-маркера в argv (encode / env-indirection).
3. Секрет **открыт во вкладке** → buffer bypass.
4. User Terminal **вне** агента.
5. Cloud agents / внешние IDE (Zed — см. [`documents/zed.md`](documents/zed.md)).
6. Секреты, уже попавшие в чат/логи агента.

Секреты и JWT: только user-run терминал (`scripts/ensure_shared_dev_jwt.ps1` и т.п.), не через Agent.

---

## Поддерживаемые версии (Supported Versions)

Проект находится в стадии активной разработки (MVP). Безопасностные исправления выпускаются для
актуальной ветки `main`. Гарантий поддержки старых тегов/форков нет.

---

Контакт по вопросам безопасности: **flora.dev.hub@gmail.com**.
Коммерческие лицензии на Flora Ecosystem и гарантии: **Egor Ozerskikh — e.ozerskikh@gmail.com**
(см. [`license_commercial.md`](license_commercial.md)).
