#!/usr/bin/env node
// Baseline measurement runner — P0-B2 support tool.
//
// Dependency-free (Node 20+: fetch, zlib, crypto). Produces reproducible artifacts:
//   <out>/baseline-report.json, <out>/baseline-report.md, <out>/manifest.json
// and never writes numbers into documents/ — the perf/CI owner signs them in
// documents/perf/baseline-capture.md.
//
// Protocol: documents/perf/baseline-protocol.md; profiles: tools/baseline/profiles.json.
// Thresholds are NOT duplicated here — the single source is documents/perf/budgets.md.

import { createHash } from "node:crypto";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import zlib from "node:zlib";

const HERE = path.dirname(fileURLToPath(import.meta.url));

// ---------------------------------------------------------------- args

function parseArgs(argv) {
  const args = { _: [] };
  for (let i = 0; i < argv.length; i += 1) {
    const token = argv[i];
    if (!token.startsWith("--")) {
      args._.push(token);
      continue;
    }
    const key = token.slice(2);
    if (key === "help" || key === "self-test") {
      args[key] = true;
      continue;
    }
    const value = argv[i + 1];
    if (value === undefined || value.startsWith("--")) {
      args[key] = true;
      continue;
    }
    if (key === "vitals") {
      if (args.vitals === undefined) args.vitals = value;
      else if (Array.isArray(args.vitals)) args.vitals.push(value);
      else args.vitals = [args.vitals, value];
      i += 1;
      continue;
    }
    args[key] = value;
    i += 1;
  }
  return args;
}

function num(value, fallback) {
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : fallback;
}

const USAGE = `Usage:
  node tools/baseline/run-baseline.mjs --profile <name> --url <url> [options]

Options:
  --profile <name>     profile id from tools/baseline/profiles.json (default: web-ci)
  --url <url>          page URL to measure (required unless --self-test)
  --sse-url <url>      SSE endpoint; enables the reconnect check
  --vitals <file>      external vitals JSON; repeatable, later non-null metrics win
  --runs <n>           measurement runs (default: profile.measurement_runs)
  --warmup <n>         warmup runs (default: profile.warmup_runs)
  --out <dir>          output directory (default: artifacts/baseline; ignored by git)
  --commit <sha>       commit under measurement (default: GITHUB_SHA or "unknown")
  --label <name>       free-form label recorded in meta
  --self-test          run loopback self-test and exit
  --help               this text

Exit codes: 0 measured, 2 missing precondition, 3 partial (some checks skipped).
`;

// ---------------------------------------------------------------- helpers

function percentile(sorted, p) {
  if (sorted.length === 0) return null;
  const index = Math.min(
    sorted.length - 1,
    Math.max(0, Math.ceil((p / 100) * sorted.length) - 1),
  );
  return sorted[index];
}

function stats(values) {
  const sorted = [...values].sort((a, b) => a - b);
  const sum = sorted.reduce((acc, v) => acc + v, 0);
  return {
    n: sorted.length,
    min: sorted[0] ?? null,
    p50: percentile(sorted, 50),
    p95: percentile(sorted, 95),
    p99: percentile(sorted, 99),
    max: sorted.at(-1) ?? null,
    mean: sorted.length === 0 ? null : Number((sum / sorted.length).toFixed(2)),
  };
}

function brotliSize(buffer) {
  return zlib.brotliCompressSync(buffer, {
    params: { [zlib.constants.BROTLI_PARAM_QUALITY]: 11 },
  }).length;
}

function sha256(buffer) {
  return createHash("sha256").update(buffer).digest("hex");
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function assertHttpUrl(value, name) {
  let parsed;
  try {
    parsed = new URL(value);
  } catch {
    throw new Error(`${name} is not a valid URL: ${value}`);
  }
  if (!/^https?:$/.test(parsed.protocol))
    throw new Error(`${name} must be http(s): ${value}`);
  return parsed;
}

// ---------------------------------------------------------------- checks

async function fetchText(url, timeoutMs = 30_000) {
  const response = await fetch(url, {
    redirect: "follow",
    cache: "no-store",
    headers: { "cache-control": "no-cache", pragma: "no-cache" },
    signal: AbortSignal.timeout(timeoutMs),
  });
  const buffer = Buffer.from(await response.arrayBuffer());
  return { response, buffer, text: buffer.toString("utf8") };
}

/** Row 12: SSR HTML bytes (raw + brotli). */
async function checkHtmlBytes(url) {
  const { response, buffer } = await fetchText(url);
  return {
    status: response.status,
    content_type: response.headers.get("content-type"),
    raw_bytes: buffer.length,
    brotli_bytes: brotliSize(buffer),
  };
}

/** Row 18: first-party script/style transfer + third-party script transfer. */
async function checkAssets(htmlUrl, html) {
  const base = new URL(htmlUrl);
  const refs = [];
  const attrRe = /<(script|link)\b[^>]*?(?:src|href)\s*=\s*["']([^"']+)["']/gi;
  let match = attrRe.exec(html);
  while (match !== null) {
    const tag = match[1].toLowerCase();
    const href = match[2];
    if (tag === "link" && !/rel\s*=\s*["']?stylesheet/i.test(match[0])) {
      match = attrRe.exec(html);
      continue;
    }
    try {
      refs.push(new URL(href, base));
    } catch {
      // ignore malformed refs
    }
    match = attrRe.exec(html);
  }

  const unique = [...new Map(refs.map((u) => [u.href, u])).values()];
  const own = unique.filter((u) => u.host === base.host);
  const foreign = unique.filter((u) => u.host !== base.host);

  async function total(urls) {
    let raw = 0;
    let brotli = 0;
    const failed = [];
    for (const u of urls) {
      try {
        const { buffer } = await fetchText(u.href);
        raw += buffer.length;
        brotli += brotliSize(buffer);
      } catch (error) {
        failed.push(`${u.href}: ${error.message}`);
      }
    }
    return { count: urls.length, raw_bytes: raw, brotli_bytes: brotli, failed };
  }

  return {
    first_party: await total(own),
    third_party: await total(foreign),
    note: "first_party = same-origin <script> + stylesheets referenced by the HTML; JS-only glue line count stays manual",
  };
}

/** Rows 14/20: TTFB + total latency percentiles. */
async function checkLatency(url, warmup, runs) {
  const ttfb = [];
  const total = [];
  let lastStatus = null;
  for (let i = 0; i < warmup + runs; i += 1) {
    const start = performance.now();
    const response = await fetch(url, {
      redirect: "follow",
      cache: "no-store",
      signal: AbortSignal.timeout(60_000),
    });
    const headersAt = performance.now();
    await response.arrayBuffer();
    const end = performance.now();
    lastStatus = response.status;
    if (i >= warmup) {
      ttfb.push(Number((headersAt - start).toFixed(2)));
      total.push(Number((end - start).toFixed(2)));
    }
  }
  return {
    status: lastStatus,
    runs,
    warmup,
    ttfb_ms: stats(ttfb),
    total_ms: stats(total),
  };
}

/** Row 20 part 2 / row 21 part 2: SSE first-byte + reconnect gap. */
async function checkSseReconnect(sseUrl, iterations) {
  const firstByte = [];
  const reconnect = [];
  let events = 0;

  async function oneConnection() {
    const controller = new AbortController();
    const started = performance.now();
    const response = await fetch(sseUrl, {
      headers: { accept: "text/event-stream" },
      signal: controller.signal,
      cache: "no-store",
    });
    const reader = response.body.getReader();
    const chunk = await reader.read();
    const at = performance.now();
    events += 1;
    controller.abort();
    try {
      await reader.cancel();
    } catch {
      // stream already aborted
    }
    return { firstByteMs: at - started, hadData: !chunk.done };
  }

  for (let i = 0; i < iterations; i += 1) {
    const first = await oneConnection();
    firstByte.push(Number(first.firstByteMs.toFixed(2)));
    await sleep(250);
    const second = await oneConnection();
    reconnect.push(Number(second.firstByteMs.toFixed(2)));
  }

  return {
    iterations,
    events,
    first_byte_ms: stats(firstByte),
    reconnect_ms: stats(reconnect),
  };
}

// ---------------------------------------------------------------- vitals merge

const VITALS_REQUIRED = ["profile", "scenario"];

async function loadVitals(file) {
  const raw = await readFile(file, "utf8");
  const parsed = JSON.parse(raw);
  const missing = VITALS_REQUIRED.filter((key) => parsed[key] === undefined);
  if (missing.length > 0) {
    throw new Error(
      `vitals file is missing required keys: ${missing.join(", ")}`,
    );
  }
  const metricKeys = ["ttfb_ms", "lcp_ms", "inp_ms", "tbt_ms", "cls"];
  const present = metricKeys.filter((key) => parsed[key] !== undefined);
  if (present.length === 0) {
    throw new Error(`vitals file has none of: ${metricKeys.join(", ")}`);
  }
  return { ...parsed, provided_metrics: present };
}

// ---------------------------------------------------------------- report

const ROW_MAP = {
  1: "vitals_external.ttfb_ms / lcp_ms / inp_ms / tbt_ms",
  2: "vitals_external.ttfb_ms / lcp_ms / inp_ms / tbt_ms",
  3: "vitals_external.ttfb_ms / lcp_ms / inp_ms / tbt_ms",
  12: "html_bytes.raw_bytes",
  14: "latency.ttfb_ms.p95",
  18: "assets.first_party + assets.third_party",
  20: "latency / sse_reconnect",
  21: "sse_reconnect",
};

function buildMarkdown(report) {
  const { meta, checks, skipped } = report;
  const lines = [];
  lines.push("# Baseline report");
  lines.push("");
  lines.push(`- recorded_at: \`${meta.recorded_at}\``);
  lines.push(`- commit: \`${meta.commit}\``);
  lines.push(
    `- profile: \`${meta.profile}\` (${meta.profile_hardware ?? "n/a"})`,
  );
  lines.push(`- url: \`${meta.url ?? "n/a"}\``);
  lines.push(`- node: ${meta.node} / ${meta.platform}`);
  lines.push(
    `- runs: ${meta.runs}, warmup: ${meta.warmup}, cold_cache: ${meta.cold_cache}`,
  );
  lines.push(
    `- cpu_throttling: ${meta.cpu_throttling ?? "none applied by this script"}`,
  );
  lines.push("");
  lines.push("| check | value |");
  lines.push("| --- | --- |");

  if (checks.html_bytes) {
    lines.push(
      `| html raw / brotli bytes (row 12) | ${checks.html_bytes.raw_bytes} / ${checks.html_bytes.brotli_bytes} |`,
    );
  }
  if (checks.assets) {
    lines.push(
      `| first-party script+css (row 18) | ${checks.assets.first_party.raw_bytes} raw / ${checks.assets.first_party.brotli_bytes} br |`,
    );
    lines.push(
      `| third-party script+css (row 18) | ${checks.assets.third_party.raw_bytes} raw / ${checks.assets.third_party.brotli_bytes} br |`,
    );
  }
  if (checks.latency) {
    lines.push(
      `| TTFB p50/p95/p99 ms (rows 14/20) | ${checks.latency.ttfb_ms.p50} / ${checks.latency.ttfb_ms.p95} / ${checks.latency.ttfb_ms.p99} |`,
    );
    lines.push(
      `| total p50/p95/p99 ms | ${checks.latency.total_ms.p50} / ${checks.latency.total_ms.p95} / ${checks.latency.total_ms.p99} |`,
    );
  }
  if (checks.sse_reconnect) {
    lines.push(
      `| SSE first-byte p95 ms (row 21) | ${checks.sse_reconnect.first_byte_ms.p95} |`,
    );
    lines.push(
      `| SSE reconnect p95 ms (rows 20/21) | ${checks.sse_reconnect.reconnect_ms.p95} |`,
    );
  }
  if (checks.vitals_external) {
    lines.push(
      `| external vitals (rows 1-3) | ${checks.vitals_external.provided_metrics.join(", ")} |`,
    );
  }
  if (skipped.length > 0) {
    lines.push("");
    lines.push("Skipped:");
    for (const item of skipped) lines.push(`- ${item}`);
  }
  lines.push("");
  lines.push(
    "Unsigned artifact. Numbers become a gate only after perf/CI + architect + security sign `documents/perf/baseline-capture.md`.",
  );
  return `${lines.join("\n")}\n`;
}

// ---------------------------------------------------------------- artifacts

async function writeArtifacts(outDir, report) {
  await mkdir(outDir, { recursive: true });
  const json = `${JSON.stringify(report, null, 2)}\n`;
  const markdown = buildMarkdown(report);
  await writeFile(path.join(outDir, "baseline-report.json"), json);
  await writeFile(path.join(outDir, "baseline-report.md"), markdown);

  const manifestBody = {
    schema: "flora.baseline.manifest.v1",
    files: [
      {
        path: "baseline-report.json",
        sha256: sha256(Buffer.from(json)),
        bytes: Buffer.byteLength(json),
      },
      {
        path: "baseline-report.md",
        sha256: sha256(Buffer.from(markdown)),
        bytes: Buffer.byteLength(markdown),
      },
    ],
    profile: report.meta.profile,
    commit: report.meta.commit,
    recorded_at: report.meta.recorded_at,
  };
  const manifest = `${JSON.stringify(manifestBody, null, 2)}\n`;
  await writeFile(path.join(outDir, "manifest.json"), manifest);
  return { json, markdown, manifest };
}

// ---------------------------------------------------------------- self-test

async function selfTest() {
  const payloads = {
    "/": `<html><head><link rel="stylesheet" href="/a.css"></head><body>${"x".repeat(600)}<script src="/b.js"></script></body></html>`,
    "/a.css": `.c{color:#000}${`y`.repeat(300)}`,
    "/slow": "slow-payload",
    "/b.js": `export const v = "${"z".repeat(400)}";`,
  };
  const server = http.createServer((req, res) => {
    const body = payloads[req.url];
    if (body === undefined) {
      res.writeHead(404).end("nope");
      return;
    }
    const delay = req.url === "/" ? 20 : req.url === "/slow" ? 50 : 0;
    setTimeout(() => {
      res.writeHead(200, {
        "content-type": req.url === "/" ? "text/html" : "text/plain",
      });
      res.end(body);
    }, delay);
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  const base = `http://127.0.0.1:${port}`;

  try {
    const html = await checkHtmlBytes(base);
    const page = await fetchText(base);
    const assets = await checkAssets(base, page.text);
    const latency = await checkLatency(`${base}/slow`, 1, 3);

    const failures = [];
    const expectedHtml = Buffer.byteLength(payloads["/"]);
    if (html.raw_bytes !== expectedHtml)
      failures.push(`html raw ${html.raw_bytes} != ${expectedHtml}`);
    if (!(html.brotli_bytes > 0)) failures.push("brotli size not computed");
    const expectedOwn =
      Buffer.byteLength(payloads["/a.css"]) +
      Buffer.byteLength(payloads["/b.js"]);
    if (assets.first_party.raw_bytes !== expectedOwn)
      failures.push(`assets ${assets.first_party.raw_bytes} != ${expectedOwn}`);
    if (assets.first_party.count !== 2)
      failures.push(`assets count ${assets.first_party.count} != 2`);
    if (assets.third_party.count !== 0)
      failures.push(`third-party count ${assets.third_party.count} != 0`);
    if (!(latency.ttfb_ms.p50 >= 40))
      failures.push(`latency p50 ${latency.ttfb_ms.p50} < 40ms`);
    if (latency.ttfb_ms.n !== 3)
      failures.push(`latency samples ${latency.ttfb_ms.n} != 3`);

    const sampleReport = {
      schema: "flora.baseline.report.v1",
      meta: {
        recorded_at: new Date().toISOString(),
        commit: "self-test",
        profile: "web-ci",
        url: base,
        runs: 3,
        warmup: 1,
        node: process.version,
        platform: `${process.platform} ${process.arch}`,
        cold_cache: true,
        cpu_throttling: null,
      },
      checks: { html_bytes: html, assets, latency },
      skipped: ["vitals_external: self-test"],
      row_map: ROW_MAP,
      unsigned: true,
    };
    const outDir = path.join(os.tmpdir(), "flora-baseline-selftest");
    const written = await writeArtifacts(outDir, sampleReport);
    const manifestParsed = JSON.parse(written.manifest);
    for (const entry of manifestParsed.files) {
      const bytes = await readFile(path.join(outDir, entry.path));
      if (sha256(bytes) !== entry.sha256)
        failures.push(`manifest hash mismatch for ${entry.path}`);
      if (bytes.length !== entry.bytes)
        failures.push(`manifest byte count mismatch for ${entry.path}`);
    }

    if (failures.length > 0) {
      console.error("SELF-TEST FAIL");
      for (const failure of failures) console.error(`- ${failure}`);
      process.exitCode = 1;
      return;
    }
    console.log("SELF-TEST PASS");
    console.log(
      `artifacts: ${path.join(os.tmpdir(), "flora-baseline-selftest")}`,
    );
    console.log(
      JSON.stringify(
        { html, assets: assets.first_party, latency: latency.ttfb_ms },
        null,
        2,
      ),
    );
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
}

// ---------------------------------------------------------------- main

async function main() {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) {
    process.stdout.write(USAGE);
    return;
  }
  if (args["self-test"]) {
    await selfTest();
    return;
  }

  const profilesPath = path.join(HERE, "profiles.json");
  const profiles = JSON.parse(await readFile(profilesPath, "utf8"));
  const profileName =
    typeof args.profile === "string" ? args.profile : "web-ci";
  const profile = profiles.profiles[profileName];
  if (!profile) {
    console.error(
      `Unknown profile "${profileName}". Known: ${Object.keys(profiles.profiles).join(", ")}`,
    );
    process.exit(2);
  }
  if (typeof args.url !== "string") {
    console.error(
      "--url is required (page to measure). Use --self-test for a loopback check.",
    );
    process.exit(2);
  }

  const pageUrl = assertHttpUrl(args.url, "--url");
  const sseUrl =
    typeof args["sse-url"] === "string"
      ? assertHttpUrl(args["sse-url"], "--sse-url")
      : null;
  const runs = num(
    args.runs,
    profile.measurement_runs ?? profiles.defaults.measurement_runs,
  );
  const warmup = num(
    args.warmup,
    profile.warmup_runs ?? profiles.defaults.warmup_runs,
  );
  const outDir = path.resolve(
    typeof args.out === "string" ? args.out : "artifacts/baseline",
  );

  const skipped = [];
  const checks = {};

  const page = await fetchText(pageUrl.href);
  checks.html_bytes = {
    status: page.response.status,
    content_type: page.response.headers.get("content-type"),
    raw_bytes: page.buffer.length,
    brotli_bytes: brotliSize(page.buffer),
  };
  checks.assets = await checkAssets(pageUrl.href, page.text);

  if (profile.checks?.includes("latency") ?? true) {
    checks.latency = await checkLatency(pageUrl.href, warmup, runs);
  } else {
    skipped.push("latency: disabled by profile");
  }

  if (sseUrl) {
    checks.sse_reconnect = await checkSseReconnect(
      sseUrl.href,
      Math.max(2, Math.min(10, runs)),
    );
  } else {
    skipped.push("sse_reconnect: --sse-url not provided");
  }

  if (args.vitals !== undefined) {
    const files = Array.isArray(args.vitals) ? args.vitals : [args.vitals];
    const merged = { provided_metrics: [], sources: [] };
    for (const file of files) {
      const loaded = await loadVitals(path.resolve(file));
      for (const key of ["ttfb_ms", "lcp_ms", "inp_ms", "tbt_ms", "cls"]) {
        if (loaded[key] !== undefined && loaded[key] !== null)
          merged[key] = loaded[key];
      }
      merged.profile ??= loaded.profile;
      merged.scenario ??= loaded.scenario;
      merged.provided_metrics.push(...loaded.provided_metrics);
      merged.sources.push({
        file,
        source: loaded.source ?? null,
        runner: loaded.runner ?? null,
        synthetic: loaded.synthetic === true,
      });
    }
    merged.provided_metrics = [...new Set(merged.provided_metrics)];
    checks.vitals_external = merged;
  } else {
    skipped.push(
      "vitals_external: --vitals not provided (Lighthouse and/or Playwright trace expected)",
    );
  }

  if (!checks.vitals_external) {
    skipped.push(
      "rows 1-3 (LCP/INP/TBT): require the browser driver; see documents/perf/baseline-protocol.md",
    );
  }
  if (!checks.sse_reconnect) {
    skipped.push(
      "rows 20-21 (SSE reconnect/concurrency): need --sse-url; 1k concurrency needs the server-ref load runner",
    );
  }

  const report = {
    schema: "flora.baseline.report.v1",
    meta: {
      recorded_at: new Date().toISOString(),
      commit:
        typeof args.commit === "string"
          ? args.commit
          : (process.env.GITHUB_SHA ?? "unknown"),
      label: typeof args.label === "string" ? args.label : null,
      profile: profileName,
      profile_hardware: profile.hardware,
      profile_network: profile.network,
      profile_build: profile.build,
      cpu_throttling: profile.cpu_throttling ?? null,
      cold_cache: profile.cold_cache ?? true,
      url: pageUrl.href,
      sse_url: sseUrl?.href ?? null,
      runs,
      warmup,
      node: process.version,
      platform: `${process.platform} ${process.arch}`,
      cpus: os.cpus().length,
      total_mem_gb: Number((os.totalmem() / 1024 ** 3).toFixed(1)),
    },
    checks,
    skipped,
    row_map: ROW_MAP,
    unsigned: true,
  };

  const written = await writeArtifacts(outDir, report);

  process.stdout.write(written.markdown);
  console.log(`Artifacts: ${outDir}`);
  console.log(`manifest.json sha256: ${sha256(Buffer.from(written.manifest))}`);

  process.exitCode = skipped.length > 0 ? 3 : 0;
}

main().catch((error) => {
  console.error(`baseline runner failed: ${error.message}`);
  process.exitCode = 1;
});
