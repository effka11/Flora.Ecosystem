#!/usr/bin/env node
// Lighthouse → vitals contract adapter (P0-B2 support).
//
// Why an adapter and not an embedded browser driver: Lighthouse is Chromium-only and pinning
// its version inside this repo would mean inventing dependency ranges and churning the root
// lockfile. Instead the perf/CI owner produces a standard Lighthouse JSON report (via npx, see
// README) and this script converts it into the contract consumed by
// `node tools/baseline/run_baseline.mjs --vitals <file>`.
//
// Contract (documents/perf/baseline_protocol.md §4):
//   { profile, scenario, ttfb_ms?, lcp_ms?, inp_ms?, tbt_ms?, cls?, runner?, commit? }

import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { flagsForProfile } from "./lighthouse_flags.mjs";

const USAGE = `Usage:
  node tools/baseline/vitals/collect_vitals.mjs --from-lighthouse <report.json> \\
      --profile <id> --scenario <feed|messages|profile> [--out <file>] [--commit <sha>]

  node tools/baseline/vitals/collect_vitals.mjs --print-flags --profile <id>
  node tools/baseline/vitals/collect_vitals.mjs --dry-run --profile <id> --scenario <name>
  node tools/baseline/vitals/collect_vitals.mjs --self-test

Notes:
  --dry-run emits a SYNTHETIC report (marked "synthetic": true). It exists to verify the
  pipeline plumbing, never to fill documents/perf/baseline_capture.md.
`;

const AUDITS = {
  ttfb_ms: "server-response-time",
  lcp_ms: "largest-contentful-paint",
  tbt_ms: "total-blocking-time",
  cls: "cumulative-layout-shift",
  inp_ms: "experimental-interaction-to-next-paint",
};

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 1) {
    const token = argv[i];
    if (!token.startsWith("--")) continue;
    const key = token.slice(2);
    if (["self-test", "dry-run", "print-flags", "help"].includes(key)) {
      args[key] = true;
      continue;
    }
    const value = argv[i + 1];
    if (value === undefined || value.startsWith("--")) {
      args[key] = true;
      continue;
    }
    args[key] = value;
    i += 1;
  }
  return args;
}

function numberOrNull(value) {
  return typeof value === "number" && Number.isFinite(value)
    ? Number(value.toFixed(3))
    : null;
}

export function transformLighthouse(
  report,
  { profile, scenario, commit } = {},
) {
  if (!report || typeof report !== "object")
    throw new Error("lighthouse report is not an object");
  const audits = report.audits ?? {};
  const warnings = [];
  const out = {};

  for (const [key, auditId] of Object.entries(AUDITS)) {
    const audit = audits[auditId];
    if (!audit) {
      warnings.push(`audit "${auditId}" missing (${key} stays null)`);
      out[key] = null;
      continue;
    }
    const value = numberOrNull(audit.numericValue);
    if (value === null) {
      warnings.push(
        `audit "${auditId}" has no numericValue (${key} stays null)`,
      );
      out[key] = null;
      continue;
    }
    out[key] = value;
  }

  const metricsPresent = Object.entries(out).filter(
    ([key, value]) => key !== "cls" && value !== null,
  );
  if (metricsPresent.length === 0) {
    throw new Error(
      "no timing metrics found in the lighthouse report (expected server-response-time / largest-contentful-paint / total-blocking-time)",
    );
  }

  const settings = report.configSettings ?? {};
  return {
    profile,
    scenario,
    ...out,
    runner: `lighthouse ${report.lighthouseVersion ?? "unknown"} (${settings.formFactor ?? "n/a"}, ${settings.throttlingMethod ?? "n/a"})`,
    url: report.finalUrl ?? null,
    commit: commit ?? null,
    source: "lighthouse",
    warnings,
  };
}

function dryRun(profile, scenario) {
  const flags = flagsForProfile(profile);
  return {
    profile,
    scenario,
    ttfb_ms: 210,
    lcp_ms: 1900,
    tbt_ms: 180,
    cls: 0.02,
    inp_ms: null,
    runner: `synthetic (${flags.form_factor}, cpu x${flags.cpu_slowdown_multiplier})`,
    url: null,
    commit: null,
    source: "synthetic",
    synthetic: true,
    warnings: [
      "INP is null in synthetic mode: it needs a real interaction trace",
    ],
  };
}

const FIXTURE_FULL = {
  lighthouseVersion: "12.0.0",
  finalUrl: "http://127.0.0.1:3000/",
  configSettings: { formFactor: "desktop", throttlingMethod: "simulate" },
  audits: {
    "server-response-time": { numericValue: 210 },
    "largest-contentful-paint": { numericValue: 1900 },
    "total-blocking-time": { numericValue: 180 },
    "cumulative-layout-shift": { numericValue: 0.02 },
    "experimental-interaction-to-next-paint": { numericValue: 120 },
  },
};

const FIXTURE_SPARSE = {
  lighthouseVersion: "12.0.0",
  finalUrl: "http://127.0.0.1:3000/",
  configSettings: { formFactor: "mobile", throttlingMethod: "simulate" },
  audits: {
    "largest-contentful-paint": { numericValue: 2500 },
    "total-blocking-time": { numericValue: null },
  },
};

function selfTest() {
  const failures = [];

  const full = transformLighthouse(FIXTURE_FULL, {
    profile: "web-ci",
    scenario: "feed",
    commit: "abc123",
  });
  if (full.ttfb_ms !== 210) failures.push(`ttfb ${full.ttfb_ms} != 210`);
  if (full.lcp_ms !== 1900) failures.push(`lcp ${full.lcp_ms} != 1900`);
  if (full.tbt_ms !== 180) failures.push(`tbt ${full.tbt_ms} != 180`);
  if (full.cls !== 0.02) failures.push(`cls ${full.cls} != 0.02`);
  if (full.inp_ms !== 120) failures.push(`inp ${full.inp_ms} != 120`);
  if (full.warnings.length !== 0)
    failures.push(`unexpected warnings: ${full.warnings.join("; ")}`);
  if (full.profile !== "web-ci" || full.scenario !== "feed")
    failures.push("profile/scenario not propagated");
  if (!String(full.runner).includes("lighthouse 12.0.0"))
    failures.push(`runner label: ${full.runner}`);

  const sparse = transformLighthouse(FIXTURE_SPARSE, {
    profile: "web-mobile",
    scenario: "messages",
  });
  if (sparse.ttfb_ms !== null)
    failures.push("missing audit should map to null");
  if (sparse.tbt_ms !== null)
    failures.push("null numericValue should map to null");
  if (sparse.lcp_ms !== 2500)
    failures.push(`sparse lcp ${sparse.lcp_ms} != 2500`);
  if (sparse.warnings.length < 3)
    failures.push(`expected >=3 warnings, got ${sparse.warnings.length}`);

  let threw = false;
  try {
    transformLighthouse(
      { audits: {} },
      { profile: "web-ci", scenario: "feed" },
    );
  } catch {
    threw = true;
  }
  if (!threw) failures.push("empty report must throw");

  const synthetic = dryRun("web-ci", "feed");
  if (synthetic.synthetic !== true)
    failures.push("dry-run must be marked synthetic");
  if (synthetic.profile !== "web-ci")
    failures.push("dry-run profile not propagated");

  if (failures.length > 0) {
    console.error("COLLECT-VITALS SELF-TEST FAIL");
    for (const failure of failures) console.error(`- ${failure}`);
    process.exitCode = 1;
    return;
  }
  console.log("COLLECT-VITALS SELF-TEST PASS");
  console.log(JSON.stringify({ full, sparse }, null, 2));
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) {
    process.stdout.write(USAGE);
    return;
  }
  if (args["self-test"]) {
    selfTest();
    return;
  }
  if (args["print-flags"]) {
    const profile = typeof args.profile === "string" ? args.profile : "web-ci";
    const entry = flagsForProfile(profile);
    console.log(
      `# profile: ${profile} (${entry.form_factor}, cpu x${entry.cpu_slowdown_multiplier}, ${entry.network})`,
    );
    console.log(
      `npx lighthouse <url> ${entry.flags.join(" ")} > lighthouse-${profile}.json`,
    );
    return;
  }

  const profile = typeof args.profile === "string" ? args.profile : null;
  const scenario = typeof args.scenario === "string" ? args.scenario : null;
  if (!profile || !scenario) {
    console.error("--profile and --scenario are required");
    process.exit(2);
  }

  let payload;
  if (args["dry-run"]) {
    payload = dryRun(profile, scenario);
  } else if (typeof args["from-lighthouse"] === "string") {
    const reportPath = path.resolve(args["from-lighthouse"]);
    const report = JSON.parse(await readFile(reportPath, "utf8"));
    payload = transformLighthouse(report, {
      profile,
      scenario,
      commit: typeof args.commit === "string" ? args.commit : null,
    });
  } else {
    console.error(
      "pass --from-lighthouse <report.json>, --dry-run, or --self-test",
    );
    process.exit(2);
  }

  const json = `${JSON.stringify(payload, null, 2)}\n`;
  if (typeof args.out === "string") {
    const target = path.resolve(args.out);
    await mkdir(path.dirname(target), { recursive: true });
    await writeFile(target, json);
    console.log(`wrote ${args.out}`);
  } else {
    process.stdout.write(json);
  }
}

main().catch((error) => {
  console.error(`collect-vitals failed: ${error.message}`);
  process.exitCode = 1;
});
