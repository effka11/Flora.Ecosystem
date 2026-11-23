# Релиз Flora.Ecosystem

Источник версий — [`version`](../../version). Синхронизация — `npm run version:sync` ([`scripts/sync_version.mjs`](../../scripts/sync_version.mjs)).

## Коммит-релиз

1. Обновить `version` (`ecosystem`, `products.social`, `products.gov`, `products.mobile`; при необходимости `products.fscp` / `products.frc-i` / `products.fira`).
   - **social** — продукт Social (API + `apps/web`).
   - **gov** — портал `apps/gov`.
   - **mobile** — оболочка `apps/mobile` (`package.json`, `app.json` `expo.version`). Стартовала с `0.12.0-alpha`, чтобы совпасть с уже установленным APK.
2. `npm run version:sync` — обновит `apps/web`, `apps/gov`, `apps/mobile` (+ `app.json`), `packages/flora_client_core`, `products/fscp` / `products/frc`, `flora_versions.json`, `backend/flora_versions.json`, `Cargo.toml` (`# synced-from-VERSION`).
3. Вручную:
   - `apps/mobile/app.json` — увеличить `expo.android.versionCode` на 1;
   - fallback-версии в `apps/mobile/lib/api.ts`, `app_links.ts`, `avatar_upload.ts`, `community_avatar_upload.ts`, `apps/web/lib/fscp/client_core.ts`, `apps/web/next.config.ts`, `apps/gov/lib/gov_api_client.ts` (`GOV_APP_VERSION`);
   - `artifacts/contract-fixtures/api-version.json` — под новый `/version` (ecosystem / products / api);
   - lockfiles (`package-lock.json`, `apps/web/package-lock.json`, `apps/gov/package-lock.json`) — версии workspace-пакетов fscp/FRC при их bump; корень `flora-gov` при bump `products.gov`;
   - `readme.md` — имя APK `flora-v<version>.apk`.
4. Коммит (GPG): `chore(ecosystem): v<version> release`.

Теги:

```powershell
git tag -s ecosystem/v<version> -m "Flora.Ecosystem v<version>"
git tag -s social/v<version> -m "Flora Social v<version>"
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

Для релиза retry-safe Auth refresh обязателен отдельный
[`auth_session_rollout.md`](auth_session_rollout.md): migration-first,
двухфазное включение, canary/soak и drain-rollback.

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

Подробности broadcast и silent update — [`apps/mobile/README.md`](../../apps/mobile/README.md).

## Чеклист

- [ ] `version` — `ecosystem`, `products.social`, `products.gov`, `products.mobile` (+ `fscp` / `frc-i` / `fira` при bump)
- [ ] `npm run version:sync`
- [ ] `apps/mobile/app.json` — `versionCode` +1
- [ ] Fallback-версии (Mobile: `api.ts`, `app_links.ts`, `avatar_upload.ts`, `community_avatar_upload.ts`; Web: `client_core.ts`, `next.config.ts`)
- [ ] `api-version.json` (+ lockfiles при bump fscp/FRC)
- [ ] `readme.md` — имя APK / ссылка на `/download`
- [ ] `cargo` fmt / clippy / test (+ `validate-architecture-rust` при необходимости)
- [ ] `npm run ci`
- [ ] `git commit -S` — `chore(ecosystem): v<version> release`
- [ ] Теги `ecosystem/v<version>`, `social/v<version>` (push на remote)
- [ ] `scripts/deploy_flora_social.ps1` (API + web)
- [ ] `scripts/deploy_flora_gov.ps1` (Gov Next :3001)
- [ ] nginx `/apk/` на VPS (если ещё не пропатчен)
- [ ] `scripts/mobile_release_android.ps1 -PublishChannel`
- [ ] `send_apk_auto_update.ps1` (рекомендуется: fallback UX)
