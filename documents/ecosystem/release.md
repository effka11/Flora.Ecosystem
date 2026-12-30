# Релиз Flora.Ecosystem

Источник версий — [`version`](../../version). Синхронизация — `npm run version:sync` ([`scripts/sync_version.mjs`](../../scripts/sync_version.mjs)).

## Формат `version`

В корневом `version` ключи и значения пишутся underscore-токенами (`frc_i`, `flora_trellis`, `0_16_0_alpha`):

```json
{
  "ecosystem": "0_16_0_alpha",
  "products": {
    "social": "0_16_0_alpha",
    "gov": "0_16_0_alpha",
    "fsa": "0_1_0_alpha",
    "fscp": "0_6_0_alpha",
    "frc_i": "0_7_0_alpha",
    "fira": "0_2_0_alpha"
  },
  "libraries": {
    "flora_trellis": "0_1_0_alpha",
    "flora_tokens": "0_1_0_alpha",
    "render_contracts": "0_1_0_alpha",
    "service_auth": "0_1_0_alpha",
    "view_id": "0_1_0_alpha"
  }
}
```

`npm run version:sync` нормализует токены в канонический semver и hyphen-ключи (`0_16_0_alpha` → `0.16.0-alpha`, `frc_i` → `frc-i`, `flora_trellis` → `flora-trellis`) для `package.json`, `app.json`, `Cargo.toml` и зеркал `flora_versions.json` / `backend/flora_versions.json`. Контракт `/version` (`artifacts/contract-fixtures/api-version.json`) и теги остаются в каноническом semver.

## Версионируем модули и продукты, не apps

Единица версии и релиза — **модуль/продукт/библиотека**: запись в `version` (`ecosystem`, `products.*` — `social`, `gov`, `fsa`, `fira`, `fscp`, `frc_i` и другие продукты, `libraries.*` — host-neutral библиотеки `libs/*`). Каталоги `apps/*` — оболочки и отдельной релизной версии не имеют: их `package.json` и `app.json` только зеркалят версию модуля после `npm run version:sync`.

- **ecosystem** версионируется отдельно как корневой модуль: workspace `Cargo.toml` (`# synced-from-VERSION`), `packages/flora_client_core`, поле `api` в `api-version.json`.
- **social** — продукт Social (API + web-оболочки `apps/web`, `apps/social_web` + Android-клиент `apps/mobile`); версия задаёт APK-канал.
- **gov** — модуль Gov (портал `apps/gov`, оболочка `apps/gov_web`).
- **functional-продукты** — `fsa`, `fira`, `fscp`, `frc_i` (FRC-I / FRI) и другие продукты; их версии живут в `products.*`, а пакеты продуктов (`@flora/fscp`, `@flora/frc-i`) зеркалят их после `npm run version:sync`.
- **libraries** — host-neutral библиотеки `libs/*` (`flora_trellis`, `flora_tokens`, `render_contracts`, `service_auth`, `view_id` — underscore-ключи `version`) версионируются в `libraries.*` и пишутся в `libs/<dir>/Cargo.toml` (`version = "..." # synced-from-VERSION`) после `npm run version:sync`; на старте все библиотеки — `0_1_0_alpha` (канонический `0.1.0-alpha`).
- Теги ставятся на модуль/продукт/библиотеку: `ecosystem/v<version>`, `social/v<version>`, `gov/v<version>`, для functional-продуктов — `<product>/v<version>` (например, `fsa/v…`, `fira/v…`, `fscp/v…`, `frc-i/v…`), для библиотек — `<library>/v<version>` (например, `flora-trellis/v0.1.0-alpha`). Теги вида `apps/...` и `mobile/...` не создаются.

## 0.16.0 — Social web на Leptos (обязательное условие релиза)

`0.16.0` выходит с **Leptos-фронтом**: `social.*` / `origin.*` отдаёт Rust-шелл `apps/social_web` (`social-web-server` + `social-messaging-server` + wasm route-group `social`/`messaging`), а не Next.js `apps/web`. Next.js остаётся только rollback-путём. Релиз `0.16.0` не считается выпущенным, пока все пункты ниже не закрыты:

- [x] Собраны релизные бинарники: `cargo build --release -p social-web-server -p social-messaging-server`.
- [x] Собраны wasm-ассеты: `node tools/wasm_assets.mjs --profile release --features hydrate --route-group social --out artifacts/p6-1/social-assets` и `node tools/wasm_assets.mjs --profile release --features chat --route-group messaging --out artifacts/p6-2/chat-assets`; на VPS заданы `SHELL_WASM_ASSETS_DIR` / `MESSAGING_WASM_ASSETS_DIR`.
- [x] `social-web-server` и `social-messaging-server` работают на VPS под systemd с env из [`apps/_shared/server/readme.md`](../../apps/_shared/server/readme.md) и [`apps/social_web/messaging_server/readme.md`](../../apps/social_web/messaging_server/readme.md); nginx `social.*` / `origin.*` → shell, messaging origin — отдельный upstream; TLS — на nginx.
- [ ] Прод-smoke Leptos-фронта: `/login`, `/feed`, `/rules`, `/profile/{username}`, `/messages` (hydrate + chat wasm), cookie/CSRF/CSP.
- [ ] Rollback проверен: `SHELL_ROUTE_*=0` / nginx → Next.js `:3000` возвращает прежний фронт.

## Коммит-релиз

1. Обновить `version` — underscore-ключи и значения для модулей/продуктов/библиотек: `ecosystem`, `products.social`, `products.gov`, при необходимости `products.fsa`, `products.fira`, `products.fscp`, `products.frc_i`, `libraries.flora_trellis`, `libraries.flora_tokens`, `libraries.render_contracts`, `libraries.service_auth`, `libraries.view_id` (`0_16_0_alpha`, `0_1_0_alpha`).
2. `npm run version:sync` — нормализует токены `version` в канонический semver/hyphen-ключи и обновит `apps/web`, `apps/gov`, `apps/mobile` (`apps/web` и `apps/mobile` ← `products.social`, `apps/gov` ← `products.gov`, `apps/mobile/app.json` `expo.version`), `packages/flora_client_core`, `products/fscp` / `products/frc`, `libs/*/Cargo.toml` (`libraries.*`), `flora_versions.json`, `backend/flora_versions.json`, `Cargo.toml` (`# synced-from-VERSION`).
3. Вручную:
   - `apps/mobile/app.json` — увеличить `expo.android.versionCode` на 1 при bump `products.social` (версия Android-клиента и APK равна `products.social`);
   - fallback-версии: `apps/web/lib/api_client.ts` (`NEXT_PUBLIC_APP_VERSION`), `apps/web/next.config.ts` (`ecosystem` / `products.social`), `apps/gov/lib/gov_api_client.ts` (`GOV_APP_VERSION`), `apps/mobile/lib/app_links.ts`, `apps/mobile/lib/avatar_upload.ts`, `apps/mobile/lib/community_avatar_upload.ts` (при bump `products.social`), `apps/social_web/view/src/content.rs` (`DOWNLOAD_LATEST` и тесты — при публикации нового APK, версия которого следует `products.social`);
   - `artifacts/contract-fixtures/api-version.json` — под новый `/version` (`ecosystem`, `products`, `api`);
   - `Cargo.lock` — обновить через `cargo metadata --offline` после bump `ecosystem`;
   - lockfiles (`package-lock.json`, `apps/web/package-lock.json`, `apps/gov/package-lock.json`) — версии workspace-пакетов (`@flora/client-core`, fscp/FRC) и корневые/зеркальные версии `flora-web` / `flora-gov` / `@flora/mobile` при их bump;
   - `readme.md` — имя локального APK `flora_social_<version с _>.apk` (если указано).
4. Коммит (GPG): `chore(ecosystem): v<version> release`.

Теги:

```powershell
git tag -s ecosystem/v<version> -m "Flora.Ecosystem v<version>"
git tag -s social/v<version> -m "Flora Social v<version>"
git tag -s gov/v<version> -m "Flora Gov v<version>"
# functional-продукт: <product>/v<version>, например:
git tag -s frc-i/v<version> -m "Flora FRC-I v<version>"
```

APK-канал (`flora-v<version>.apk`) следует `products.social`. Release REST — Cloudflare `social.*` (`EXPO_PUBLIC_API_URL`). Latest-указатель остаётся `flora.social-android-update.json` (URL зашит в уже установленных клиентах). Тег `social/v…` — продукт Social (API + Web + Android).

## Перед релизом

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pwsh ./tools/validate_architecture_rust.ps1
npm run ci
```

В коммит не включать: `obj/`, `bin/`, `.env`, `secrets/`, `google-services.json`, `scripts/broadcast.env`, `.next/`, `node_modules/`.

## После коммита

```powershell
# Flora Social (API + web) → VPS
# ВНИМАНИЕ 0.16.0: web-часть — Leptos shell (apps/social_web), см. гейт
# «0.16.0 — Social web на Leptos» выше. deploy_flora_social.ps1 сейчас катит Next.js (:3000)
# и для релиза 0.16.0 недостаточен.
.\scripts\deploy_flora_social.ps1

# Flora Gov (Next :3001) → VPS (nginx gov.* уже с social bootstrap)
.\scripts\deploy_flora_gov.ps1

# Android APK → apps/mobile/dist/flora_social_<version с _>.apk (единственный файл; version = products.social)
# (+ artifacts/mobile/flora.social-android-update.json with versionCode / sha256 / sizeBytes)
.\scripts\mobile_release_android.ps1

# Publish APK + update.json + releases.json to Flora channel (VPS /var/www/flora-apk)
# Requires nginx /apk/ (bootstrap or apps/web/scripts/patch_nginx_apk_channel.sh)
.\scripts\mobile_release_android.ps1 -PublishChannel
```

Локально сборка оставляет в `apps/mobile/dist/` только `flora_social_<version с _>.apk` (например, `flora_social_0_16_0_alpha.apk`), а манифест — в `artifacts/mobile/flora.social-android-update.json`. На канал `https://social.flora-s.net/apk/` (`releases.json` + `flora-v<version>.apk` для `/download`; `flora.social-android-update.json` указывает на зеркало `flora.social-v<version>-android-{sha8}.apk`, чтобы 0.12 catch-up/FCM прошли allowlist) `-PublishChannel` заливает тот же файл под совместимыми remote-именами. Prefer `-PublishChannel` over manual upload. Повторная заливка той же версии под тем же каноническим именем требует purge CDN (`/apk/` immutable); sha8-зеркало даёт новый CDN-ключ.

**Signing:** use the same release keystore for every sideload APK; rotating the key breaks PackageInstaller self-updates.

Опционально — in-app уведомление о версии (после публикации APK; нужен для пользователей без silent-update permission / Android < 12):

```powershell
.\scripts\setup_app_update_broadcast.ps1
.\scripts\send_apk_auto_update.ps1 -Production -Confirm
```

Или одной командой после сборки: `.\scripts\mobile_release_android.ps1 -PublishChannel -BroadcastUpdate`

Подробности broadcast и silent update — [`apps/mobile/readme.md`](../../apps/mobile/readme.md).

## Чеклист

- [ ] `version` — underscore-ключи/значения: `ecosystem`, `products.social`, `products.gov`, (+ `fsa` / `fira` / `fscp` / `frc_i` и другие продукты, + `libraries.flora_trellis` и другие библиотеки при bump)
- [ ] `npm run version:sync`
- [ ] `apps/mobile/app.json` — `versionCode` +1 (при bump `products.social`)
- [ ] Fallback-версии (Web: `api_client.ts`, `next.config.ts`; Gov: `gov_api_client.ts`; Mobile: `app_links.ts`, `avatar_upload.ts`, `community_avatar_upload.ts` — при bump `products.social`; `/download`: `content.rs` и тесты — при публикации нового APK)
- [ ] `api-version.json`, `Cargo.lock`, lockfiles при bump
- [ ] `readme.md` — имя APK / ссылка на `/download`
- [ ] `cargo` fmt / clippy / test (+ `validate-architecture-rust` при необходимости)
- [ ] `npm run ci`
- [ ] `git commit -S` — `chore(ecosystem): v<version> release`
- [ ] Теги `ecosystem/v<version>`, `social/v<version>`, `gov/v<version>` (+ `<product>/v<version>` при bump продукта) (push на remote)
- [ ] `scripts/deploy_flora_social.ps1` (API + web)
- [ ] **0.16.0:** Social web отдаётся Leptos-шеллом (`apps/social_web`), не Next.js — все пункты гейта «0.16.0 — Social web на Leptos» закрыты (бинарники + wasm `social`/`messaging` + systemd/nginx + прод-smoke + rollback)
- [ ] `scripts/deploy_flora_gov.ps1` (Gov Next :3001)
- [ ] nginx `/apk/` на VPS (если ещё не пропатчен)
- [ ] `scripts/mobile_release_android.ps1 -PublishChannel`
- [ ] `send_apk_auto_update.ps1` (рекомендуется: fallback UX)
