# ADR-21 — Crypto suite FCS-2: hybrid PQ, non-NIST AEAD/KDF, v2 migration

- Статус: `accepted`
- Дата: 2026-11-11
- Владелец: архитектор экосистемы совместно с владельцем безопасности и владельцем FSCP
- Amends (частично): [`fscp.md`](../security/fscp.md) §Cryptographic primitives/§Post-quantum/§Crypto suites (v2 roadmap), [`e2e_security.md`](../security/e2e_security.md) §Production crypto specification (v2 formats), [`client_state_envelope.md`](../security/client_state_envelope.md) §4 (web at-rest exception), [`groups_and_organizer.md`](../security/groups_and_organizer.md) §1.1 (group key plan)
- Связанные разделы: [`next_architecture.md`](../../next_architecture.md) §1.1, §2, §8.4; [`status_matrix.md`](../plan/status_matrix.md); [`target_summary.md`](../plan/target_summary.md); [`franking.md`](../security/franking.md)

## Контекст

FSCP v1 (`FCS-1`) заморожен и уже использует зрелый не-NIST стек: `X25519`, `HKDF-SHA-256`, `XChaCha20-Poly1305`, `Ed25519`, `SHA-256`, `Argon2id`. Это хорошая база, но она не закрывает три класса риска:

1. **Политический/экосистемный риск.** AES и Кузнечик привязаны к государственным стандартам и их governance; AES-256 криптографически стоек, но зависимость от одного standardization-центра и аппаратных реализаций остаётся. Кузнечик дополнительно имеет документированную критику структуры S-box и не должен использоваться.
2. **Постквантовый риск.** `Ed25519` и `X25519` ломаются Shor-алгоритмом. Для сообщений главный риск — harvest-now-decrypt-later: записанный сегодня ciphertext может быть расшифрован после появления криптографически значимого квантового компьютера. v1 не является PQ.
3. **Слабое звено вне AEAD.** 12-словная recovery-фраза даёт ~132 бита классически и только ~66 бит против Grover. Media шифруются `AES-GCM`. Safety number использует 256-битный хэш, у которого квантовая collision-стойкость ~85 бит. Группы используют per-recipient RKE, что не масштабируется при добавлении ML-KEM.

При этом нельзя уходить в другую крайность: чистый PQ-KEM без классической компоненты, самодельный AEAD на экзотическом блочном шифре или «свой» комбинер без аудита создают риск больше, чем NIST-стандарт. Политическая независимость достигается не одним алгоритмом, а гибридом, crypto agility, несколькими реализациями и проверяемыми векторами.

## Варианты

| Вариант | Плюсы | Риски |
| --- | --- | --- |
| A. Оставить FCS-1 и добавить только PQ-KEM | Минимальная дельта; v1 wire не трогается | Подписи, recovery и media остаются не-PQ/слабыми; нет suite-ID и agility |
| B. Перейти на NIST-only PQ + AES-GCM везде | Стандарты, аппаратное ускорение, широкая поддержка | Один standardization-центр; AES-GCM nonce-лимиты; WebCrypto-зависимость; нет страховки от lattice-риска |
| C. Экзотический non-NIST блочный шифр + собственный AEAD | Воспринимаемая независимость | Самодельная композиция, отсутствие стандартного AEAD, малый аудит/экосистема; сама по себе не даёт PQ |
| D. Гибрид + agility: non-NIST symmetric, NIST PQ с опциональным консервативным suite | Баланс зрелости, независимости и PQ; несколько реализаций; явные suite ID | Больше wire-размер, major bump v2, стоимость аудита и миграции |

**Почему NIST PQ, а не только non-NIST.** Зрелых, широко аудированных не-NIST PQ-KEM/подписей с поддержкой в Rust/TS сегодня нет. `ML-KEM`/`ML-DSA` — открытые стандарты с публичным криптоанализом; гибрид с `X25519`/`Ed25519` страхует от полного взлома одной компоненты, а `FCS-2C` даёт opt-in выход на FrodoKEM/HQC и SLH-DSA. Отказ от NIST PQ целиком означал бы кратный рост размеров и потерю экосистемы; это осознанный компромисс, а не признание NIST единственным доверенным источником.

Выбран **D**.

## Решение

### 1. Границы действия

- `FCS-1` — текущий v1 wire и текущие backup/media-форматы. Байты v1 **не меняются**; допустимы только security-фиксы, не ломающие wire.
- `FCS-2` — целевой suite для **v2 major bump** и новых форматов backup/media. Он не включается в v1 и не становится «тихим» fallback.
- `FCS-2C` — опциональный консервативный suite для сценариев, где важнее устойчивость к допущениям, чем размер/скорость. Он не является default и включается только после аудита.
- Любая смена suite — только новым ADR или superseding ADR; `accepted` ADR не редактируется.

### 2. FCS-2 (основной suite v2)

| Область | FCS-1 (v1, current) | FCS-2 (v2, target) |
| --- | --- | --- |
| AEAD сообщений и RKE | `XChaCha20-Poly1305` (256-bit key, 192-bit nonce) | без изменений: `XChaCha20-Poly1305` |
| Key agreement 1:1 | `X25519` + `HKDF-SHA-256` | гибрид `X25519 + ML-KEM-768` (FIPS 203) + `HKDF-SHA-256` |
| Подпись envelope | `Ed25519` | гибрид `Ed25519 + ML-DSA-65` (FIPS 204) |
| Долгоживущая identity | `Ed25519` | `Ed25519 + ML-DSA-65`; опционально `Ed25519 + SLH-DSA-128s` |
| Hash wire | `SHA-256` | `SHA-256`; safety number — `SHA-512` |
| Hash внутренний | `SHA-256`/`BLAKE2b` (fingerprint) | `BLAKE3` для Merkle tree/key transparency; wire transcript — `SHA-256` до нового suite ID |
| KDF | `HKDF-SHA-256`; `Argon2id` | без изменений |
| MAC/franking | `HMAC-SHA-256` | без изменений; внутри допускается `BLAKE3 keyed` |
| Password/recovery KDF | `Argon2id` | без изменений; параметры не снижать |
| Recovery phrase | 12 слов (~132 бита) | **24 слова / 256 бит** для новых backup; 12-словные v1 читаются |
| Media | `AES-GCM` descriptor | `XChaCha20-Poly1305` + chunked STREAM, per-file key |
| Локальный storage native | `XChaCha20-Poly1305` | без изменений |
| Локальный storage web | `AES-256-GCM` (WebCrypto) | без изменений; единственное at-rest исключение |
| Группы | per-recipient RKE | sender keys (малые группы) / MLS (большие) + hybrid KEM; per-recipient ML-KEM не использовать |
| Random | OS CSPRNG / WebCrypto | без изменений |

### 3. FCS-2C (опциональный консервативный suite)

- KEM: `X25519 + FrodoKEM-976` или `X25519 + HQC-128` (code-based допущение вместо lattice).
- Подпись identity: `Ed25519 + SLH-DSA-128s` (hash-based; ~7.8 KB, медленная подпись).
- Hash: `BLAKE3-512` или `SHA-512`.
- Suite не является default: FrodoKEM-976 даёт ~15.6 KB public key и ~15.7 KB ciphertext, HQC-128 — ~2.2 KB/4.5 KB; SLH-DSA замедляет подпись. Использовать только для долгоживущих артефактов, key transparency и сценариев с явным требованием, после внешнего аудита.

### 4. Нормативные правила

1. **Гибрид обязателен.** В v2 не допускается чистый PQ-KEM или чистая PQ-подпись без классической компоненты; не допускается классика без PQ. Обе компоненты проверяются, отказ любой — отказ операции.
2. **Downgrade запрещён.** v2-клиент отклоняет v1-конверт для **новых** сообщений; v1-история остаётся читаемой. Смена suite фиксируется в подписанном transcript.
3. **Suite ID — часть wire.** v2 envelope несёт `cryptoSuite` (wire JSON) либо явные `kemId`/`sigId`/`aeadId`/`hashId`. Неизвестный suite — fail closed; неизвестная minor-версия — read-only.
4. **AES-GCM — только web at-rest.** `AES-256-GCM` допускается только в `ClientStateEnvelope` на web через WebCrypto с non-extractable `CryptoKey`. На wire, в media и в backup v2 — `XChaCha20-Poly1305`; legacy v1 media `AES-GCM` descriptor — read-only.
5. **Кузнечик не используется.** 128-битный блок, S-box с документированной критикой, привязка к GOST; нет причин добавлять его в suite.
6. **Экзотические блочные шифры без стандартного AEAD не вводятся на wire.** Если нужен «независимый» at-rest вариант, он оформляется отдельным suite с опубликованной композицией, векторами и аудитом; wire остаётся на `XChaCha20-Poly1305`.
7. **Recovery.** Новые backup используют 24 слова / 256 бит; 12-словные v1-backup читаются, upgrade — при следующей ротации. Сервер не хранит verifier recovery-фразы.
8. **Safety number.** v2 включает классический и PQ public keys, hash — `SHA-512` или `BLAKE3-512`; смена identity key epoch сбрасывает verified state.
9. **Media.** v2 descriptor: `XChaCha20-Poly1305` STREAM, per-file key, chunk authentication; v1 `AES-GCM` descriptor читается, новые media — только v2.
10. **Группы.** До включения PQ в группах вводится sender key (малые группы) или MLS (большие). Per-recipient ML-KEM в групповом конверте запрещён как default: 128 участников × ~1.2 KB RKE не помещаются в текущий лимит.
11. **Random.** Только OS CSPRNG / WebCrypto; `fscp-client` не читает ambient RNG (INV-25).
12. **Реализации.** Для каждого примитива — минимум две независимые реализации и differential/negative-тесты; для ML-KEM/ML-DSA — FIPS 203/204 KAT + Wycheproof + собственные transcript-векторы.

### 5. Миграция

1. **v1.1** — one-time pre-keys (X25519), без смены wire v1; PQ ещё нет.
2. **v2** — `X25519 + ML-KEM-768` в handshake, `Ed25519 + ML-DSA-65` в envelope, `cryptoSuite` ID, 24-словная recovery, `XChaCha` media, `SHA-512` safety number; v1 read-only.
3. **v2.1** — PQ ratchet (Signal SPQR/triple ratchet или эквивалент после стабилизации), PQ-укрепление sender keys/MLS, key transparency с PQ-safe Merkle tree.
4. **v3** — опциональный `FCS-2C`, если появится подтверждённый риск lattice-допущения или governance-триггер.
5. **Форматы.** 24-словная recovery и `XChaCha` media получают новые `backupFormatVersion`/`recoveryFormatVersion`/media descriptor `version`; v1 читается, новые записи — только v2. `messageEnvelopeVersion=2` — отдельно; `ClientStateEnvelope` остаётся per-platform (web AES-GCM at-rest / native XChaCha).
6. **Payloads.** `UserDeviceKey` v2 добавляет `mlKemEncapsulationKey` и `mlDsaPublicKey`; `UserE2EKeyBackup`/`UserE2ERecoveryBackup` v2 содержат PQ private keys; лимиты backup (2 MiB) пересматриваются на v2-векторах; v1-поля читаются.

### 6. Гейты

- KAT FIPS 203/204 + гибридные transcript-векторы (TS/Rust/независимая реализация).
- Негативы: implicit rejection ML-KEM, подмена `ct`/`pk`, downgrade suite, несовпадение подписи одной из компонент, cross-profile/cross-account envelope swap.
- Differential: `X25519+ML-KEM-768` и `Ed25519+ML-DSA-65` в TS и Rust дают одинаковые байты/результаты.
- Внешний аудит: гибридный комбинер, ratchet, композиция подписи, key backup, recovery-flow.
- Canary: decrypt-failure rate, security events, rollback-флаг; откат — только на предыдущий **v2** suite, не на v1 для новых сообщений.
- Бюджеты размеров: 1:1 envelope с ML-KEM/ML-DSA укладывается в 64 KiB; RKE — в 8 KiB; groups — только sender keys/MLS.

## Последствия

**Что становится проще.**

- Появляется явный ответ на harvest-now-decrypt-later и на политический single point: гибрид + agility + несколько реализаций.
- v2 получает формальный suite ID и запрет downgrade; аудит и CI могут проверять конкретную матрицу, а не prose.
- 24-словная recovery и `SHA-512` safety number закрывают слабые места вне AEAD.

**Что дороже.**

- v2 wire больше: ML-KEM-768 (~1.2 KB pk/ct), ML-DSA-65 (~3.3 KB sig, ~2 KB pk); группы требуют отдельного sender-key/MLS дизайна.
- WebCrypto не умеет ML-KEM/ML-DSA: PQ-часть идёт через wasm, растёт размер и требования к constant-time.
- Нужны новые векторы, внешний аудит и миграция backup/media; 24 слова меняют UX recovery.
- Password backup остаётся ограничен энтропией пароля; 24-словная recovery — основной PQ-strong путь восстановления.
- `AES-256-GCM` остаётся только web at-rest; это надо явно документировать, чтобы не спутали с wire-исключением.

**Что не делаем.**

- Не вводим чистый PQ без классики и классику без PQ в v2.
- Не используем AES-GCM на wire и в media v2.
- Не используем Кузнечик.
- Не вводим экзотический блочный шифр без стандартного AEAD на wire.
- Не заменяем `SHA-256` на wire без suite ID; `BLAKE3` — сначала внутри.
- Не оставляем 12-словную recovery для новых backup и не используем `SHA-256` для safety number в v2.

## Пересмотр

Триггеры: (1) практическая атака или деградация `ML-KEM-768`/`ML-DSA-65`; (2) стандартизация PQ ratchet/MLS с PQ ciphersuite; (3) результаты внешнего аудита комбинера/ratchet; (4) изменение governance-риска NIST или WebCrypto PQ-поддержки; (5) второй потребитель, которому нужен `FCS-2C`. Дата пересмотра — 2027-11-11 или после v2 security review, что наступит раньше.
