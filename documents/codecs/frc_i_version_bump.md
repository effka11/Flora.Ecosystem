# FRC-I — поднятие версии битстрима (playbook)

**Status:** Operational  
**SoT формата:** [`frc_i.md`](./frc_i.md) §10  
**Продуктовый пайплайн:** [`codecs_image.md`](./codecs_image.md)

Этот документ — **как согласовать bump** wire-версии FRC-I со всеми артефактами репо.
Спецификация wire — только в `frc_i.md`; здесь чеклист, чтобы не сломать Web/Mobile декод.

---

## Симптом рассинхрона

`FrcICodec.load` в `@flora/frc-i` сравнивает:

| Источник | Поле |
| --- | --- |
| WASM `frc_i_version()` | `(BITSTREAM_VERSION << 8) \| ABI` |
| TS `FRC_I_BITSTREAM_VERSION` / `FRC_I_WASM_ABI_VERSION` | ожидаемые значения |

При несовпадении load бросает `Несовместимый FRC-I WASM` → Worker не декодит →
в apps/web все `FrcImage` (лента, аватары, чат) показывают «Не удалось загрузить фото»,
хотя `GET /api/auth/posts/images/…` остаётся **200**. Это **не** миграции БД.

---

## Что должно совпадать после freeze `vN`

| # | Артефакт | Где | Правило |
| --- | --- | --- | --- |
| 1 | Wire / decoder max | `products/frc/crates/frc_i` → `format::VERSION_MAX`, `BITSTREAM_VERSION` | = `N` |
| 2 | Спека | `documents/codecs/frc_i.md` Status + §10 | Frozen `vN`, decoder `v1..vN` |
| 3 | Реестр | `documents/codecs/codecs.md` строка FRC-I | frozen `vN` |
| 4 | TS gate | `products/frc/ts/src/index.ts` → `FRC_I_BITSTREAM_VERSION` | = `N` |
| 5 | TS contract test | `products/frc/ts/test/contracts.test.ts` | `toBe(N)` |
| 6 | WASM ABI | `frc-i-wasm` `frc_i_version` младший байт ↔ `FRC_I_WASM_ABI_VERSION` | сейчас `2`; bump ABI отдельно от wire |
| 7 | WASM artifact | `apps/web/public/frc/frc_i_wasm.wasm` | **не в git** (`.gitignore`); всегда пересобирать из workspace (`apps/web` `predev`/`prebuild` → `build_frc_i_wasm.ts`) |
| 8 | Goldens | `products/frc/crates/frc_i/tests/data/golden-vN-*.fri` | по правилам §10 (см. ниже) |
| 9 | Package / ecosystem | `products/frc/package.json` (+ `description` wire), корневой / `backend/flora_versions.json` | bump semver продукта `@flora/frc-i` при релизе (wire `N` ≠ `0.x.y-alpha`) |
| 10 | Contract fixtures | `artifacts/contract-fixtures/api-version.json` | **не править руками** — только регенерация из эталона (`agents.md`) |
| 11 | Mobile FFI + sniff | `frc-i-mobile-ffi` / Expo `flora-frc-i`; `apps/mobile/lib/frc_image_cache.ts` → `FRC_VERSION_MAX` | тот же Rust `frc-i`; `FRC_VERSION_MAX = FRC_I_BITSTREAM_VERSION`; native rebuild обязателен |

MIME `image/x-flora-frc-i` **не** несёт номер wire (`acceptsFrcI` смотрит только тип до `;`).
Совместимость — magic + byte версии в файле + gate `FrcICodec.load`.

**Кандидат линии без публичного encode.** `VERSION_MAX` и TS-gate могут
опережать публичный кодер: декодер читает новую версию всегда, TS-gate
`FRC_I_BITSTREAM_VERSION` следует за `VERSION_MAX`, а публичный `encode()`
остаётся на предыдущей, пока линия не заморожена. В этом состоянии спека
называет публичный frozen в версии Status, а `golden-vN-*` кандидата
фиксируется явным `encode_with_version(..., N)`. С линии v14 публичный
lossy-кодер пишет v14.

### Goldens (кратко из §10)

| Класс | Примеры | При bump `vN` |
| --- | --- | --- |
| Decode-freeze навсегда | `v1`, `v2`, `v6` | не трогать / не регенерировать |
| Legacy reference-encode | `v3`…`v5` | не «подгонять» под новый кодер; служебная regen только через `FRC_I_UPDATE_GOLDEN=1` |
| Immutable encode/decode freeze | `v7`…`v(N-1)` | не регенерировать; расхождение → новая версия, не правка файла |
| Текущий публичный кодер | `golden-vN-*.fri` | добавить/заморозить по §10 |

---

## Чеклист bump wire `v(N-1)` → `vN`

Делай **в одном PR** (или связке с явным DoD): TS gate и Rust `BITSTREAM_VERSION` меняются вместе.
Иначе после `predev` новый wasm + старый TS → пустые фото.

1. **Спека** — tool в `frc_i.md`, `VERSION_MAX = N`, decoder `v1..vN`, Status.
2. **Rust** — encode/decode; публичный lossy `encode()` пишет `N` (или остаётся на предыдущей версии, если `N` — decoder-only кандидат, см. ниже); старые — `encode_with_version` / CLI `--bitstream`.
3. **Goldens** — `golden-vN-*.fri` по §10; `cargo test -p frc-i --test golden`.
4. **TS** — `FRC_I_BITSTREAM_VERSION = N` + тест `toBe(N)` **в том же коммите**, что Rust `BITSTREAM_VERSION = N`.
5. **WASM** — пересобрать локально (не коммитить):  
   `npx tsx apps/web/scripts/build_frc_i_wasm.ts`  
   или `npm run predev` / `prebuild` в `apps/web`. Артефакт gitignored.
6. **Реестры semver продукта** — при релизе пакета: `products/frc/package.json`, `flora_versions.json`, `backend/flora_versions.json`; fixtures — только через regen-скрипт.
7. **codecs.md / codecs_image.md** — строка «frozen vN» (+ stamp `codecs.md` Version/Date при материальном изменении реестра).
8. **Mobile** — `FRC_VERSION_MAX = FRC_I_BITSTREAM_VERSION` в `apps/mobile/lib/frc_image_cache.ts` + native rebuild + encode/decode smoke.

### Минимальная проверка согласования (из корня репо, после сборки wasm)

```sh
# 0) собрать wasm (если ещё нет public/frc/frc_i_wasm.wasm)
npx tsx apps/web/scripts/build_frc_i_wasm.ts

# 1) TS constant == wasm high byte
node --import tsx -e "
import { readFileSync } from 'node:fs';
import { FrcICodec, FRC_I_BITSTREAM_VERSION, FRC_I_WASM_ABI_VERSION } from '@flora/frc_i';
const wasm = readFileSync('apps/web/public/frc/frc_i_wasm.wasm');
const c = await FrcICodec.load(new Response(wasm, { headers: { 'Content-Type': 'application/wasm' } }));
if (c.bitstreamVersion !== FRC_I_BITSTREAM_VERSION || c.abiVersion !== FRC_I_WASM_ABI_VERSION) {
  console.error({ ts: FRC_I_BITSTREAM_VERSION, abi: FRC_I_WASM_ABI_VERSION, wasm: c.bitstreamVersion, wasmAbi: c.abiVersion });
  process.exit(1);
}
console.log('FRC-I gate OK', { bitstream: c.bitstreamVersion, abi: c.abiVersion });
"

# 2) packages
npm run test --workspace=@flora/frc-i
cargo test -p frc-i --test golden
```

Если шаг 1 падает — **не** дебажить миграции/`post_images`: сначала gate.

---

## Что не трогать при bump

- Схему БД / миграции: opaque FRI bytes + `content_type`; wire bump ≠ ALTER.
- `artifacts/contract-fixtures/**` и `documents/test-vectors/**` руками.
- Immutable / decode-freeze goldens прошлых версий «под новый кодер» (таблица выше).
- `FRC_I_WASM_ABI_VERSION` — только при смене C ABI wasm-экспортов, не при каждом wire bump.

---

## Связанные пути

| Роль | Путь |
| --- | --- |
| Ядро | `products/frc/crates/frc_i` |
| WASM crate | `products/frc/crates/frc_i_wasm` |
| TS + gate | `products/frc/ts/src/index.ts` |
| Web worker | `apps/web/lib/frc_image_worker.ts` → `/frc/frc_i_wasm.wasm` |
| Сборка wasm | `apps/web/scripts/build_frc_i_wasm.ts` |
| Ingest (сервер) | `frc-i-integration` (тот же Rust `BITSTREAM_VERSION`) |
