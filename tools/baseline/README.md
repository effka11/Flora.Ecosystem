# `tools/baseline` — baseline measurement runner (P0-B2)

Dependency-free runner (Node 20+: `fetch`, `zlib`, `crypto`). It measures what a plain HTTP client can measure reproducibly and merges browser vitals produced by an external driver.

**Protocol and row mapping:** [`documents/perf/baseline_protocol.md`](../../documents/perf/baseline_protocol.md).
**Thresholds:** only [`documents/perf/budgets.md`](../../documents/perf/budgets.md). This tool never decides pass/fail and never writes into `documents/`.

## One command

```sh
# one-off smoke without a target
node tools/baseline/run_baseline.mjs --self-test

# page metrics for the web-ci profile
node tools/baseline/run_baseline.mjs --profile web-ci --url http://127.0.0.1:3000/ \
  --commit "$(git rev-parse HEAD)" --out artifacts/baseline

# server-ref: latency + SSE reconnect (runs=10000 per budgets.md protocol)
node tools/baseline/run_baseline.mjs --profile server-ref \
  --url http://127.0.0.1:8080/health --sse-url http://127.0.0.1:8080/events --runs 10000

# merge browser vitals coming from the Lighthouse/Playwright runner
node tools/baseline/run_baseline.mjs --profile web-ci --url http://127.0.0.1:3000/ \
  --vitals ./vitals-web-ci.json --out artifacts/baseline
```

Artifacts: `artifacts/baseline/baseline-report.json`, `artifacts/baseline/baseline-report.md`, `artifacts/baseline/manifest.json` (sha256 per file; the directory is git-ignored).
Exit codes: `0` measured, `2` missing precondition, `3` partial (some checks skipped — the report lists them).

## What it measures versus what it does not

| Row | Measured here | Notes |
| --- | --- | --- |
| 12 SSR HTML bytes | yes (`html_bytes`) | raw + brotli |
| 14 shell→`flora-api` hop | yes (`latency`, point the URL at the shell route that performs the hop) | p50/p95/p99 |
| 18 JS glue / third-party transfer | partial (`assets`) | same-origin `<script>` + stylesheets; **line count stays manual** |
| 20 SSR TTFB / 5xx / SSE reconnect | partial (`latency`, `sse_reconnect`) | 5xx rate needs a load window |
| 21 SSE concurrency | no | 1k concurrent connections need the load runner |
| 1–3 TTFB/LCP/INP/TBT | via `--vitals` | Lighthouse/Playwright produces the JSON |
| 4–11, 13, 16, 22–27 | no | new artifacts (`N/A (new artifact)` until their wave) |
| 19, 28 fscp/crypto TS baseline | no | needs the app + crypto scenarios |
| 29 DOM-to-image share export | no | needs a browser and the share flow |

## Vitals JSON contract

```json
{
  "profile": "web-ci",
  "scenario": "feed",
  "ttfb_ms": 210,
  "lcp_ms": 1900,
  "inp_ms": 120,
  "tbt_ms": 180,
  "cls": 0.02,
  "runner": "lighthouse 12 / playwright",
  "commit": "<sha>"
}
```

`profile` and `scenario` are required; at least one of `ttfb_ms`/`lcp_ms`/`inp_ms`/`tbt_ms`/`cls` must be present. Extra keys are preserved in the report.

## Rules

- Do not add thresholds here — `budgets.md` is the single source.
- Do not commit `artifacts/baseline/`; it is a CI/local artifact (already covered by `.gitignore` `artifacts/*`).
- Numbers are unsigned until perf/CI + architect + security sign `documents/perf/baseline_capture.md`.
