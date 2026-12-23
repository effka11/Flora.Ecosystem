# Релиз Flora.Ecosystem

Источник версий — [`version`](../../version). Синхронизация — `npm run version:sync` ([`scripts/sync_version.mjs`](../../scripts/sync_version.mjs)).

## Версионируем модули, не apps

Единица версии и релиза — **модуль**: запись в `version` (`ecosystem` и `products.*` — `social`, `gov`, `mobile`, `fscp`, `frc-i`, `fira`). Каталоги `apps/*` — оболочки и отдельной релизной версии не имеют: их `package.json` и `app.json` только зеркалят версию модуля после `npm run version:sync`.

- Релиз модуля выпускается при любых изменениях в его зоне, даже если git-дифф затронул только клиентскую оболочку (например, только `apps/mobile`).
- Теги ставятся на модуль: `ecosystem/v<version>`, `social/v<version>`, `gov/v<version>` (+ `mobile/v<version>` при выпуске мобильного канала). Теги вида `apps/...` не создаются.

## Коммит-релиз

1. Обновить `version` — версии модулей: `ecosystem`, `products.social`, `products.gov`, при необходимости `products.mobile`, `products.fscp`, `products.frc-i`, `products.fira`.
   - **ecosystem** — корневой модуль: workspace `Cargo.toml` (`# synced-from-VERSION`), `packages/flora_client_core`, поле `api` в `api-version.json`.
   - **social** — продукт Social (API + web-оболочки `apps/web`, `apps/social_web`).
   - **gov** — модуль Gov (портал `apps/gov`, оболочка `apps/gov_web`).
   - **mobile** — мобильная оболочка `apps/mobile` (`package.json`, `app.json` `expo.version`), версия задаёт APK-канал. Стартовала с `0.12.0-alpha`, чтобы совпасть с уже установленным APK.
2. `npm run version:sync` — обновит `apps/web`, `apps/gov`, `apps/mobile` (+ `app.json`), `packages/flora_client_core`, `products/fscp` / `products/frc`, `flora_versions.json`, `backend/flora_versions.json`, `Cargo.toml` (`# synced-from-VERSION`).
3. Вручную:
   - `apps/mobile/app.json` — увеличить `expo.android.versionCode` на 1 (при bump `products.mobile`);
   - fallback-версии: `apps/web/lib/api_client.ts` (`NEXT_PUBLIC_APP_VERSION`), `apps/web/next.config.ts` (`ecosystem` / `products.social`), `apps/gov/lib/gov_api_client.ts` (`GOV_APP_VERSION`), `apps/mobile/lib/app_links.ts`, `apps/mobile/lib/avatar_upload.ts`, `apps/mobile/lib/community_avatar_upload.ts` (при bump `products.mobile`), `apps/social_web/view/src/content.rs` (`DOWNLOAD_LATEST` и тесты — при bump `products.mobile`);
   - `artifacts/contract-fixtures/api-version.json` — под новый `/version` (`ecosystem`, `products`, `api`);
   - `Cargo.lock` — обновить через `cargo metadata --offline` после bump `ecosystem`;
   - lockfiles (`package-lock.json`, `apps/web/package-lock.json`, `apps/gov/package-lock.json`) — версии workspace-пакетов (`@flora/client-core`, fscp/FRC) и корневые версии `flora-web` / `flora-gov` при их bump;
   - `readme.md` — имя APK `flora-v<version>.apk` (если указано).
4. Коммит (GPG): `chore(ecosystem): v<version> release`.

Теги:

```powershell
git tag -s ecosystem/v<version> -m "Flora.Ecosystem v<version>"
git tag -s social/v<version> -m "Flora Social v<version>"
git tag -s gov/v<version> -m "Flora Gov v<version>"
```

APK-канал (`flora-v<version>.apk`) следует `products.mobile`. Release REST — Cloudflare `social.*` (`EXPO_PUBLIC_API_URL`). Latest-указатель остаётся `flora.social-android-update.json` (URL зашит в уже установленных клиентах). Тег `social/v…` — продукт Social (API + Web).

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
.\scripts\deploy_flora_social.ps1

# Flora Gov (Next :3001) → VPS (nginx gov.* уже с social bootstrap)
.\scripts\deploy_flora_gov.ps1

# Android APK → apps/mobile/dist/flora-v<version>.apk
# (+ flora.social-android-update.json with versionCode / sha256 / sizeBytes)
.\scripts\mobile_release_android.ps1

# Publish APK + update.json + releases.json to Flora channel (VPS /var/www/flora-apk)
# Requires nginx /apk/ (bootstrap or apps/web/scripts/patch_nginx_apk_channel.sh)
.\scripts\mobile_release_android.ps1 -PublishChannel
```

Канал: `https://social.flora-s.net/apk/` (`releases.json` + `flora-v<version>.apk` для `/download`; `flora.social-android-update.json` указывает на зеркало `flora.social-v<version>-android-{sha8}.apk`, чтобы 0.12 catch-up/FCM прошли allowlist). Prefer `-PublishChannel` over manual upload. Повторная заливка той же версии под тем же каноническим именем требует purge CDN (`/apk/` immutable); sha8-зеркало даёт новый CDN-ключ.

**Signing:** use the same release keystore for every sideload APK; rotating the key breaks PackageInstaller self-updates.

Опционально — in-app уведомление о версии (после публикации APK; нужен для пользователей без silent-update permission / Android < 12):

```powershell
.\scripts\setup_app_update_broadcast.ps1
.\scripts\send_apk_auto_update.ps1 -Production -Confirm
```

Или одной командой после сборки: `.\scripts\mobile_release_android.ps1 -PublishChannel -BroadcastUpdate`

Подробности broadcast и silent update — [`apps/mobile/readme.md`](../../apps/mobile/readme.md).

## Чеклист

- [ ] `version` — модули `ecosystem`, `products.social`, `products.gov` (+ `mobile` / `fscp` / `frc-i` / `fira` при bump)
- [ ] `npm run version:sync`
- [ ] `apps/mobile/app.json` — `versionCode` +1 (при bump `products.mobile`)
- [ ] Fallback-версии (Web: `api_client.ts`, `next.config.ts`; Gov: `gov_api_client.ts`; Mobile: `app_links.ts`, `avatar_upload.ts`, `community_avatar_upload.ts`; `/download`: `content.rs` и тесты — при bump `products.mobile`)
- [ ] `api-version.json`, `Cargo.lock`, lockfiles при bump
- [ ] `readme.md` — имя APK / ссылка на `/download`
- [ ] `cargo` fmt / clippy / test (+ `validate-architecture-rust` при необходимости)
- [ ] `npm run ci`
- [ ] `git commit -S` — `chore(ecosystem): v<version> release`
- [ ] Теги `ecosystem/v<version>`, `social/v<version>`, `gov/v<version>` (+ `mobile/v<version>` при bump mobile) (push на remote)
- [ ] `scripts/deploy_flora_social.ps1` (API + web)
- [ ] `scripts/deploy_flora_gov.ps1` (Gov Next :3001)
- [ ] nginx `/apk/` на VPS (если ещё не пропатчен)
- [ ] `scripts/mobile_release_android.ps1 -PublishChannel`
- [ ] `send_apk_auto_update.ps1` (рекомендуется: fallback UX)
