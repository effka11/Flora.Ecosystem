# Ревью FCS-2 и FSCP v2

**Дата:** 2026-11-27
**Объект:** [`ADR-21`](adr/adr_21_crypto_suite_pq_migration.md), [`ADR-26`](adr/adr_26_fcs2_only_cutover.md), [`fscp_v2.md`](security/fscp_v2.md), [`fcs2_decision_record.md`](plan/fcs2_decision_record.md), [`implementation_plan.md`](plan/implementation_plan.md) §10A, v2-разделы [`e2e_security.md`](security/e2e_security.md).
**Статус (historical log; current status — plan revision 21 (Findings ledger M1–M8, M39–M58)):** ревью завершено; revision 2026-11-27 применён; **independent re-review 2026-11-27 выполнен — §10; revision 3 (§11): R1–R19 closed; revision 4 (§12): findings applied (D26–D30); revision 5 (§13): M1–M15 applied; fresh independent review 2026-11-27 (revision 7, §16): R20–R27 closed — D31–D34, R23–R26 patches; revision 8 (§17): S1–S7 applied — device-bundle preimage, `POST epochs` v2 field set, per-v2-epoch watermark (D35), canonical Unicode, media block, self-copy count, `unlock-complete.v2` domain; revision 9 (§18): R28–R37 applied — D36 epoch binding/safety number, D37 replay/freshness, D38 identity key storage, D39 nullable `previewKey`; `FCS2-G0` closed 2026-11-27 (role-owner D47) after revision 12/13 + final independent re-review; G1/G2 open. **Historical: the r13 closure was re-opened by D53 and re-closed 2026-11-28 at revision 21 — §29; ledger M1–M8, M39–M58 all verified.**
**Вердикт:** FCS-2 как suite целостен; криптографического дефекта композиции не найдено; ADR-21/ADR-26 синхронизированы D24/D25. FSCP v2 revision 3 закрыл R1–R19 (R12 — D18 revision 3); **revision 4 применил D26–D30; revision 5 применил M1–M15; revision 6 применил B1–B5/M5–M8; fresh review 2026-11-27 нашёл R20–R27 и revision 7 закрыл их; revision 8 закрыл S1–S7; revision 9 закрыл R28–R37; `FCS2-G0` закрыт 2026-11-27 (role-owner D47) после revision 12/13 и final independent re-review (historical; closure re-opened by D53 — §24/§25/§26; re-closed 2026-11-28 at revision 21 — §29); G1/G2 open.** B9/MA6/m1 закрыты в revision 3 (R1/R7/R8/R18, R13, R16).

---

## 1. Объём проверки

| Артефакт | Что смотрели |
| --- | --- |
| [`ADR-21`](adr/adr_21_crypto_suite_pq_migration.md) | suite FCS-2, гибрид, KDF/AEAD/подписи, recovery/media/группы, гейты, совместимость с ADR-26 |
| [`fscp_v2.md`](security/fscp_v2.md) | identities/device bundle, PQXDH, Double Ratchet, DM wire, серверная валидация, canonical/AAD, safety number, backup/recovery/D2D, media, groups, organizer, preview, franking, errors, vectors |
| [`fcs2_decision_record.md`](plan/fcs2_decision_record.md) | D1–D23, data-loss acceptance, error contract, P7 sync, gates, open items |
| [`implementation_plan.md`](plan/implementation_plan.md) §10A | задачи FCS2-0…7b, зависимости, gates, evidence, residual |
| [`e2e_security.md`](security/e2e_security.md) | v2 identity/index, approve v2, D2D v2, `POST epochs` exception, v1 historical sections |
| [`fscp_v1_historical.md`](security/fscp_v1_historical.md) | frozen v1 archive, cutover boundary |

Проверялись только документы и план; реализация FCS-2 ещё не начата. Кодовые гейты не запускались.

---

## 2. Блокеры (до `FCS2-G0` / до `FCS2-2`)

### B1 — Preimage подписи задан противоречиво

**Факт.** §6.4 задаёт подпись конверта как `Ed25519.sign(..., UTF8("flora.messaging.envelope-signature.v2 | " + canonical))`. §8 вводит общее правило «Подписываемый объект для каждого домена — `canonicalJson(объект без поля подписи)`» и перечисляет signature-домены, то есть без доменного префикса. §3.2 (device bundle/account binding), §10.4 (D2D), §12.2 (group), §13 (organizer), §14 (preview), §15 (receipt) называют домены, но не задают preimage. §15 `receiptPayload` уже сам начинается с домена, поэтому второй префикс даст другие байты.

**Почему блокер.** Rust и независимый Python harness могут подписать разные байты; golden-векторы нельзя заморозить; внешний аудит композиции подписи не сможет подтвердить контракт.

**Закрыть.** Одно нормативное правило в §8, например `sigPreimage(domain, canonical) = UTF8(domain + " | " + canonical)` для всех canonical-JSON объектов; для `approve`/`receipt` — готовый pipe-payload без второго префикса. Сослаться на это правило из §3.2/§6.4/§10.4/§12.2/§13/§14/§15. Добавить по одному вектору на объект и негатив «домен подменён».

### B2 — PQXDH без OPK не задаёт точный IKM

**Факт.** §4.2: `ss_x25519 = DH1 || DH2 || DH3 || DH4`, при этом `DH4 = X25519(EK_A, OPK_DH_B) # если OPK выдан`. Не сказано, что происходит с `DH4`, если OPK не выдан: компонент опускается или заменяется 32 нулевыми байтами. §4.4 использует `lp(OPK_DH_B или empty)`, §4.3 — `Encaps(SPK_KEM_B)` при отсутствии OPK.

**Почему блокер.** `IKM` входит в `HKDF`; разная длина/содержимое `ss_x25519` даёт разный `SK`, и handshake не сходится. Вектор `fscp_v2_pqxdh_transcript` без OPK невозможно воспроизвести однозначно.

**Закрыть.** Зафиксировать: при `oneTimePreKeyId = null` `IKM = DH1 || DH2 || DH3`, `DH4` отсутствует; transcript использует `lp(empty)` и `lp(SPK_KEM_B)`. Добавить позитивные векторы для обоих случаев (OPK есть / OPK нет) и негатив на подмену `SPK_KEM_B`/`OPK_KEM_B`.

### B3 — Нет явного reject для all-zero X25519 / low-order точек

**Факт.** §2 требует проверять обе компоненты гибрида и отказывать при отказе любой. §4.5 строит `SK = HKDF(salt=0^32, IKM = ss_x25519 || ss_mlkem, ...)`, но не требует отвергать all-zero результат `X25519` и non-canonical public keys.

**Почему блокер.** Классическая компонента гибрида должна сохранять стойкость и при атаке на PQ-часть. Без проверки low-order/invalid-curve атакующий может навязать вырожденный `ss_x25519` и ослабить комбинер; это противоречит заявленному «обе компоненты проверяются».

**Закрыть.** Добавить в §2/§4 обязательный reject all-zero `X25519` output и non-canonical public keys до `HKDF`; записать это как negative vector; отметить constant-time проверку в `FCS2-2`.

### B4 — Bundle не привязан к полям envelope

**Факт.** §7 шаг 10 проверяет `senderDeviceKeyBundle` по §3.2 и `accountIdentity` против `KeyEpochPublicIdentity`. §7 шаг 13 проверяет `senderSigningPublicKey` против registry и bundle против registry. Нет требования `bundle.userUuid/deviceUuid/keyEpochId` равны полям envelope и `bundle.signingEd25519/MlDsa65` равны `senderSigningPublicKey` envelope. В §6.5 клиентская проверка тоже не требует этого равенства.

**Почему блокер.** Валидный bundle другого active-устройства или другой epoch можно приложить к конверту, подписанному этим устройством. Сервер увидит валидный bundle и валидную подпись, но клиент может связать не те pre-key/identity; это ломает account-identity binding и создаёт confused-deputy сценарий.

**Закрыть.** В §7 и §6.5 добавить точные равенства: `bundle.userUuid == senderUserUuid`, `bundle.deviceUuid == senderDeviceUuid`, `bundle.keyEpochId == keyEpochId`, `bundle.signingEd25519/ML-DSA == senderSigningPublicKey`. Добавить негатив «валидный bundle устройства B приложен к конверту устройства A».

### B5 — Инициатор не обязан проверять bundle получателя

**Факт.** §4 перечисляет публичные входы B (`IK_DH_B`, `IK_SIG_B`, `SPK_*`, `OPK_*`), но не содержит шага «A получает `UserDeviceKey` B и проверяет его по §3.2 до Encaps». §3.2 требует обе подписи, §6.5 описывает только проверки получателя.

**Почему блокер.** Активный сервер может подменить B's signed pre-key/OPK и провести unknown-key-share/MITM; safety number обнаружит это позже и только при OOB-сверке. Handshake должен падать до отправки, а не после.

**Закрыть.** Добавить в §4 шаг 0: A получает bundle B, проверяет device signature, account-identity binding, epoch, registry/TOFU, и только затем Encaps. Определить поведение при отсутствии registry-записи и key-change warning. Добавить негатив «подменённый `SPK_KEM_B`/`signedPreKey` до handshake».

### B6 — Лимит active devices конфликтует с лимитом recipients (M2, closed D20: 16/32)

**Факт.** §3.3: active devices на `(userUuid, keyEpochId)` ≤ 32. §7 шаг 8: `recipients` 1…32, «send не деградирует молча». §6.3: self-copy для остальных active-устройств отправителя обязателен; собственное устройство может отсутствовать. Для sender с 32 устройствами и receiver с 2 устройствами нужно 31 self-copy + 2 receiver = 33 записи.

**Почему блокер.** Спека одновременно требует ≤32 recipients и не разрешает молча деградировать. Реализация вынуждена либо уронить send, либо выбросить self-copy, что нарушает одно из требований. Это не «дыра реализации», а незакрытое продуктовое решение (в плане уже помечено как M2).

**Закрыто 2026-11-27 (D20).** Active devices — **16**, recipients — **32**; максимум `(16 - 1) + 16 = 31`, валидная пара под лимитами всегда помещается в 32. Overflow `(senderDevices - 1) + receiverDevices > 32` отклоняется `400` `messaging.e2e.wire.recipients_limit_exceeded`; self-copy не выбрасывается. M2 closed.

### B7 — Pre-key расходуется до проверки подписи

**Факт.** §7 шаг 10: one-time pre-key в состоянии `reserved` «переводится в `consumed` принятым send». §7 шаг 14: `verify_envelope_signature_v2`. Нумерованный порядок ставит переход состояния до проверки подписи; §3.3 требует at-most-once.

**Почему блокер.** Неаутентифицированный отправитель может прислать конверт с валидной формой, но невалидной подписью, и сжечь reserved OPK жертвы. Повторение исчерпывает пул и блокирует легитимные handshake — DoS на получателя.

**Закрыть.** Проверять bundle/account/signature до любого изменения pre-key state; `reserved → consumed` выполнять в одной транзакции с принятым и сохранённым send. Добавить негатив «invalid signature не расходует OPK» и тест конкурентной выдачи.

### B8 — Backup/recovery допускает rollback revision

**Факт.** §10.1 использует CAS по `backupRevision`, §10.2 — `recoveryRevision`; §10.3 `GET` возвращает сохранённый opaque-объект. Клиентского правила «отклонить backup с revision ниже уже известного» нет; серверная монотонность описана только для записи.

**Почему блокер.** Скомпрометированный/злонамеренный сервер может отдать старый валидный backup с корректным AAD и hash. Клиент примет его и перезапишет новые ключи/сессии, потеряв данные. Recovery-фраза и key backup — основной путь восстановления, поэтому rollback здесь критичен.

**Закрыть.** Клиент хранит максимальные `backupRevision`/`recoveryRevision`/`epochSetRevision` и отклоняет меньшие; сервер не отдаёт объект с revision ниже сохранённого. Определить поведение после переустановки (нет локального pin) и добавить negative test.

### B9 — Exact-byte closure неполон

**Факт.** План перечисляет часть closure, но в спеке остаются неоднозначности:

- даты: §6.1/§6.2/§8/§10/§13/§14/§15 используют «ISO-8601 UTC» без точного формата (доли секунды, `Z` vs `+00:00`, padding);
- `accountIdentity.signature` §3.2 перечисляет payload как `{identityDhPublicKey, signingEd25519PublicKey, ...}`, а поля bundle называются `identityDhPublicKeyBase64Url`, `signingEd25519PublicKeyBase64Url`, ...; точные JSON-ключи payload не заданы;
- §6.2 padding описан как «тот же принцип, что v1», §14 preview buckets 128/256/512/768 B — без алгоритма `padPlaintextJsonV2` (имя поля, символ, границы, подсчёт UTF-8 байт);
- `saltBase64Url` не имеет длины; Argon2id output length/version не заданы; HKDF salt length не задана;
- 24-словная recovery: нормализация мнемоники (NFKD, пробелы, checksum) и нормализация пароля не перенесены из v1 в v2;
- ML-DSA-65: deterministic vs hedged signing не зафиксирован, а это влияет на векторы;
- D2D AAD: `transferredKeyEpochIds` — JSON-массив или список через запятую, не задано;
- `epochSetHash` §10.1 и v1 commitment в `e2e_security.md` используют разные preimage (`schema`/`primaryKeyEpochId`).

**Почему блокер.** Это байты, которые входят в подпись, AAD или KDF. Разные реализации дадут разные результаты; vectors и аудит не закроются.

**Закрыть.** Добавить exact-byte таблицу/annex: формат дат, точные ключи account-binding payload, алгоритм padding для body/preview, длины salt/key/output, Argon2 version, нормализацию мнемоники/пароля, ML-DSA determinism, форму `transferredKeyEpochIds`, единый `epochSetHash` preimage. На каждый пункт — golden vector.

### B10 — Cutover bootstrap не определяет первый v2 device и полный bundle

**Факт.** §3.5 требует `newDeviceKeyId`, `newEpochAccountIdentityMlDsa65PublicKeyBase64Url` и hybrid-подписи, но не требует полного `UserDeviceKey` v2 bundle. §3.4 говорит, что новое устройство становится `active` только по approve другого active-устройства той же epoch. У existing v1 account нет active v2 устройства. Правило «первое v2-устройство bootstrap-запроса становится active» отсутствует.

**Почему блокер.** Либо bootstrap не может завершиться, либо реализация изобретёт неописанный auto-active путь. Это security-sensitive FSM-переход, и он должен быть нормативным до кода.

**Закрыть.** Зафиксировать: bootstrap-запрос несёт полный v2 `UserDeviceKey` bundle (или отдельный pending-enroll + approve); первое устройство new v2 epoch становится `active` только в рамках one-time bootstrap и только после проверки bundle/identity; последующие — pending/approve. Обновить `e2e_security.md` §`POST epochs`, добавить negative tests (повтор, вторая epoch, v1 identity, неверная подпись) и security review FSM.

### B12 — Статус G0 был противоречив между record и планом (синхронизирован в этом проходе)

**Факт (до правки).** [`fcs2_decision_record.md`](plan/fcs2_decision_record.md) в статусе писал «exact-byte closure and cutover bootstrap spec open». [`implementation_plan.md`](plan/implementation_plan.md) §10A одновременно писал «2026-11-27 reviser pass: §3.5 cutover bootstrap ... applied» и «open: cutover bootstrap (`FCS2-1a`)»; блок `FCS2-G0` в конце §10A.4 снова перечислял `FCS2-1a` как open.

**Почему блокер.** Непонятно, закрыт ли `FCS2-1a` и можно ли переходить к `FCS2-2`. Это gate-статус, а не редакционная мелочь.

**Статус после правки 2026-11-27.** План §10A и record синхронизированы: §3.5/`newDeviceKeyBundle` и first-device rule (D21) записаны, B10 закрыт; `FCS2-1b` applied; D20 закрывает M2 (16/32). B12 закрыт в §8.

**Закрыть.** `FCS2-1b` фиксирует в record: что applied, что осталось open (B1–B5/B7–B10, M2), и ссылается на `FCS2-G0` evidence. До этого G0 не объявляется.

---

## 3. Majors

### MA1 — `compromised_local` DoS остаётся в v2

**Факт.** §5.3: `FSCP_V2_DECRYPT_COMPROMISE_THRESHOLD = 3` подряд `key_mismatch_suspect` → `compromised_local`; §16 повторяет категории. В v1 review finding #3 это уже было; план `FCS2-1` требует fix или recorded acceptance, но в v2 спека сохраняет прежнее поведение без acceptance.

**Почему major.** Собеседник тремя мусорными сообщениями останавливает исходящие жертвы до re-handshake. Это DoS, а не компрометация.

**Закрыть.** Либо recorded acceptance с owner/date и UX, либо ограничить quarantine одним sender/session и не блокировать остальные исходящие. Добавить тест.

### MA2 — KAT допускает «recorded exception»

**Факт.** `FCS2-2` в плане: «KAT FIPS 203/204 + Wycheproof/negative corpus (или recorded exception с owner/date)».

**Почему major.** KAT для ML-KEM/ML-DSA — обязательный криптографический гейт; exception подрывает G1 и внешний аудит. Для v2 нельзя закрыть G1 без KAT.

**Закрыть.** KAT сделать безусловным; exception допустим только для Wycheproof-корпуса (если его нет), с компенсирующими векторами и owner/date. Обновить `FCS2-2`/`FCS2-G1`.

### MA3 — Safety number не связывает ключи с user UUID

**Факт.** §9 preimage: `... | keyEpochId | conversationUuid | edLow | edHigh | mlDsaLow | mlDsaHigh`; user UUID в preimage нет.

**Почему major (defense-in-depth).** Safety number подтверждает пару ключей, но не привязку «ключ → пользователь». Для v2 с account-identity binding это стоит закрыть, тем более что safety number — единственный OOB-anchor при активном сервере.

**Закрыть.** Добавить в preimage отсортированные `userUuidLow`/`userUuidHigh` (и, при желании, device keys) и обновить vectors/UI. Решение записать как v2 spec change до G0.

### MA4 — `e2e_security.md`: не все v1-разделы помечены historical

**Факт.** `UserDeviceKey` в `e2e_security.md` всё ещё описывает v1-поля (`signingPublicKeyBase64Url`, `agreementPublicKeyBase64Url`, `signedByEpochAccountIdentityBase64Url`) без v2-notes; `Canonical encoding` и `Nonce rules` также v1. При этом `fscp_v2.md` §3.2 — нормативный v2 bundle.

**Почему major.** Реализатор может взять v1-поля из платформенного документа; doc sync на G0 формально пройден, а фактически расходится.

**Закрыть.** Пометить v1-разделы historical с указателем на `fscp_v2.md` §3.2/§10; добавить v2-поля `UserDeviceKey` и ссылку на `KeyEpochPublicIdentity` v2. Проверить остальные v1-разделы `e2e_security.md` на такие же пропуски.

### MA5 — Нет плана PQ-зависимостей, RNG и wasm/no_std

**Факт.** `FCS2-2` требует `ML-KEM-768`/`ML-DSA-65`, но в workspace нет production-зависимости `ml-dsa`; `ml-kem` присутствует только как workspace/dev-зависимость parity-теста, а `fscp-crypto` её не подключает. `fscp-crypto` — I/O-free с injected RNG; PQ-крейты могут требовать RNG/`getrandom`, а wasm-профиль должен собираться без ambient RNG.

**Почему major.** Без решения по зависимостям, feature `fcs2`, RNG-инъекции и wasm/no_std `FCS2-2` не начнётся, а G1 не соберётся.

**Закрыть.** В `FCS2-2` добавить: выбор и фиксация версий `ml-kem`/`ml-dsa` (RustCrypto или audited alternative), `default-features = false`, optional за `fcs2`, RNG через существующий `SecureRandom`, `cargo deny`/license, wasm32 сборка, constant-time review. KAT — из MA2.

### MA6 — Budget/limits stress-case не зафиксирован

**Факт.** §7 задаёт `UserDeviceKey` ≤ 128 KiB, body ciphertext ≤ 64 KiB, inner JSON ≤ 220 000 B, wire ≤ 300 000 chars, recipients ≤ 32, per-recipient ≤ 24 KiB. §7 говорит «побеждает более строгий», но нет расчёта максимальной композиции envelope (bundle + body + 32 entries + signature) и negative-теста на overflow.

**Почему major.** Лимиты могут конфликтовать на границе, а реализация выберет своё «более строгое» правило. Для аудита и wasm/FFI бюджета нужна одна таблица.

**Закрыть.** Добавить worst-case budget table и overflow negative test; проверить, что максимальный допустимый bundle + body + 32 entries укладывается в inner JSON/ wire или явно отвергается.

---

## 4. Minors

- **m1 — `messageUuid`/`createdAt` в §7 не валидируются.** §6.1 требует UUIDv7, §8 — ISO-8601; серверный список §7 не проверяет версию UUID, формат даты и допустимый clock skew. Добавить проверки и тест.
- **m2 — Organizer state key не ротируется при revoke.** §13 заворачивает `stateKey` на active-устройства, но не требует ротации при удалении/revoke устройства. Старое устройство сохраняет старый `stateKey`; новые envelope ему недоступны, но key hygiene требует ротации и re-wrap. Записать правило.
- **m3 — `deviceKeyId`/`senderKeyId` UUIDv5 без domain separation.** §3.2/§12.1 используют `userUuid|deviceUuid|keyEpochId` и `groupUuid|...|generation` без отдельного домена. Коллизии маловероятны, но для публичных id стоит добавить префикс домена и вектор.
- **m4 — `franking` receipt семантика.** §15: сервер получает `frankTag`, но не может проверить HMAC без `frankingKey`; квитанция подтверждает получение тега/времени, а не корректность контента. Явно записать, что доказательство — только через disclosure получателя.
- **m5 — неизвестные `block.kind`.** §6.2 фиксирует `kind ∈ {text, voice, image, video}`; поведение при неизвестном kind не описано. Для forward-compat v2.1 лучше placeholder/ошибка, а не молчаливое выбрасывание (v1 review finding #5).
- **m6 — `group-recipient-key-envelope.v2` в §8 без потребителя.** AAD-домен перечислен, но §12 не определяет такой объект. Удалить или описать.

---

## 5. Документационные расхождения

| Место | Проблема | Что сделать |
| --- | --- | --- |
| `fcs2_decision_record.md` status vs `implementation_plan.md` §10A | B12: статус синхронизирован в плане; record должен назвать B10/`FCS2-1b` | `FCS2-1b` дописывает record |
| `e2e_security.md` `UserDeviceKey` | v1-поля без historical/v2 note (MA4) | пометить historical, сослаться на §3.2 |
| `e2e_security.md` `epochSetHash` v1 commitment | preimage с `schema`/`primaryKeyEpochId`; v2 §10.1 — другой preimage (B9) | пометить v1 historical; зафиксировать v2 preimage |
| `e2e_security.md` `Canonical encoding`/`Nonce rules` | v1-правила без v2 note | добавить указатель на §8 |
| `fscp_v2.md` §7 limits | нет worst-case budget (MA6) | добавить таблицу |
| `fscp_v2.md` §17 `fscp_v2_group` | deferred D17, но §12 остаётся нормативным для v2.1 | оставить, но явно исключить из G1/G2 audit scope |

---

## 6. Что в порядке

| Область | Оценка |
| --- | --- |
| Suite FCS-2 (ADR-21) | Гибрид `X25519 + ML-KEM-768`, `Ed25519 + ML-DSA-65`, `XChaCha20-Poly1305`, `HKDF-SHA-256`, `Argon2id`, `SHA-512` safety number, 24 слова; согласуется с ADR-26 |
| Гибридный комбинер | Порядок `ss_x25519 || ss_mlkem`, transcript в `HKDF info`, домены — правильный подход; нужен all-zero reject (B3) |
| Подписи | AND-композиция Ed25519 + ML-DSA-65, обе обязательны; account identity binding; нужен единый preimage (B1) |
| Double Ratchet | `KDF_RK`/`KDF_CK`, skipped keys, лимиты jump, `compromised_local` — стандартная схема; нужен disposition MA1 |
| DM wire | `fscp2:`, один body на сообщение, per-recipient wrap, self-copy, canonical order, лимиты — целостно |
| Media | `crypto_secretstream_xchacha20poly1305`, 64 KiB chunk, final tag, точная framing-формула — хорошо |
| Backup/recovery | 24 слова, PQ private keys, `ownDeviceUuid` sessions, CAS merge, data-loss acceptance D11/D13 — целостно; нужен revision rollback (B8) |
| D2D recovery | `targetDeviceKeyId`, hybrid wrap, hybrid source signature, TTL/replay — целостно; нужен exact AAD (B9) |
| Groups | Sender keys, distribution binding, rotation, receive rules — дизайн целостен; implementation deferred D17, audit scope должен это учитывать |
| Organizer/preview/franking | AAD/домены/rotation/registry в целом заданы; нужны exact-byte детали и semantics (m4) |
| Ошибки | exact `Не удалось расшифровать`, серверные коды, opaque read — хорошо |
| Vectors/audit | Две реализации, KAT/negative/differential, external audit, canary, no wire rollback — хорошо; KAT exception убрать (MA2) |
| v1 archive | `fscp_v1_historical.md` frozen, runtime не читает; cutover boundary ясен |

---

## 7. Порядок закрытия

1. **`FCS2-1b` (docs-only):** applied 2026-11-27 — B1–B5/B7–B10 закрыты; B6/D20 — active devices 16/recipients 32, M2 closed; MA1/MA3/MA4/MA6 закрыты; MA2/MA5 — в плане; m1–m6 закрыты.
2. **Independent re-review** FSCP + security + architect — performed 2026-11-27 (§10); `npm run doc:lint`; `FCS2-G0` только после закрытия findings.
3. **`FCS2-2`:** PQ-зависимости, RNG, wasm/no_std, KAT, differential, constant-time review.
4. **G1 → audit → G2:** по плану §10A.5.

---

## 8. Revision (2026-11-27)

| Finding | Status | Where |
| --- | --- | --- |
| B1 | closed | `fscp_v2.md` §6.4/§8: единый `sigPreimage(domain, canonical)`; approve/receipt — готовый payload |
| B2 | closed | `fscp_v2.md` §4: без OPK `IKM = DH1\|\|DH2\|\|DH3`; `DH4` отсутствует |
| B3 | closed | `fscp_v2.md` §2/§4: all-zero/non-canonical X25519 reject до HKDF |
| B4 | closed | `fscp_v2.md` §6.5/§7: bundle↔envelope equality |
| B5 | closed | `fscp_v2.md` §4 step 0: проверка bundle получателя до Encaps |
| B6 | closed D20 | `fscp_v2.md` §3.3/§7/D20: active devices 16, recipients 32; overflow safety net; M2 closed |
| B7 | closed | `fscp_v2.md` §7: consume после signature/persist (step 16) |
| B8 | closed | `fscp_v2.md` §10.1/§10.2/D22: revision pin |
| B9 | closed | `fscp_v2.md` §3.2/§6.2/§8/§10/§10.4/§14: exact dates, padding, salts, mnemonic, account-binding, ML-DSA, D2D AAD, epochSetHash |
| B10 | closed | `fscp_v2.md` §3.5/D21: full `newDeviceKeyBundle` + first active; `e2e_security.md` synced |
| B12 | closed | plan §10A status and decision record status synced; D20–D23 recorded |
| MA1 | closed | `fscp_v2.md` §5.3/§5.4: `compromised_local` per session |
| MA2 | plan | `FCS2-2`/§10A.5: KAT mandatory, exception removed |
| MA3 | closed | `fscp_v2.md` §9/D23: user UUIDs in safety number |
| MA4 | closed | `e2e_security.md`: v1 `UserDeviceKey`/canonical/nonce sections marked historical |
| MA5 | plan | `FCS2-2`: `ml-kem`/`ml-dsa` selection, RNG, wasm/no_std, constant-time |
| MA6 | closed | `fscp_v2.md` §7: envelope budget/overflow; `FCS2-6` negative vector |
| m1–m6 | closed | `fscp_v2.md` §6.2/§7/§8/§9/§12/§13/§15: UUIDv7/date checks, organizer rotation, domain-separated UUIDv5, franking semantics, unknown kind, removed unused domain |

Independent FSCP/security/architect re-review performed 2026-11-27 — see §10; M2 closed D20 (16 active devices / 32 recipients).

---

## 9. Ссылки

- [`ADR-21`](adr/adr_21_crypto_suite_pq_migration.md) — FCS-2 suite.
- [`ADR-26`](adr/adr_26_fcs2_only_cutover.md) — FCS-2 only cutover.
- [`fscp_v2.md`](security/fscp_v2.md) — нормативная v2-спека.
- [`fcs2_decision_record.md`](plan/fcs2_decision_record.md) — D1–D23, data-loss acceptance.
- [`implementation_plan.md`](plan/implementation_plan.md) §10A — задачи и план исполнения.
- [`e2e_security.md`](security/e2e_security.md) — epochs, backup, devices, v2 notes.
- [`fscp_v1_historical.md`](security/fscp_v1_historical.md) — frozen v1 archive.
- [`fscp_review.md`](fscp_review.md) — предыдущее ревью v1 (finding #3).

---

## 10. Independent re-review (2026-11-27, revision 2)

**Метод.** Docs-only проход: `fscp_v2.md` полностью, ADR-21/ADR-26, `fcs2_decision_record.md`, `implementation_plan.md` §10A, v2-разделы `e2e_security.md`, `budgets.md`, `products/fscp/crates/*`, workspace `Cargo.toml`. `npm run doc:lint` — 142 файла, 0 broken links, 0 numeric TTL, 0 cross-doc. Код FCS-2 не запускался: его ещё нет.

**Итог.** FCS-2 как suite целостен: гибридный KEM/подпись, домены, ratchet, backup/recovery, media, группы, organizer, preview и franking согласованы с целевыми решениями ADR-21/ADR-26; дефекта криптографической композиции не найдено. ADR-21 содержит stale v1-read/budget/differential clauses (R9/R10). FSCP v2 **не готов к `FCS2-G0`**: остаются блокеры exact-byte/привязки (R1–R4) и majors (R5–R12). `FCS2-1b` нельзя считать закрытым.

### 10.1. Blockers

| ID | Finding | Где | Закрыть |
| --- | --- | --- | --- |
| R1 | **Preview signature domain не задан.** §14 требует гибридную подпись, §8 перечисляет preview как AAD-домен и как объект подписи, но в списке signature-доменов preview отсутствует. Preimage `domain` + canonical не определён; вектор `fscp_v2_preview` нельзя заморозить. | `fscp_v2.md` §8, §14 | Добавить точный домен (например `flora.notifications.message-preview-signature.v2`) в §8/§14 или явно указать, что используется AAD-домен; добавить вектор и негатив «домен подменён». |
| R2 | **Responder handshake inputs/verification не заданы.** §4 шаги 1–6 описывают A; шаг 7 задаёт только ratchet B. Не сказано, что B вычисляет DH1–DH4/`ss_mlkem` из `bundle.identityDhPublicKey`, `handshake.ephemeralPublicKey`, `recipientSignedPreKeyId`/`recipientOneTimePreKeyId`, и что B проверяет bundle/account binding до DH. | `fscp_v2.md` §4 | Добавить шаг 0' для B: входы, проверка §3.2, точные DH/KEM-формулы, abort до DH; негативы «подменённый bundle/IK DH/EK». |
| R3 | **`handshake.recipientDeviceKeyId` не сверяется с `recipient.recipientDeviceKeyId`.** §7.10 проверяет принадлежность pre-key получателю, но не равенство device key id; §6.5 проверяет только собственный `recipientDeviceKeyId`. | `fscp_v2.md` §6.5, §7.10 | Добавить равенство на сервере и клиенте; негатив «handshake на pre-key другого устройства». |
| R4 | **Полнота `recipients[]` не enforced.** §1 требует запись на каждое active-устройство получателя и отправителя (кроме self); §7.8 проверяет только «receiver присутствует» и active-статус, не полноту. | `fscp_v2.md` §1, §7.8 | Требовать все active-устройства receiver и все other active-устройства sender; иначе `400`; негатив «пропущено active-устройство». Если неполнота допустима — записать product decision. |
| R18 | **Recovery backup plaintext schema не задан.** §10.2 описывает outer JSON, wordlist, normalization, AAD, KDF и limits, но не показывает AEAD plaintext; не сказано, совпадает ли он с §10.1 `{ primaryKeyEpochId, keyEpochs }` или содержит дополнительные поля. Вектор `fscp_v2_recovery` нельзя заморозить. | `fscp_v2.md` §10.2 | Определить plaintext (равен §10.1 или отдельная схема) и добавить вектор. |

### 10.2. Majors

| ID | Finding | Где | Закрыть |
| --- | --- | --- | --- |
| R5 | **Organizer server validation отсутствует.** §13 задаёт wire/rotation/signature, но нет серверного списка проверок (version/suite/owner/epoch/revision/recipients/limits/signature), в отличие от §12.3. | `fscp_v2.md` §13 | Добавить §13.1 «Сервер» по образцу §12.3; golden/negative. |
| R6 | **KDF minimums не обязательны, AAD не связывает KDF metadata.** §10.1/§10.2 AAD включает только `kdf.saltBase64Url`; для backup минимум 64 MiB/3/1 не задан, для recovery есть только «параметры не снижать»; malicious server может подсунуть слабые параметры для нового backup. | `fscp_v2.md` §10.1–§10.3 | Записать MUST минимумы и reject lower; связать `kdf.name/memoryKiB/iterations/parallelism` в AAD или проверять их до decrypt; негатив. |
| R7 | **Receipt payload encoding неоднозначен.** §15 задаёт `receiptPayload` (pipe-string) и поле `receiptPayloadBase64Url`; не сказано, что подпись — над UTF-8 `receiptPayload`, а поле — `base64url(receiptPayload)`, а не над base64url-строкой. | `fscp_v2.md` §15 | Явно зафиксировать preimage/encoding; вектор. |
| R8 | **Canonical JSON escaping не определён.** §8 задаёт сортировку/даты/целые, но не escaping строк (UTF-8 vs `\uXXXX`, `/` vs `\/`, control chars); независимый Python harness может дать другие байты. | `fscp_v2.md` §8 | Сослаться на RFC 8785/JCS с уточнениями или задать escaping; вектор с non-ASCII/control chars. |
| R9 | **ADR-21 v1-read clauses superseded неполно.** ADR-26 §3 перечисляет §4.2/§5.2/§5.5, но ADR-21 §4.7 (12-словный v1 backup читается), §4.9 (v1 AES-GCM media читается), §5.6 (v1 payload fields читаются) остаются; «остальные действуют» конфликтует с ADR-26 §2.2. | ADR-21 §4.7/§4.9/§5.6, ADR-26 §3 | Расширить таблицу ADR-26 §3 или добавить blanket-clause «все v1-read clauses superseded»; doc-lint семантику не ловит. |
| R10 | **ADR-21 budgets/differential конфликтуют с v2.** ADR-21 §6: 1:1 envelope ≤64 KiB, RKE ≤8 KiB, differential TS+Rust; `fscp_v2.md` §7/§17: inner 220 KB, wire 300 KB, body 64 KiB, bundle 128 KiB; differential Rust+Python, TS не обязательна. | ADR-21 §6, `fscp_v2.md` §7/§17, plan FCS2-2 | Записать superseding decision (D24): v2 budgets из §7; second implementation — Python, не TS; обновить ADR-26/plan/audit scope. |
| R11 | **FCS2-1a docs-only vs code DoD.** §10A.2 относит FCS2-1a к docs-only, а DoD требует E2E/FSM-тесты. | plan §10A.1/§10A.2 | Разделить: FCS2-1a — spec/FSM doc; E2E/FSM-тесты — FCS2-3a-1/3b-1; или переклассифицировать. |
| R12 | **Bootstrap для locked/active_new_epoch v1 аккаунтов не определён.** §3.5/D18 — только `existing active v1 account`; locked/active_new_epoch v1 аккаунты не имеют v2-пути. | `fscp_v2.md` §3.5, D18 | Определить one-time bootstrap из `locked` после fresh recovery или записать data-loss/account-reset; FSM/negative tests. |
| R19 | **Organizer plaintext schema не задан.** §13 описывает envelope/wrap/AAD/revision/signature, но не структуру state (folders/archive/mute); v1 organizer historical, runtime его не читает. Без схемы organizer v2 нельзя реализовать/векторизовать. | `fscp_v2.md` §13 | Определить state JSON (или ссылку на нормативную схему) и добавить вектор. |

### 10.3. Minors

| ID | Finding | Где | Закрыть |
| --- | --- | --- | --- |
| R13 | D20 «31 entry укладывается в wire-бюджет» неверно для max bundle+body+31 entries; §7 корректно reject `envelope_too_large`, но worst-case budget table/negative нет. | D20, §7, FCS2-6 | Добавить worst-case budget table; уточнить claim; negative. |
| R14 | §10.2 переиспользует `recovery_wordlist_en_v1`; FCS2-1 DoD требует «wordlist без `_v1` runtime symbol»; код — `recovery_wordlist_en_v1.rs`. | §10.2, plan FCS2-1, code | Переименовать asset в version-neutral (`recovery_wordlist_en`) или изменить DoD; не оставлять v1-символ в v2-пути. |
| R15 | Organizer re-wrap описан только при revoke; добавление/approve нового active-устройства не описано. | §13 | Добавить re-wrap stateKey на новый active device (`revision + 1`); тест. |
| R16 | `messageUuid`/`createdAt` clock skew не задан; m1 закрыт только форматом. | §7.5a | Записать skew policy или recorded acceptance. |
| R17 | HTTP-статусы для `key_backup/recovery_backup.unsupported_version`, `devices.recover_key_envelope_invalid` не заданы; `serverReceivedAt` формат не назван. | §10.3, §10.4, §15 | Добавить статусы/формат. |

### 10.4. Статус предыдущих findings

- **B1–B5, B7–B8, B10, B12** — подтверждены закрытыми по текущему тексту.
- **B9 — partial:** даты/padding/salts/mnemonic/account-binding/ML-DSA/D2D AAD/`epochSetHash` зафиксированы; preview signature domain (R1), receipt encoding (R7), canonical escaping (R8), recovery plaintext (R18) открыты.
- **MA6 — partial:** overflow rule есть; worst-case budget table (R13) отсутствует.
- **MA2/MA5** — только план; проверять на `FCS2-2` (KAT обязателен; `ml-kem`/`ml-dsa` версии, RNG, wasm/no_std, constant-time).
- **m1 — partial:** формат проверяется; clock skew (R16) не задан.

### 10.5. Вердикт по плану

- Структура §10A сильная: волны, зависимости, lanes, gates, stop conditions, evidence; критический путь читается.
- `FCS2-G0` docs-ready после revision 3; formal closure — owner. **Revision 4: not closed; fresh independent review required (§12).** `FCS2-1b` revision 4 docs applied.
- R11 closed: `FCS2-1a` docs/spec only; E2E/FSM tests — `FCS2-3a-1`/`3b-1`; `FCS2-1b` docs complete.
- Оценка `P-FCS2` — `TBD`; для capacity planning чисел нет (не блокер кода, но блокер планирования).
- Web preview deferral в `FCS2-5a` не имеет записанного product decision (owner/date); добавить до G2.
- `FCS2-2` dependency selection не имеет acceptance criteria (crate/version/license/audit/no_std/constant-time) — добавить в DoD.
- Model routing для FCS2 отсутствует; если исполнение идёт сабагентами — `/flora-plan-router`.

### 10.6. Вердикт по FCS-2 suite

Suite целостен; композиция гибрида, домены, ratchet и форматы согласованы. Главные риски внедрения — выбор и аудит PQ-библиотек (`ml-kem` уже в workspace и используется parity dev-dep; `ml-dsa` отсутствует), KAT/differential и внешний аудит. R9/R10 resolved D24/D25; G1/audit используют единый budget/implementation matrix §7/§17.

### 10.7. Порядок закрытия

1. R1–R4, R18 — spec patches + vectors/negatives (applied in revision 3).
2. R5–R8, R19 — organizer server validation/plaintext, KDF minimums, receipt encoding, canonical escaping (applied in revision 3).
3. R9–R12 — ADR/plan decisions (D24/D25 applied; R12 closed by D18 revision 3).
4. Independent re-review повторно; `npm run doc:lint`.
5. `FCS2-G0`; затем `FCS2-2`.

---

## 11. Revision 3 — closure (2026-11-27)

**Применено.** R1–R19 закрыты в `fscp_v2.md`, `fcs2_decision_record.md` (D24/D25; R12 — D18 revision 3) и `implementation_plan.md` §10A.

| Finding | Status | Where |
| --- | --- | --- |
| R1 | closed | `fscp_v2.md` §8: signature domain `flora.notifications.message-preview-signature.v2`; §14 ссылается на §8. |
| R2 | closed | `fscp_v2.md` §4: нотация `X25519(private, public)`, шаг 0a для B, DH/KEM-вычисления B, проверка bundle/account binding до DH. |
| R3 | closed | `fscp_v2.md` §6.5/§7.10: `handshake.recipientDeviceKeyId == recipient.recipientDeviceKeyId`. |
| R4 | closed | `fscp_v2.md` §7.8: все active-устройства receiver и все other active-устройства sender; неполный набор → `malformed_envelope`. |
| R5 | closed | `fscp_v2.md` §13: серверная validation (version/suite/owner/epoch/revision/recipients/signature/limits). |
| R6 | closed | `fscp_v2.md` §10.1–§10.3: MUST KDF minimums; server/client reject lower; коды `kdf_not_allowed`. |
| R7 | closed | `fscp_v2.md` §15: подпись над UTF-8 `receiptPayload`, поле — `base64url(receiptPayload)`. |
| R8 | closed | `fscp_v2.md` §8: JSON escaping по RFC 8785 §3.2.2.2. |
| R9 | closed D24 | `fcs2_decision_record.md` D24: ADR-21 §4.7/§4.9/§5.6 superseded; ADR-26 §3 — non-exhaustive summary. |
| R10 | closed D25 | `fcs2_decision_record.md` D25: v2 budgets §7; Python differential; TS not required. |
| R11 | closed | `implementation_plan.md` §10A.1/§10A.2: FCS2-1a docs/spec only; E2E/FSM tests — FCS2-3a-1/3b-1. |
| R12 | closed D18 rev.3 | `fscp_v2.md` §3.5/D18: bootstrap allowed from `active`, `locked` (after fresh recovery), `active_new_epoch` without v2 primary epoch; `recovering`/`frozen` → 409. |
| R13 | closed | `fscp_v2.md` §7 worst-case budget; D20 уточнён. |
| R14 | closed | `fscp_v2.md` §10.2: version-neutral `recovery_wordlist_en`; code rename — `FCS2-3b-2`. |
| R15 | closed | `fscp_v2.md` §13: re-wrap stateKey на approve/enroll нового active-устройства. |
| R16 | closed | `fscp_v2.md` §7.5a: `createdAt` ±5 минут от серверного времени. |
| R17 | closed | `fscp_v2.md` §10.3/§10.4/§15: HTTP `400`, KDF-коды, `serverReceivedAt` формат. |
| R18 | closed | `fscp_v2.md` §10.2: recovery plaintext = §10.1 `{ primaryKeyEpochId, keyEpochs }`. |
| R19 | closed | `fscp_v2.md` §13: organizer plaintext = `version: 2` + v1 `FscpOrganizerStatePlaintext`. |

**Остаток.** R1–R19 closed. **Revision 4 applied; `FCS2-G0` требует fresh independent review; formal closure/independent sign-off — owner; code starts only after G0 closure.**

**Проверка.** `npm run doc:lint` — 142 файла, 0 broken links, 0 numeric TTL, 0 cross-doc; `git diff --check` — чисто. Код FCS-2 не запускался: его нет.

---

## 12. Revision 4 — applied after re-review (2026-11-27)

**Это запись reviser-прохода, не новый verdict.** Independent re-review обязателен; `FCS2-G0` не закрыт.

| Finding | Status | Where |
| --- | --- | --- |
| Pending/active device bundle, account-identity transfer, re-enroll `deviceKeyId`, D2D source confirmation | applied D30 | `fscp_v2.md` §3.2/§3.4/§10.4; `e2e_security.md` §Devices; `FCS2-3b-1/3b-3` |
| OPK at-most-once vs bundle array | applied D27 (single-OPK lease, 600 s TTL, 30/60 per hour, `discarded`) | `fscp_v2.md` §3.3/§4/§6.1/§7; `FCS2-3a-2` |
| Bootstrap from `active` without step-up | applied D29 (`stepUpToken`, fresh re-auth) | `fscp_v2.md` §3.5; `e2e_security.md` §POST epochs; `FCS2-3a-1/3a-2` |
| Organizer plaintext `folders` vs `entities` | applied | `fscp_v2.md` §13; `FCS2-1`/`FCS2-4c` |
| Fresh-install backup rollback | applied D26 (watermark + residual acceptance) | `fscp_v2.md` §10.1–§10.3; `FCS2-3b-2` |
| Pre-key TTL/rate-limit values | applied D27 | `fscp_v2.md` §3.3; `e2e_security.md` §Rate limits |
| Web preview deferral without decision | applied D28 (native-only; web generic push) | `fscp_v2.md` §14; `FCS2-5a` |
| `FCS2-3a-1` E2E hidden dependency | applied: `FCS2-3a-1b` in W-B | `implementation_plan.md` §10A.1/§10A.5 |
| Live `fscp-hybrid-kem-v2draft-v1` vector/test | applied: retired at `FCS2-2`/`FCS2-6`/`7a` | `fscp_v2.md` §17; plan rows |
| PQ dependency acceptance criteria | applied: crate/version/license/audit/RNG/wasm/no_std/constant-time | `FCS2-2` DoD |
| Receipt `receiptId`/`serverKeyId` not signed | applied | `fscp_v2.md` §15; `FCS2-6` |
| Self-DM empty recipients | applied §7.8a | `fscp_v2.md` §7; `FCS2-6` |
| §17 vector names (duplicate/missing) | applied | `fscp_v2.md` §17; `FCS2-6` |
| Send retry/idempotency with consumed OPK | applied §7.16a | `fscp_v2.md` §7; `FCS2-3a-2` |

**Остаток.** Fresh independent review FSCP + security + architect; formal G0 closure — owner. Код FCS-2 не начат.

---

## 13. Revision 5 — applied after independent re-review (2026-11-27)

**Это запись reviser-прохода, не новый verdict.** Independent re-review обязателен; `FCS2-G0` не закрыт.

| Finding | Status | Where |
| --- | --- | --- |
| M1 v2draft live consumer / stop condition | applied | `implementation_plan.md` §10A.5 stop conditions; `fscp_v2.md` §17 — parity dev consumer allowed until retirement, production consumer absent |
| M2 KAT exception wording | applied | `implementation_plan.md` FCS2-2/§10A.5 — FIPS KAT без исключений; Wycheproof только named allowlist |
| M3 OPK lease owner | applied | `fscp_v2.md` §3.3/§7.10; `implementation_plan.md` FCS2-3a-1/3a-2; `fcs2_decision_record.md` D27 |
| M4 root KDF domain / signedPreKey binding | applied | `fscp_v2.md` §3.3/§8 |
| M5 D2D epoch set equality | applied | `fscp_v2.md` §10.4; `implementation_plan.md` FCS2-3b-3; D14 text |
| M6 preview server validation | applied | `fscp_v2.md` §14.1; `implementation_plan.md` FCS2-4a |
| M7 pending device cap/TTL | applied | confirmed: pending cap 16 / TTL 24 h / `devices.pending_limit_exceeded`; `fscp_v2.md` §3.3/§16/§17; plan FCS2-3a-1/3a-2; D20 extension |
| M8 hedged ML-DSA idempotent retry | applied | `fscp_v2.md` §7.16a; `implementation_plan.md` FCS2-3a-2 exact-wire retry |
| M9 P7 dependency in Wave B/critical path | applied | `implementation_plan.md` §10A.5 W-FCS2-B/critical path |
| M10 stale review §11 reference | applied | `implementation_plan.md` §10A.5 stop conditions — current open-findings list |
| M11 bootstrap/preview-server/organizer-server vectors | applied | `fscp_v2.md` §17; `implementation_plan.md` FCS2-6 |
| M12 recovery primary-epoch check | applied | `fscp_v2.md` §10.2/§16; `implementation_plan.md` FCS2-3b-2 |
| M13 self-copy wording | applied | `fscp_v2.md` §1 |
| M14 backup/recovery CAS exactness | applied | `fscp_v2.md` §10.1–§10.3/§16; `implementation_plan.md` FCS2-3a-1/3a-2 |
| M15 `lastRecoveryRevision` sync | applied | `e2e_security.md` §KeyEpochPublicIdentity |

**Остаток.** M7 values confirmed; fresh independent review FSCP + security + architect; formal G0 closure — owner. Код FCS-2 не начат.

---

## 14. Revision 6 — applied after review (2026-11-27)

**Это запись reviser-прохода, не новый verdict.** Fresh independent review обязателен; `FCS2-G0` не закрыт.

| Finding | Severity | Status | Where |
| --- | --- | --- | --- |
| B1 idempotent replay vs consumed OPK | blocker | applied: step 7a pre-check before recipient/OPK state; step 16a exact replay | `fscp_v2.md` §7; `FCS2-3a-2`/`FCS2-6` |
| B2 consumed OPK / signed pre-key retention | blocker | applied: `consumed` OPK until decrypt; signed pre-key for epoch; lease-expiry fallback | `fscp_v2.md` §3.3; `FCS2-3b-1` |
| B3 backup/recovery KDF input + AAD metadata | blocker | applied: `Argon2id(UTF8(password))` / `Argon2id(UTF8(normalized phrase))`; AAD `kdf.*`/`aead.name` | `fscp_v2.md` §10.1–§10.3; `FCS2-3b-2` |
| B4 v2 `unlock-complete` signature object | blocker | applied: `epochIdentityPublicKeys` both halves; `epochUnlockSignatures` `{ keyEpochId, ed25519Base64Url, mlDsa65Base64Url }` | `fscp_v2.md` §10.3; `e2e_security.md` §Unlock-complete; `FCS2-3a-1`/`3b-2` |
| B5 D2D target source-signature verification | blocker | applied: target verifies both source signatures by account-bound bundle/registry before apply | `fscp_v2.md` §10.4; `FCS2-3b-3` |
| M5 X25519 non-canonical rule | major | applied: RFC 7748 reduction; reject all-zero shared secret | `fscp_v2.md` §2/§4 |
| M6 `compromised_local` fallback | major | applied: fresh OPK preferred; signed-pre-key fallback with warning/residual risk | `fscp_v2.md` §6.5 |
| M7 exact bundle field names | major | applied: `signingEd25519PublicKeyBase64Url`/`signingMlDsa65PublicKeyBase64Url` | `fscp_v2.md` §6.5 |
| M8 organizer/preview client verification | major | applied: client verifies signature/AAD/digest before apply/display | `fscp_v2.md` §13/§14; `FCS2-4a`/`4c`/`5a`/`5b` |
| M1 `ml-kem` hazmat split | major | applied to plan: workspace without `hazmat`; parity dev-dep direct | `implementation_plan.md` `FCS2-2` |
| M2 feature-enabled test/clippy | major | applied to plan: `--features fcs2` + default profile | `implementation_plan.md` `FCS2-2` |
| M3 `FCS2-4a`/`4c` dependency | major | applied to plan: depends on `FCS2-3b-1` | `implementation_plan.md` `FCS2-4a`/`4c`/W-FCS2-C |
| M4 golden vectors before implementation | major | applied to plan: independent golden frozen before `FCS2-3a-2`/`3b-2`; `FCS2-6` consolidates | `implementation_plan.md` `FCS2-6`/W-FCS2-E/rules |
| M9 v2 companion + `3a-1b` dependency | major | applied to plan: `epochIdentityPublicKeys` DTO; `FCS2-3a-1b` in 5a/5b/6 | `implementation_plan.md` `FCS2-3a-1`/`5a`/`5b`/`6` |

**Остаток.** Fresh independent review FSCP + security + architect; formal G0 closure — owner. Код FCS-2 не начат.

---

## 15. Open findings (historical; superseded by §26)

**Historical status at revision 12/13.** R20–R37 закрыты в revision 9 (§18). B1–B5/M5–M8 applied; plan fixes M1–M4/M9 applied. `FCS2-G0` был закрыт 2026-11-27 (role-owner D47) после revision 12/13 и final independent re-review; на тот момент открытых review findings не было. **Current: `FCS2-G0` re-opened (D53); code `FCS2-2` is blocked until final independent review of revision 18; see §25/§26 and [`implementation_plan.md`](plan/implementation_plan.md) §10A.4/§10A.14. No “code may start” applies.**

---

## 16. Fresh independent review (2026-11-27, revision 7)

**Метод.** Docs-only проход: `fscp_v2.md` полностью, `ADR-21`, `ADR-26`, `fcs2_decision_record.md`, `implementation_plan.md` §10A, v2-разделы `e2e_security.md`, `fscp_v1_historical.md`. Код FCS-2 не запускался: его нет. Проверка — `npm run doc:lint` после правок этого прохода.

**Вердикт.** Suite FCS-2 целостен: примитивы, гибридный комбинер, домены, ratchet, backup/recovery, media, groups, organizer, preview и franking согласованы с ADR-21/ADR-26; криптографического дефекта композиции не найдено. FSCP v2 revision 7 закрыл R20–R27: D31 направленные сессии, D32 initial epoch, D33 recovery record, D34 SPK residual; R23–R26 patches. R1–R19 и revision 4/5/6 остаются закрытыми; `FCS2-G0` не закрыт до fresh re-review/owner.

### 16.1. Findings

| ID | Severity | Finding | Где | Закрыть |
| --- | --- | --- | --- | --- |
| R20 | blocker | **Одновременный/потерянный handshake и направление сессии не определены.** Ключ сессии §5.4 — `(conversationUuid, keyEpochId, ownDeviceUuid, peerUserUuid, peerDeviceUuid)`; направления/initiator/handshake id нет. `handshake` присутствует только в первом сообщении (§6.1), ack/retry нет. Если A и B инициируют одновременно, обе стороны выводят разные root’ы в один и тот же state key; последний обработанный handshake перезаписывает предыдущий. Если первое сообщение с handshake потеряно или обработано после более позднего, получатель остаётся `uninitialized`, а последующие сообщения не расшифровываются. Векторы `fscp_v2_pqxdh_transcript`/`fscp_v2_ratchet` этот случай не покрывают. | `fscp_v2.md` §1, §4, §5.4, §6.1, §6.5 | Определить одно: (a) `initiatorDeviceUuid`/`handshakeId` (hash PQXDH transcript) в ключе сессии и ratchet header, две направленные сессии; или (b) детерминированный tie-break + handshake retransmission до ack и правило `ready` + новый handshake. Зафиксировать поведение при duplicate/lost/out-of-order handshake и re-handshake после `compromised_local`. Векторы: simultaneous initiation, duplicate handshake, lost first message, out-of-order first/later. |
| R21 | blocker | **Initial epoch нового v2-аккаунта не нормативен.** §3.5 покрывает только existing v1 account (cutover bootstrap, D18). Платформенный FSM допускает `not_initialized -> active`, но v2 DTO/FSM не задают: первый v2 primary epoch, первый active `UserDeviceKey` bundle, hybrid account identity, v2 `UserE2EKeyBackup`, idempotency/UX и server checks для **нового** аккаунта после cutover. `FCS2-1a`/`FCS2-3a-1` описывают только existing v1 bootstrap. | `fscp_v2.md` §3.5; `e2e_security.md` E2E state; `implementation_plan.md` §10A | Определить initial-epoch путь нового аккаунта: `POST epochs` из `not_initialized` (или отдельный init endpoint) с v2 backup + active `newDeviceKeyBundle` + hybrid identity; idempotency/UX/409; server checks; E2E/negative tests; security review FSM. |
| R22 | major | **Несколько v2 recovery-backup records конфликтуют с account-level watermark/CAS.** §10.2/§10.3 задают `recoveryKeyId`, `recoveryRevision`, account-level `lastRecoveryRevision` и CAS `recoveryRevision == stored + 1`; fresh install принимает только `revision >= watermark`. Платформа допускает несколько `UserE2ERecoveryBackup` records (current + legacy). Не определено: CAS per-record или account-level; что такое `stored` при новом `recoveryKeyId`; как новая запись с revision 1 проходит watermark; что делать с legacy v1-записями в v2. | `fscp_v2.md` §10.2, §10.3; `e2e_security.md` §Messaging key backup | Выбрать одно: (a) один current v2 record, legacy v1 — read-only и не участвуют в watermark; или (b) per-record CAS + account watermark как max по current-primary-epoch records, с правилами создания новой записи. Обновить DTO/DB/API/checks; negatives: new record below watermark, legacy record, concurrent rotation. |
| R23 | minor | **v2 `unlock-complete` использует v1 canonical payload/domain.** §10.3 прямо ссылается на `flora.messaging.unlock-complete.v1` (pipe-payload); v2 добавляет both-half signatures, но не вводит v2 domain. Payload не связывает `epochIdentityPublicKeys` и `newDeviceKeyBundle`; сервер проверяет их отдельно. Для аудита и exact-byte vectors это cross-version domain collision и неочевидный контракт. | `fscp_v2.md` §10.3; `e2e_security.md` §Unlock-complete | Ввести `flora.messaging.unlock-complete.v2` (или записать rationale сохранения v1) и включить identity/device bindings в signed payload либо явно перечислить server-side проверки. Вектор v2. |
| R24 | minor | **Idempotent replay после epoch-перехода.** §7 pre-check `(senderUserUuid, messageUuid)` стоит после проверки `keyEpochId == current primary epoch` (шаг 7). Точный retry сохранённого сообщения после смены epoch отклоняется до replay, хотя запись уже есть; lost-response retry может получить ошибку вместо сохранённого результата. | `fscp_v2.md` §7 шаги 7/7a/16a | Переместить replay pre-check до epoch/current-state проверок (после parse/identity/suite) или явно записать, что replay валиден только пока epoch текущая. Вектор replay-after-epoch. |
| R25 | minor | **`wordlist.id`/`wordsCount` не входят в AAD recovery-backup.** §10.2 AAD включает `kdf.*`/`aead.name`, но не wordlist metadata; malicious server может изменить их без AEAD-failure. При будущих wordlist’ах это downgrade/ambiguity. | `fscp_v2.md` §10.2 | Включить `wordlist.id`/`wordsCount` в AAD либо записать, что v2 допускает один wordlist и клиент отклоняет неизвестный id. Вектор. |
| R26 | minor | **Порядок client-side verify и отсутствие anchor не заданы.** §6.4/§6.5 требуют проверять обе подписи и bundle, но не фиксируют «до unwrap/decrypt» и не требуют reject, если `senderDeviceKeyBundle == null` и нет registry/cached account-bound bundle. Клиент может обработать handshake до аутентификации отправителя. | `fscp_v2.md` §6.4, §6.5 | Явно: verify bundle/account binding/envelope signature — до unwrap/decrypt; при отсутствии registry и cached bundle — reject (кроме first-contact TOFU с account-identity-signed bundle). Негативы. |
| R27 | minor | **Signed pre-key живёт весь epoch; rotation/residual не зафиксированы.** §3.3: signed pre-key публикуется один раз на epoch, private хранится весь epoch; §4 использует его как initial ratchet key. При длинном epoch все входящие сессии используют один SPK; компрометация SPK позже ослабляет начальные сообщения до первого DH ratchet. Политики rotation/overlap/max epoch lifetime или accepted residual нет. | `fscp_v2.md` §3.3, §4, §18 | Определить max epoch lifetime или rotation signed pre-key с overlap; либо записать accepted residual с owner/date и условиями. Вектор/decision. |

### 16.2. Что подтверждено

| Область | Оценка |
| --- | --- |
| Suite FCS-2 | Гибрид `X25519 + ML-KEM-768`, `Ed25519 + ML-DSA-65`, `XChaCha20-Poly1305`, `HKDF-SHA-256`, `Argon2id`, `SHA-512` safety number, 24 слова; согласуется с ADR-21/ADR-26 и D24/D25. |
| PQXDH | Transcript, OPK/no-OPK, all-zero X25519 reject, implicit rejection ML-KEM, root KDF domain — целостно; R20 касается жизненного цикла сессии, не KDF. |
| DM wire | `fscp2:`, один body, per-recipient wrap, self-copy, canonical order, AAD/signature domains, replay pre-check, лимиты — целостно. |
| Backup/recovery | KDF input/domain, AAD `kdf.*`/`aead.name`, watermark, CAS, both-half `unlock-complete`, D2D target verify — целостно; R22/R23/R25 уточняют контракт. |
| Media/groups/organizer/preview/franking | STREAM framing, sender keys, organizer re-wrap, preview digest, franking receipt — целостно в пределах deferred/franking-off решений. |
| Errors/vectors/gates | Exact `Не удалось расшифровать`, server codes, FIPS KAT, Rust+Python differential, external audit, canary — целостно. |

### 16.3. Порядок закрытия

1. **`FCS2-1c` (docs-only):** applied 2026-11-27 — D31–D34 recorded; R23–R26 patches applied; closure table §16.5. Код не писать.
2. **Fresh independent re-review** FSCP + security + architect; `npm run doc:lint`; `FCS2-G0` formal closure — owner. До этого G0 не закрыт.
3. **`FCS2-2`:** session identity/state, handshake retry/ack, initial-epoch path, SPK policy; golden vectors R20/R21/R22 — **до** implementation.
4. **G1 → audit → G2:** по §10A; R20–R27 closure evidence обязателен.

### 16.4. Plan changes

R20–R27 applied; `FCS2-1c` applied 2026-11-27. [`implementation_plan.md`](plan/implementation_plan.md) §10A.6 and `FCS2-1c`/gate/stop conditions updated. `FCS2-G0` remains **not closed** until fresh re-review and owner sign-off.

### 16.5. Revision 7 closure

| Finding | Status | Where |
| --- | --- | --- |
| R20 | closed D31 | `fscp_v2.md` §1/§3.3/§4/§5.2/§5.4/§6.1/§6.3/§6.5/§7/§10.1; `FCS2-2`/`FCS2-3b-1`/`FCS2-6` |
| R21 | closed D32 | `fscp_v2.md` §3.6; `e2e_security.md` §POST epochs; `FCS2-3a-1`/`3a-1b`/`3a-2` |
| R22 | closed D33 | `fscp_v2.md` §10.2/§10.3; `e2e_security.md` §Messaging key backup; `FCS2-3a-1`/`3a-2`/`3b-2` |
| R23 | closed | `fscp_v2.md` §8/§10.3: `flora.messaging.unlock-complete.v2` payload + identity/device hashes; `e2e_security.md` §Unlock-complete |
| R24 | closed | `fscp_v2.md` §7 steps 7/7a: replay pre-check before epoch check |
| R25 | closed | `fscp_v2.md` §10.2: `wordlist.id`/`wordsCount` in AAD + unknown reject |
| R26 | closed | `fscp_v2.md` §6.4/§6.5: verify before unwrap; no-anchor reject |
| R27 | closed D34 | `fscp_v2.md` §3.3/§4/§18: SPK lifetime accepted residual |

`FCS2-G0` remains **not closed**; closure evidence — this table, `fcs2_decision_record.md` D31–D34, and `implementation_plan.md` §10A.6.

---

## 17. Revision 8 — applied after fresh review (2026-11-27)

**Это запись reviser-прохода, не новый verdict.** `FCS2-G0` остаётся **not closed**: требуется fresh independent re-review FSCP + security + architect и formal closure owner. Код FCS-2 не начат.

| ID | Severity | Status | Where |
| --- | --- | --- | --- |
| S1 device-bundle/account-binding preimage | blocker | applied: §8 signed-object list; both signatures over `UserDeviceKey` without `deviceSignature`/`accountIdentity`; vector `fscp_v2_device_bundle_signature` | `fscp_v2.md` §3.2/§8/§17; `FCS2-1d` |
| S2 `POST epochs` v2 field set | blocker | applied: v2 field set; v1 device-key fields rejected; state `not_initialized`/`active`/`locked`/`active_new_epoch` | `fscp_v2.md` §3.5/§3.6; `e2e_security.md` §Create epoch; `FCS2-1d` |
| S3 watermark/revision at cutover | blocker | applied D35: watermark/revisions per v2 primary epoch, legacy v1 excluded, first v2 = 1 | `fscp_v2.md` §10.1–§10.3; `e2e_security.md` §KeyEpochPublicIdentity; `fcs2_decision_record.md` D26/D33/D35; `FCS2-3a-2`/`3b-2` |
| S4 canonical Unicode | major | applied: escaped surrogate code units not emitted; non-BMP UTF-8; unpaired surrogates reject | `fscp_v2.md` §8/§17; `FCS2-1d` |
| S5 media block plaintext | major | applied: exact media block schema; no `body`; unknown fields reject; vector | `fscp_v2.md` §6.2/§11/§17; `FCS2-1d` |
| S6 self-copy count | minor | applied: 31 without self-entry / 32 with self-entry; D20 updated | `fscp_v2.md` §3.3/§17; `fcs2_decision_record.md` D20 |
| S7 `unlock-complete.v2` domain list | minor | applied: domain added to §8 signature-domain list | `fscp_v2.md` §8/§10.3; `FCS2-1d` |

**Остаток.** Fresh independent re-review FSCP + security + architect; formal `FCS2-G0` closure — owner. Код FCS-2 не начат.

---

## 18. Revision 9 — applied after review (2026-11-27)

**Это запись reviser-прохода, не новый verdict.** `FCS2-G0` остаётся **not closed**: требуется fresh independent re-review FSCP + security + architect и formal closure owner. Код FCS-2 не начат. Решение по U1/U2 принято по делегированию пользователя (2026-11-27): epoch binding — D36; G0 closure owner/date не выдумывается.

| ID | Severity | Finding | Closure | Where |
| --- | --- | --- | --- | --- |
| R28 | blocker | **Epoch binding не определён.** Envelope несёт один `keyEpochId`, session key включает `keyEpochId`, а epochs per-user; ответ второй стороны и backup ломаются; caps смешивают два аккаунта. | **closed D36:** envelope `keyEpochId` — текущая primary epoch отправителя; recipient epoch — в `recipientDeviceKeyId`; session key — `(conversationUuid, ownDeviceUuid, peerUserUuid, peerDeviceUuid, sessionId)`; state/backup хранит `initiatorKeyEpochId`/`responderKeyEpochId`; caps — по own primary epoch каждого. | `fscp_v2.md` §1/§5.4/§6.1/§6.5/§7.7–10/§10.1; `e2e_security.md` §Server-side validation; `FCS2-2`/`3a-2`/`3b-1`/`3b-2`/`6`; vector `fscp_v2_epoch_binding`. |
| R29 | blocker | **Safety number v2 несимметричен:** preimage содержит один `keyEpochId`; при разных epoch стороны видят разные числа. | **closed D36:** preimage включает обе пары `(userUuid, keyEpochId, Ed25519, ML-DSA-65)`, сортировка по ключам; SHA-512 128 hex. | `fscp_v2.md` §9/§17; vector `fscp_v2_safety_number`; `FCS2-5a`/`5b`/`6`. |
| R30 | major | **D31 противоречит §5.2/§5.4:** `initiatorDeviceUuid` заявлен в `ratchetHeader` и session key; header его не содержит. | **closed:** D31 corrected; `initiatorDeviceUuid` — state/backup, не header; session key по `sessionId`. | `fscp_v2.md` §5.2/§5.4; `fcs2_decision_record.md` D31/D36; `FCS2-2`/`6`. |
| R31 | major | **Identity private keys «только в key backup»** несовместимы с active bundle/envelope re-signing. | **closed D38:** sealed vault/native secure storage на active-устройстве + backup; storage/import scan. | `fscp_v2.md` §3.1/§3.2/§6.5; `FCS2-3b-1`. |
| R32 | major | **`previewKey` обязателен**, хотя web preview запрещён и private halves native-only. | **closed D39:** `previewKey` object|null; web publishes null; server selects non-null only; signed null. | `fscp_v2.md` §3.2/§3.3/§14/§14.1; `FCS2-3a-1`/`3a-2`/`4a`/`5a`; vector `fscp_v2_preview_key_absent`. |
| R33 | major | **Replay старых валидных сообщений** может дать 3× `key_mismatch_suspect` → ложный `compromised_local`. | **closed D37:** exact duplicate dedupe до decrypt; счётчик не растёт; vector. | `fscp_v2.md` §5.3/§6.5/§16; `FCS2-3a-2`/`6`; vector `fscp_v2_replay_duplicate_no_compromise`. |
| R34 | major | **Exact-wire retry конфликтует с ±5-мин freshness:** replay pre-check после 5a. | **closed D37:** replay pre-check до epoch/freshness; freshness только non-replay; stale exact replay → stored result. | `fscp_v2.md` §7.5a–7b/§16; `FCS2-3a-2`/`5a`/`5b`; vector `fscp_v2_message_replay`. |
| R35 | minor | **§16 error contract неполон:** нет unsupported_version/kdf_not_allowed/recover_key_envelope_invalid. | **closed:** коды добавлены в §16/decision record. | `fscp_v2.md` §16; `fcs2_decision_record.md` §2; `FCS2-3a-1`. |
| R36 | minor | **§7 пропускает шаг 10; `uninitialized` даёт два разных класса; mixed-handshake bundle неоднозначен.** | **closed:** handshake — шаг 10; `uninitialized` — только `key_mismatch_suspect`; bundle — по §6.1 (present if any handshake). | `fscp_v2.md` §5.4/§6.1/§7/§16; `fscp_v2_wire_validator_v1`. |
| R37 | minor | **`handshake_session_conflict` недостижим; `first-recovery rule` не определён в спеке.** | **closed:** conflict удалён (mismatch → `envelope_rejected`); first-recovery определён в §10.3. | `fscp_v2.md` §5.4/§6.5/§10.3/§16/§17; vector `fscp_v2_first_recovery`. |

**Остаток.** Fresh independent re-review FSCP + security + architect; formal `FCS2-G0` closure — owner. Код FCS-2 не начат.

---

## 19. Revision 10 — applied after post-review closure (2026-11-27)

**Это запись reviser-прохода, не новый verdict.** `FCS2-G0` остаётся **not closed**: нужен fresh independent review и formal closure owner по D47; код FCS-2 не начат.

| ID | Severity | Finding | Closure | Where |
| --- | --- | --- | --- | --- |
| G1 | blocker | Password backup KDF uses account password; server sees it at login | **D40** client-only backup passphrase; account password/Auth hash never open backup | `fscp_v2.md` §10.1/§10.3; `e2e_security.md` §Backup passphrase |
| G2 | blocker | No normal v2 epoch rotation after cutover | **D41** §3.7; `FCS2-3a-3` | `fscp_v2.md` §3.7; `implementation_plan.md` §10A.1/§10A.8 |
| M1 | blocker | Stop list claimed R20–R37 open | closed R20–R37 not open; revision 10 stop conditions | `implementation_plan.md` §10A.5 |
| M2 | blocker | `ratchetState` lacked both epoch fields | state carries `initiatorKeyEpochId`/`responderKeyEpochId` | `fscp_v2.md` §5.4/§10.1 |
| M3 | blocker | Bundle rotation vs published bundle; no active bundle update | **D42** signed `bundleRevision` + `PUT .../bundle`; OPK/preview retention | `fscp_v2.md` §3.2/§3.3; `e2e_security.md` §Devices |
| M4 | blocker | Lease expiry not checked at send; private half deletion race | **D43** `expiresAt` in transaction; idempotency; atomic discard | `fscp_v2.md` §3.3/§7/§16 |
| M5 | blocker | `e2e_security.md` still 12 words/Ed25519 while plan claimed sync | 24 words/hybrid/backup passphrase sync | `e2e_security.md` |
| M6 | major | Exact-byte gaps: `POST epochs` signatures, unlock separator, optional/null | **D46** pins | `fscp_v2.md` §3.2/§3.5/§3.6/§6.1/§6.2/§8/§10.3 |
| M7 | major | Backup merge only sessions; no oversize policy | **D44** union/CAS/conflicts/limits | `fscp_v2.md` §10.1/§10.3/§16 |
| M8 | major | `PUT key-backup` missing companion/primary/watermark checks | **D45** companion/primary/watermark | `fscp_v2.md` §10.1/§10.3/§16 |
| M9 | major | `3b-2`/`3b-3` depend on server checks in `3a-2`; P7 slices undefined | dependencies/file-map/P7 slice note | `implementation_plan.md` §10A.2/§10A.8 |
| M10 | major | `4a`/`4c` server validation overlaps `3a-2` | `3a-2` dependency + file-map | `implementation_plan.md` §10A.2/§10A.8 |
| M11 | major | `KeyEpochPublicIdentity` ownership/import risk | **D48** portable type in `fscp_core`; mapping in `flora-messaging` | `implementation_plan.md` §10A.5 |
| M12 | major | Bare `security review` in agent DoD | agent checks vs human sign-off at G1/G2 | `implementation_plan.md` §10A.8 |
| M13 | major | Preview pad `+9` ambiguity | **D46** exact formula | `fscp_v2.md` §14 |
| U1 | unknown | G0 closure owner/date unnamed | **D47** FCS-2 program owner; date on closure | `implementation_plan.md` §10A.8; `execution_record.md` |

**Остаток.** Fresh independent review FSCP + security + architect; formal `FCS2-G0` closure owner/date (D47); D40–D48 applied; code not started.

---

## 20. Revision 11 — after fresh review M16–M23 (2026-11-27)

**Это запись reviser-прохода, не новый verdict.** `FCS2-G0` остаётся **not closed**; код FCS-2 не начат.

| ID | Severity | Status | Where |
| --- | --- | --- | --- |
| M16 initiator state | blocker | applied: initiator `ready` after `SK`/handshake send; responder first message without handshake accepted; `uninitialized` only no local state | `fscp_v2.md` §5.4/§6.1; vector `fscp_v2_initiator_ready` |
| M17 backup manifest | major | applied: `epochSetManifest` includes `status`; server recomputes `epochSetHashBase64Url`; mismatch `messaging.e2e.key_backup.manifest_mismatch` | `fscp_v2.md` §10.3/§16/§17; `e2e_security.md` §PUT key-backup; `FCS2-3a-1`/`3a-2` |
| M18 `4a`/`4c` ownership | major | applied: substeps/owners/contracts (`flora-content`, `flora-notifications`, `flora-chat-organizer`, `flora-messaging`) | `implementation_plan.md` §10A.1/§10A.5 |
| M19 `5a`/`5b`/`7a` size | major | applied: substeps with one exit each | `implementation_plan.md` §10A.1 |
| M20 `FCS2-2` skill | major | applied: `/flora-fscp-e2e` preflight | `implementation_plan.md` `FCS2-2` |
| M21 stale revision/codes | minor | applied: revision 10 refs; §10A.8 addendum + codes | `implementation_plan.md` |
| M22 media `chunkSize` | minor | applied: fixed `65536`; other values reject; media vector | `fscp_v2.md` §11/§17 |
| M23 KDF wording | major | applied: KDF/AEAD metadata; passphrase never leaves client | `implementation_plan.md` `FCS2-3a-2` |
| U1 G0 owner/date | unknown | resolved: role-owner `FCS-2 program owner`; date 2026-11-27; fresh independent re-review pending | `implementation_plan.md` §10A.8/§10A.9; `fcs2_decision_record.md` D47 |

**Остаток.** M16/M22/U1 resolved by user delegation (2026-11-27); fresh independent re-review and formal `FCS2-G0` closure evidence remain; D40–D48 applied; code not started.

---

## 21. Revision 12/13 — applied after fresh review (2026-11-27)

**Это запись reviser-прохода, не новый verdict.** `FCS2-G0` закрыт 2026-11-27 (role-owner D47) после revision 12/13 и final independent re-review (historical; **re-opened by D53 — §23**); код FCS-2 тогда считался разблокированным с `FCS2-2`; G1/G2 open.

| ID | Severity | Status | Where |
| --- | --- | --- | --- |
| S8 lease snapshot | blocker | applied: lease returns published active bundle (signed §3.2 form) + lease descriptor; sender verifies bundle signatures, OPK inclusion, owner and expiry; envelope copy remains empty-pool | `fscp_v2.md` §3.3/§4/§17; `FCS2-3a-1`/`3a-2`/`3b-1`/`6`; vector `fscp_v2_prekey_lease_snapshot` |
| S9 bundle revision | major | applied: registry retains previous active bundle revisions; client accepts older revision only with security-field equality; `PUT .../bundle` still `stored + 1` | `fscp_v2.md` §3.2/§6.5/§7.13/§7.16a/§17; `FCS2-3a-2`/`3b-1`/`6`; vector `fscp_v2_bundle_revision_inflight` |
| S10 manifest fields | blocker | applied: `epochSetManifest` uses §10.1 commitment field names; server recomputes byte-equality | `fscp_v2.md` §10.3; `FCS2-3a-1`/`3a-2`/`6`; vector `fscp_v2_backup_manifest` |
| S11 unlock binding | major | applied: payload binds `primaryKeyEpochId`/`epochSetRevision`; server checks outer `keyBackup.backupKeyId`/`backupRevision`/`primaryKeyEpochId`/`epochSetRevision`/`epochSetHash` | `fscp_v2.md` §10.3/§17; `FCS2-3a-1`/`3a-2`/`3b-2`/`6`; vector `fscp_v2_unlock_complete_backup_binding` |
| S12 client bundle fields | major | applied: client compares security fields §3.2; older `bundleRevision` accepted for in-flight wire; signatures checked on envelope copy | `fscp_v2.md` §3.2/§6.5/§7.13; `FCS2-3b-1`/`6` |
| S13 manifest coverage | major | applied: server checks self-consistency; client recomputes `epochSetHash` from all plaintext epochs after decrypt; cosmetic revision bump reject | `fscp_v2.md` §10.3/§17; `FCS2-3a-2`/`3b-2`/`6`; vector `fscp_v2_backup_manifest` |
| S14 unlock primary | major | applied: `unlock-complete` binds `primaryKeyEpochId`; outer `keyBackup` equality includes primary | `fscp_v2.md` §10.3/§17; `FCS2-3a-1`/`3a-2`/`3b-2`/`6` |
| S15 lease owner/expiry | minor | applied: sender checks `reservedByDeviceUuid == own deviceUuid` and `expiresAt > now`; `leaseId` opaque | `fscp_v2.md` §3.3/§4/§17; `FCS2-3a-2`/`3b-1`/`6` |
| S16 cosmetic revision | minor | applied: `epochSetRevision` increase with unchanged `epochSetHash` → `manifest_mismatch` | `fscp_v2.md` §10.3/§17; `FCS2-3a-2`/`6` |
| S17 merge revision | major | applied: `epochSetRevision` increments only when epoch set/hash changes; session-only merge preserves revision/hash | `fscp_v2.md` §10.1/§10.3; `FCS2-3b-2`/`6` |
| M24 G0/1b cycle | blocker | applied: 1b closes on docs applied/closure table; G0 closure separate | `implementation_plan.md` `FCS2-1b`/`FCS2-G0`/§10A.10 |
| M25 Auth step-up | blocker | applied: `flora-auth-contracts` port; Auth owner; messaging consumes result | `implementation_plan.md` `FCS2-3a-1`/`3a-2`/lanes |
| M26 media owner | blocker | applied: `4a-media` stays `flora-messaging`/`flora_messaging_contracts` | `implementation_plan.md` `FCS2-4a`/§10A.10 |
| M27 storage ownership | major | applied: `fscp_client` I/O-free; storage/import in `flora_client_fscp`/web/native via named port | `implementation_plan.md` `FCS2-3b-1` |
| M28 3b-1 deps | major | applied: bootstrap server negatives moved to `3a-1b` | `implementation_plan.md` `FCS2-3b-1`/`3a-1b` |
| M29 golden provenance | major | applied: independent harness generates; `documents/test-vectors/**` regenerate-only; pre-harness freeze in §17 | `implementation_plan.md` §10A.5/§10A.10 |
| M30 migration gates | major | applied: cargo test/clippy + `flora-migrate` up/down | `implementation_plan.md` `FCS2-3a-1` |
| M31 canary | major | applied: D50 recorded — stages 1/10/50/100%, exact exit/abort thresholds | `implementation_plan.md` `FCS2-7b`/G2; D50 |
| M32 activation artifact | major | applied: release build `--features fcs2` + v1 absence on artifact | `implementation_plan.md` `FCS2-7b`/G2 |
| M33 legacy client | major | applied: min supported version/forced update tied to G2 | `implementation_plan.md` `FCS2-7b`/G2 |
| M34 ADR §4.4/§6 | major | applied: D24 includes §4.4; D25 §6; ADR-26 §3 recorded as non-exhaustive in D24 (ADR-26 not edited) | `fcs2_decision_record.md` D24/D25; `FCS2-0` |
| M35 profile | minor | applied: v1-reject in `fcs2` profile; default unchanged/tested | `implementation_plan.md` `FCS2-5a` |
| M36 group data | minor | applied: D52 operator query (`group_conversations`/`group_messages`) | `implementation_plan.md` `FCS2-4b`/`7b`; D52 |
| M37 critical path | minor | applied: `3a-3` parallel to `3b-2`/`3b-3` | `implementation_plan.md` §10A.5 |
| M38 audit franking | minor | applied: franking receipt/server keys in audit package | `implementation_plan.md` `FCS2-7a` |

**Остаток.** S8–S17/M24–M38 applied; D49–D52 recorded; `FCS2-G0` closed 2026-11-27 (historical; **re-opened by D53 — §23**); G1/G2 open; code start was later blocked.

---

## 22. Revision 14 — applied after fresh review (2026-11-27)

**Это запись reviser-прохода, не новый verdict.** **Historical:** `FCS2-G0` closed 2026-11-27 (D47) and was later **re-opened by D53** (§23/§24); code does not start at `FCS2-2`. Mapping к review report этого прохода: R38–R45 = M1–M8.

| ID | Review id | Severity | Status | Where |
| --- | --- | --- | --- | --- |
| R38 server registry mandatory | M1 | blocker | applied: §7 step 5 registry record mandatory; step 13 no registry-absence fallback; server-side TOFU absent; golden negative | `fscp_v2.md` §7/§17; `FCS2-3a-2`/`FCS2-6` |
| R39 v2draft/`hazmat` | M2 | major | docs-only/future: retirement and workspace `ml-kem` without `hazmat` are `FCS2-2` requirements; current workspace still uses `hazmat` — no current-state claim | `implementation_plan.md` `FCS2-2`/`G1`; `fscp_v2.md` §17 |
| R40 `flora-client-web` feature | M3 | major | applied: `fcs2` feature/passthrough and wasm gate owned by `FCS2-5a`; `FCS2-2` builds only `fscp-*` | `implementation_plan.md` `FCS2-2`/`FCS2-5a`/§10A.5 |
| R41 franking receipt registry anchor | M4 | major | applied: `serverSigningPublicKey` byte-equals registry key for `serverKeyId`; unknown/mismatch → `unverifiable`; vector | `fscp_v2.md` §15/§17; `FCS2-4c`/`FCS2-6` |
| R42 complete error-code list | M5 | major | applied: full `fscp_v2.md` §16/D45 list in `FCS2-3a-1`/§10A.3 + contract test | `implementation_plan.md` `FCS2-3a-1`/§10A.3 |
| R43 ratchet-tuple dedupe ownership | M6 | major | applied: server keeps `(senderUserUuid, messageUuid)` + exact wire; `(sessionId, dhPublic, n)` client-side `FCS2-3b-1` | `implementation_plan.md` `FCS2-3a-2`/`FCS2-3b-1` |
| R44 `no_std` gate | M7 | minor | applied: `--no-default-features` wasm gate in `FCS2-2` | `implementation_plan.md` `FCS2-2` |
| R45 `FCS2-4b` G1 | M8 | minor | applied: disable-only evidence named in `FCS2-G1` | `implementation_plan.md` `FCS2-G1`/`FCS2-4b` |

**Остаток.** R38–R45 applied; `FCS2-G0` was closed 2026-11-27 (historical; **re-opened by D53 — §23/§24**); G1/G2 open; code start was later blocked.

---

## 23. Revision 15 — applied after fresh review (2026-11-27)

**Это запись reviser-прохода, не новый verdict.** Revision 15 applied (historical; superseded by §24/§25); `FCS2-G0` remains **re-opened**; closure was pending final independent FCSp/security/architect review of revision 16 (historical; current gate — revision 17, §25); code `FCS2-2` does not start; G1/G2 open.

| ID | Hole | Severity | Status | Where |
| --- | --- | --- | --- | --- |
| B1 | `flora_gate_missing` | blocker | applied: `FCS2-1b` re-opened; `FCS2-1g` added; G0 re-opened pending revision 15 review; no hardcoded r13 in D51/audit evidence (D53) | `implementation_plan.md` `FCS2-1b`/`FCS2-1g`/`FCS2-G0`/§10A.4/§10A.5/§10A.11; `fcs2_decision_record.md` D53; `status_matrix.md`; `execution_record.md`; `human_gates_closure.md` |
| B2 | `risk_unaddressed` | blocker | applied: account identity public keys are security fields in bundle preimages/retained equality/client comparison/server registry; rebind → key-change warning + verified reset (D54) | `fscp_v2.md` §3.2/§6.5/§7; `e2e_security.md` §UserDeviceKey; vector `fscp_v2_bundle_identity_rebind` |
| B3 | `risk_unaddressed` | blocker | applied: lease/recipient `userUuid`/`deviceUuid`/`deviceKeyId` equalities before Encaps (D55) | `fscp_v2.md` §3.3/§4 step 0; vector `fscp_v2_lease_bundle_identity` |
| M1 | `contradiction` | major | applied: multi-record recovery block/API marked v1 historical; one current v2 record explicit | `e2e_security.md` §Правила для нескольких epochs/§API contracts |
| M2 | `contradiction` | major | applied: v1 KDF table marked historical; v2 minimums 64 MiB/3 and 64 MiB/4 + v2 AAD domains | `e2e_security.md` §KDF-параметры; `fscp_v2.md` §10.1/§10.2 |
| M3 | `dod_missing` | major | applied: `primaryKeyEpochId` in `3a-2`/`3b-2` outer equality and unlock vector | `implementation_plan.md` `FCS2-3a-2`/`3b-2`/§10A.10; `fscp_v2.md` §17 |
| M4 | `zone_overlap` | major | applied: `3a-3` file-map; shared client/backup files sequential after `3b-2` | `implementation_plan.md` §10A.2/§10A.5 |
| M5 | `dod_missing` | major | applied: limit basis = canonical JSON UTF-8 before base64/AEAD; body/entry/bundle/wire bases fixed (D56) | `fscp_v2.md` §7/§10.1/§10.2/§17; vectors `fscp_v2_limits_basis`/`fscp_v2_backup_limits` |
| M6 | `dod_missing` | major | applied: v2 disclosure tuple/bundle/verification defined (D57); sealed jury transport — FGP | `fscp_v2.md` §15/§17; vector `fscp_v2_franking_disclosure` |
| M7 | `contradiction` | major | applied: status matrix split into historical log + current status; r14/r15 added; closure only at r13 (historical) | `status_matrix.md`; `execution_record.md`; `human_gates_closure.md` |
| M8 | `dod_missing` | major | applied: device-bound pre-key material loss accepted in §3.1 (D58) | `fcs2_decision_record.md` §3.1; `fscp_v2.md` §10.1/§18 |
| M9 | `dod_missing` | major | applied: `409 messaging.e2e.wire.recipients_incomplete` + client re-fetch/rebuild/new `messageUuid` (D59) | `fscp_v2.md` §7 step 8/§16/§17; `e2e_security.md` race rule; vector `fscp_v2_recipients_incomplete` |
| M10 | `contradiction` | major | applied: skipped cap 512, jump 512; fits 96 KiB encoded session cap (D60; D62 supersedes the 128 KiB number) | `fscp_v2.md` §5.3/§10.1/§18; vector `fscp_v2_skipped_cap` |
| M11 | `dod_missing` | major | applied: D2D envelope ≤ 4 MiB, per-epoch ≤ 4 MiB at r15 (D61), subset transfer, oversize code; **D65 (r17) lowers per-epoch plaintext to 2 MiB** | `fscp_v2.md` §7 basis/§10.4/§16/§17; vector `fscp_v2_d2d_envelope_limit` |
| m1 | `contradiction` | minor | applied: `sessionId` checked after DH/KEM, before state/decrypt | `fscp_v2.md` §4 step 4 |
| m2 | `contradiction` | minor | applied: duplicate `fscp_v2_backup_manifest` removed | `fscp_v2.md` §17 |
| m3 | `dod_missing` | minor | applied: §10A.3 and record §2 code lists completed to full §16 | `implementation_plan.md` §10A.3; `fcs2_decision_record.md` §2 |
| m4 | `flora_frozen` | minor | applied: D24 adds ADR-21 §2 recovery row + blanket supersede; ADRs not edited | `fcs2_decision_record.md` D24 |
| m5 | `contradiction` | minor | applied: §7.13 names derived `senderDeviceKeyId`; wire has no such field | `fscp_v2.md` §7 step 13; `e2e_security.md` §Server-side validation |

**Остаток (historical; superseded by §24/§25).** B1–B3/M1–M11/m1–m5 applied; D53–D61 recorded; `FCS2-G0` **re-opened**, pending final independent review of revision 16 (`FCS2-1g`); code `FCS2-2` not started; G1/G2 open.

---

## 24. Revision 16 — applied after fresh review (2026-11-27)

**Это запись reviser-прохода, не новый verdict.** Revision 16 applies M12–M15/m1–m7 below (historical; superseded by §25); `FCS2-G0` remains **re-opened** pending final independent FCSp/security/architect review of revision 16 at that time (current gate — revision 17, §25); code `FCS2-2` does not start; G1/G2 open.

| ID | Hole | Severity | Status | Where |
| --- | --- | --- | --- | --- |
| M12 | `dod_missing` | major | applied: bounded backup budget (96 KiB encoded session, 256 sessions/epoch, 4 MiB epoch, 8 MiB plaintext, 12 MiB outer) + prune/413 boundary (D62) | `fscp_v2.md` §7/§10.1/§10.2/§18; `fcs2_decision_record.md` D44/D56/D62; vectors `fscp_v2_limits_basis`/`fscp_v2_backup_limits`/`fscp_v2_backup_budget_prune` |
| M13 | `dod_missing` | major | applied: D54/D55 in owning DoD — `3b-1` client identity-rebind + lease/recipient equality, `3a-2` server equality/negative | `implementation_plan.md` `FCS2-3a-2`/`3b-1`; vectors `fscp_v2_bundle_identity_rebind`/`fscp_v2_lease_bundle_identity` |
| M14 | `dod_missing` | major | applied: lease request `{recipientUserUuid, recipientDeviceUuid, recipientDeviceKeyId, idempotencyKey}`; `requested deviceKeyId` from request; `400 devices.prekey_lease_request_invalid` (D63) | `fscp_v2.md` §3.3/§4/§7/§16/§17; `3a-1`/`3a-2`/`3b-1`; vector `fscp_v2_prekey_lease_request` |
| M15 | `contradiction` | major | applied: inactive/revoked recipient → `409 recipients_incomplete`; structural malformed only 400; D59 amended | `fscp_v2.md` §7.8/§16/§17; `e2e_security.md` race rule; `3a-2` |
| m1 | `dod_missing` | minor | applied: `FCS2-1g` in docs-only list and P7 order | `implementation_plan.md` §10A.2 |
| m2 | `dod_missing` | minor | applied: four wire codes in record §2 and §10A.3 | `fcs2_decision_record.md` §2; `implementation_plan.md` §10A.3 |
| m3 | `contradiction` | minor | applied: KDF rows cite §10.1/§10.2; D55/D58 in Devices/Recovery backup | `e2e_security.md` §KDF-параметры/§Devices/§Recovery backup |
| m4 | `contradiction` | minor | applied: §22 marked historical, re-opened by D53 — §24 | `fscp_v2_review.md` §22 |
| m5 | `contradiction` | minor | applied: `createdAt` verified via HMAC; receipt metadata only `serverReceivedAt` | `fscp_v2.md` §15 |
| m6 | `dod_missing` | minor | applied: D2D subset fields/completion/atomic apply/partial failure/TTL/vector (D64) | `fscp_v2.md` §10.4/§16/§17; `3b-3`/`6`; vector `fscp_v2_d2d_subset_transfer` |
| m7 | `contradiction` | minor | applied: §22 R39 docs-only/future; current `hazmat` removal is `FCS2-2`, not current-state | `fscp_v2_review.md` §22; `implementation_plan.md` `FCS2-2` |

**Остаток.** M12–M15/m1–m7 applied; D62–D64 recorded; `FCS2-G0` **re-opened**, pending final independent review of revision 16 (`FCS2-1g`) (historical; superseded by §25); code `FCS2-2` not started; G1/G2 open.

**Historical status of this pass:** superseded by revision 17 (§25), which applied the final-review findings M16–M18/m8–m11 and set the current gate to revision 17.

## 25. Revision 17 — final review closure M16–M18/m8–m11 (2026-11-27) (historical; superseded by §26)

**Это запись reviser-прохода, не новый verdict.** Revision 17 applied M16–M18/m8–m11 below (historical; superseded by §26); `FCS2-G0` remains **re-opened** pending final independent FCSp/security/architect review of revision 18 at that time (current gate — §26); code `FCS2-2` does not start; G1/G2 open.

| ID | Hole | Severity | Status | Where |
| --- | --- | --- | --- | --- |
| M16 | `contradiction` | major | applied: current gate/status cites revision 17 (as of r17; current gate r18 — §26); revision 15/16 statements marked historical | `implementation_plan.md` §10A.4/§10A.5/§10A.10/§10A.11/§10A.12/§10A.13; `status_matrix.md`; `execution_record.md`; `human_gates_closure.md` |
| M17 | `dod_missing` | major | applied at r17: **D65 (amends D61)** — D2D per-epoch plaintext 2 MiB; 2 MiB + tag → ≈2.67 MiB base64 < 4 MiB envelope. At r17 the text allowed “epoch > 2 MiB → subsets (D64) or recovery phrase”; **corrected by revision 18 (M20): single epoch > 2 MiB → recovery phrase only** | `fscp_v2.md` §7/§10.4/§17; `FCS2-3a-2`/`3b-3`/`6`; vector `fscp_v2_d2d_envelope_limit` |
| M18 | `risk_unaddressed` | major | applied: **D66 (amends D62)** — auto-prune only fully unused own sessions (`sendN == 0`, `recvN == 0`, empty `skipped`, no locally recorded sent messages); used sessions only with explicit user confirmation + visible warning; decline → `413`, no write | `fscp_v2.md` §10.1/§18; decision record §3.1; `FCS2-3b-2`/`6`; vector `fscp_v2_backup_budget_prune` |
| m8 | `contradiction` | minor | applied: review header/verdict marked historical; G0 re-opened by D53 — §24/§25 | `fscp_v2_review.md` header/§25 |
| m9 | `contradiction` | minor | applied: §10A.11 limit statement marked historical; superseded by D62/D65 | `implementation_plan.md` §10A.11 |
| m10 | `contradiction` | minor | applied: subset digest conflict fixed to `409 messaging.e2e.devices.recover_key_subset_conflict`; `envelope_rejected` only local target checks | `fscp_v2.md` §10.4 |
| m11 | `contradiction` | minor | applied: `prekey_lease_request_invalid` moved to current v2 lifecycle/security group (D63) | `fscp_v2.md` §16 |

**Остаток (historical; superseded by §26).** M16–M18/m8–m11 applied; D65–D66 recorded; `FCS2-G0` **re-opened**, pending final independent review of revision 17 at that time; code `FCS2-2` not started; G1/G2 open.

## 26. Revision 18 — closing review closure M19/M20/m12–m14 (2026-11-27) (historical; superseded by §28/§29)

**Это запись reviser-прохода, не новый verdict.** Revision 18 applies M19/M20/m12–m14 below; at that pass `FCS2-G0` remained **re-opened** pending final independent FCSp/security/architect review of revision 18 (`FCS2-1g`); code `FCS2-2` did not start; G1/G2 open (closed 2026-11-28 — §29). No new wire and no new decision.

| ID | Hole | Severity | Status | Where |
| --- | --- | --- | --- | --- |
| M19 | `contradiction` | major | applied: §15 marked historical; current status is G0 re-opened and `FCS2-2` blocked until revision 18 review; “code may start” removed | `fscp_v2_review.md` §15/§26; `implementation_plan.md` §10A.4/§10A.14 |
| M20 | `dod_missing` | major | applied: D65 clarified — single epoch > 2 MiB → recovery phrase only (epoch indivisible; subsets D64 do not split an epoch); subsets only when every epoch ≤ 2 MiB but the full set exceeds one envelope; total staged > 8 MiB → recovery phrase; no new wire | `fscp_v2.md` §10.4/§17; decision record D61/D65; `FCS2-3a-2`/`3b-3`/`6`; vector `fscp_v2_d2d_envelope_limit` |
| m12 | `contradiction` | minor | applied: `e2e_security.md` primitive section cites revision 18 / current §26 | `e2e_security.md` §Выбранные примитивы |
| m13 | `contradiction` | minor | applied: §10A.6–§10A.13 marked historical; current status §10A.4/§10A.14 | `implementation_plan.md` §10A.5/§10A.12/§10A.13/§10A.14 |
| m14 | `contradiction` | minor | applied: §25 m8 cross-ref corrected to header/§25; header points to §25/§26 | `fscp_v2_review.md` header/§25 |

**Остаток (historical; superseded by §28/§29).** M19/M20/m12–m14 applied; D65 clarification recorded; no new D/wire; at that pass `FCS2-G0` was **re-opened**, pending final independent review of revision 18; code `FCS2-2` was not started; G1/G2 open.

## 27. Revision 19 — applied after plan review (2026-11-27) (historical; current: revision 21)

**Это запись reviser-прохода, не новый verdict.** Revision 19 applies the plan-review findings M1–M5/m1–m4: Python-harness provenance, media caps, self-copy epoch set, D2D single-envelope (D67; subsets post-G2), franking deferred (D68), status-block cleanup, `FCS2-1b`/`1g` closure wording, purity scan, §23–§26 citation. **Current status (revision 21; ledger M1–M8, M39–M48, M54–M56):** `FCS2-G0` remains **re-opened** pending the final independent FCS-2/security/architect review of revision 21 (`implementation_plan.md` §10A.4; §28); code `FCS2-2` does not start; G1/G2 open.

| ID | Hole | Status | Where |
| --- | --- | --- | --- |
| M1 | `dod_missing` | applied: Python harness must name ML-KEM/ML-DSA implementation (pinned library/version/license/upstream or from-scratch), prove no shared Rust code, pass self-test | `implementation_plan.md` §10A.15; `fscp_v2.md` §17 |
| M2 | `dod_missing` | applied: media caps image 5 MiB / voice 14 MiB / video 36 MiB; `size` vs stream length; oversize/mismatch negative | `fscp_v2.md` §11; `FCS2-4a`/`6` |
| M3 | `dod_missing` | applied: self-copy set = active devices of envelope `keyEpochId`; old-epoch devices not included and revoked at rotation | `fscp_v2.md` §3.3/§7.8; `FCS2-3a-2`/`3b-1`/`6` |
| M4 | `approach_inferior` | applied: D67 — G1/G2 single-envelope only; subsets D64 post-G2; full set > one envelope → recovery phrase | `fscp_v2.md` §10.4/§17/§18; `FCS2-3a-2`/`3b-3`/`6` |
| M5 | `scope_creep` | applied: D68 — franking v2 implementation deferred post-G2; G1/G2 disable-only; no receipt/server-key vectors in G1 | `fscp_v2.md` §15/§17; `FCS2-4c`/`7a`/`G1` |
| m1 | `contradiction` | applied: canonical current-status block at the top of plan/spec; earlier text marked historical | `implementation_plan.md` header; `fscp_v2.md` header |
| m2 | `contradiction` | applied: `FCS2-1b` closes on docs/closure table; `FCS2-1g` owns review/G0 evidence | `FCS2-1b`/`1g` |
| m3 | `flora_gate_missing` | applied: `node tools/check_fscp_purity.mjs` named in `FCS2-2` | `FCS2-2` |
| m4 | `contradiction` | applied: `FCS2-1g` cites §23–§26 and §27 | `FCS2-1g` |

## 28. Revision 21 — security panel closure M54–M56 (2026-11-28)

**Это запись reviser-прохода, не новый verdict.** Revision 21 applies the security-panel findings M54–M56 in place: stored exact replay precedence over the active-device registry and over the retained `bundleRevision` window (errata D37/D42), and D34 owner/date metadata. No new D, no new wire, no code. **Status at that pass: `FCS2-G0` was still open pending re-review** of revision 21 (`FCS2-1g`); `FCS2-2` did not start; G1/G2 open. Closed 2026-11-28 — §29.

| ID | Hole | Severity | Status | Where |
| --- | --- | --- | --- | --- |
| M54 | `contradiction` | major | applied: exact replay lookup `(senderUserUuid, messageUuid)` runs after structural checks and sender authentication, and before the active-device registry, epoch, freshness and OPK-state checks; byte-equal stored wire returns the stored result even for a `pending`/`revoked` sender device or non-current epoch; different wire → `409 messaging.e2e.wire.message_uuid_conflict`; no new record, OPK spend or re-sign | `fscp_v2.md` §7.5/§7.7/§7.13/§7.16a/§17; D37; `implementation_plan.md` `FCS2-1g`/`3a-2`/`3b-1`/`5a`/`5b`/`6`, §10A.4 |
| M55 | `contradiction` | major | applied: stored exact replay always returns the stored result regardless of the retained `bundleRevision` window; the 1800 s retained set governs only the first acceptance of a non-stored in-flight wire; after eviction the stored replay stays valid and a new send requires a new `messageUuid` | `fscp_v2.md` §3.2/§7.7/§7.13/§7.16a/§17 (`fscp_v2_bundle_revision_inflight`/`fscp_v2_message_replay_epoch`); D42; `implementation_plan.md` `FCS2-1g`/`3a-2`/`3b-1`/`5a`/`5b`/`6`, §10A.4 G1 |
| M56 | `dod_missing` | major | applied: D34 owner/date recorded (FCS-2 program owner + security; 2026-11-27; next touch — G2 audit D51); the §18 residual reference resolves; no cryptographic change | `fcs2_decision_record.md` D34; `fscp_v2.md` §18 |

**Остаток.** M54–M56 applied in place; D37/D42 errata and D34 metadata only; no new D/wire. **At that pass `FCS2-G0` was still open pending re-review** of revision 21 and code `FCS2-2` was not started; closed 2026-11-28 — §29; G1/G2 open.

## 29. FCS2-G0 closure — 2026-11-28

**Это запись closure, не новый verdict ревью.** Final independent panel over revision 21 — all three seats approve, 0 blockers / 0 majors:

| Seat | Verdict | Scope of the check |
| --- | --- | --- |
| FCS-2 reviewer | approve | revision-21 plan/spec closure, ledger M1–M8/M39–M58; F1/F2 closed by M57–M58 (`e2e_security.md` sync) |
| Security reviewer | approve | F-1/F-2/F-3 closed by M54–M56 (replay precedence, retained-window independence, D34 metadata) |
| Architect | approve | boundaries, gates, revision pointers |

**Reviewed state:** revision 21 (2026-11-28) — M54–M56 exact-replay errata D37/D42 + D34 owner/date, and the docs-only M57–M58 `e2e_security.md` sync; no new D, no new wire. **Evidence:** `implementation_plan.md` `## Findings` (M1–M8, M39–M58 verified), `execution_record.md` closure record, `npm run doc:lint` green, `npm run check:paths` green. **Result:** `FCS2-G0` closed 2026-11-28; code starts at `FCS2-2`; `FCS2-G1/G2` open; G2 remains human-only (D50–D52, D12). §28 remains the revision-21 security closure.
