# `tools/baseline/vitals` — Lighthouse → vitals adapter

Opt-in adapter for [`tools/baseline`](../readme.md). It converts a standard **Lighthouse JSON report** into the vitals contract consumed by `run_baseline.mjs --vitals`.

Not an npm workspace: this directory is outside `"workspaces"` (root: `apps/mobile`, `packages/*`, `products/fscp`, `products/frc`), so **root `package.json` and `package-lock.json` are untouched** and no dependency version is invented here.

## Why an adapter

Lighthouse is Chromium-only and its version drifts. Pinning it in this repo would mean inventing version ranges and churning the lockfile for a measurement tool. Instead the runner is invoked through `npx`, and this adapter owns only the **deterministic JSON transform**, which is covered by `--self-test`.

## Usage

```sh
# 1. Which flags does the profile need? (form factor, throttling, CPU multiplier)
node tools/baseline/vitals/collect_vitals.mjs --print-flags --profile web-ci

# 2. Produce the Lighthouse report with the printed flags
npx lighthouse http://127.0.0.1:3000/ --only-categories=performance \
  --preset=desktop --throttling-method=simulate \
  --throttling.rttMs=150 --throttling.throughputKbps=1600 --throttling.uploadThroughputKbps=750 \
  --throttling.cpuSlowdownMultiplier=1 --output=json --output-path=stdout > lighthouse-web-ci.json

# 3. Convert to the vitals contract
node tools/baseline/vitals/collect_vitals.mjs --from-lighthouse lighthouse-web-ci.json \
  --profile web-ci --scenario feed --commit "$(git rev-parse HEAD)" --out vitals-web-ci-feed.json

# 4. Feed it into the main runner
node tools/baseline/run_baseline.mjs --profile web-ci --url http://127.0.0.1:3000/ \
  --vitals vitals-web-ci-feed.json
```

Checks that run without a browser:

```sh
node tools/baseline/vitals/collect_vitals.mjs --self-test   # transform fixtures
node tools/baseline/vitals/collect_vitals.mjs --dry-run --profile web-ci --scenario feed
```

## Profiles covered

| Profile | Lighthouse settings |
| --- | --- |
| `web-ci` | desktop preset, CPU ×1, 4G simulate |
| `web-mobile` | mobile, CPU ×1, 4G simulate |
| `web-mobile-low-end` | mobile, CPU ×4, 4G simulate |

`web-webkit`, `server-ref`, `desktop-ref`, `mobile-ref`, `mobile-low-end` are rejected with an explicit error: they are not Chromium/Lighthouse measurements.

## Metric mapping

| Contract key | Lighthouse audit | Unit |
| --- | --- | --- |
| `ttfb_ms` | `server-response-time` | ms |
| `lcp_ms` | `largest-contentful-paint` | ms |
| `tbt_ms` | `total-blocking-time` | ms |
| `cls` | `cumulative-layout-shift` | unitless |
| `inp_ms` | `experimental-interaction-to-next-paint` (when present) | ms |

Missing audits map to `null` and are reported in `warnings` — a missing metric is never estimated.

## INP via interaction trace

Lab Lighthouse usually has no INP. `collect_inp.mjs` drives Chromium through Playwright, performs a scripted interaction (click → scroll → Tab), and reads `PerformanceEventTiming` / `longtask` / LCP / layout-shift entries.

```sh
npm --prefix tools/baseline/vitals install --no-save --no-package-lock playwright@1.62.1
(cd tools/baseline/vitals && npx playwright install --with-deps chromium)

node tools/baseline/vitals/collect_inp.mjs --url http://127.0.0.1:3000/ \
  --profile web-ci --scenario feed --runs 3 --commit "$(git rev-parse HEAD)" \
  --out vitals-inp-feed.json
```

Both files can be merged in one measurement — later non-null metrics win:

```sh
node tools/baseline/run_baseline.mjs --profile web-ci --url http://127.0.0.1:3000/ \
  --vitals vitals-web-ci-feed.json --vitals vitals-inp-feed.json
```

Covers without a browser: `--self-test` (INP grouping, TBT sum, median, contract shape) and `--dry-run` (synthetic, marked).

**Limits:** the interaction is scripted, not a real user session — INP here is a lab proxy (p98 of per-interaction worst duration; with few interactions that is the worst one). Cold cache and CPU throttling follow the profile (CPU ×4 for `web-mobile-low-end`).

## Known limits

- **INP** is usually absent from a lab Lighthouse run; it needs a real interaction trace (Chrome UX / Playwright). Then `inp_ms` stays `null` and row 1–3 INP remains pending.
- Cold-cache runs: run Lighthouse against a fresh browser profile per measurement; repeated runs warm caches and must go to a separate output.
- `--dry-run` is synthetic (`"synthetic": true`). It proves the plumbing and must never be copied into `documents/perf/baseline-отчёт`.
