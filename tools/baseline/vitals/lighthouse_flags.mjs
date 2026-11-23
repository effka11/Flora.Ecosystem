// Lighthouse flags per reference profile (documents/perf/budgets.md §Reference profiles).
// The table below mirrors the profile constants; budgets stay the only source of thresholds.

export const LIGHTHOUSE_FLAGS = {
  'web-ci': {
    form_factor: 'desktop',
    cpu_slowdown_multiplier: 1,
    network: '4G (rtt 150 ms, 1.6 Mbps down / 750 kbps up)',
    screen_emulation: 'off (desktop runner)',
    flags: [
      '--only-categories=performance',
      '--preset=desktop',
      '--throttling-method=simulate',
      '--throttling.rttMs=150',
      '--throttling.throughputKbps=1600',
      '--throttling.uploadThroughputKbps=750',
      '--throttling.cpuSlowdownMultiplier=1',
      '--output=json',
      '--output-path=stdout',
    ],
  },
  'web-mobile': {
    form_factor: 'mobile',
    cpu_slowdown_multiplier: 1,
    network: '4G (rtt 150 ms, 1.6 Mbps down / 750 kbps up)',
    screen_emulation: 'Pixel 7 class (Chromium mobile emulation)',
    flags: [
      '--only-categories=performance',
      '--throttling-method=simulate',
      '--throttling.rttMs=150',
      '--throttling.throughputKbps=1600',
      '--throttling.uploadThroughputKbps=750',
      '--throttling.cpuSlowdownMultiplier=1',
      '--output=json',
      '--output-path=stdout',
    ],
  },
  'web-mobile-low-end': {
    form_factor: 'mobile',
    cpu_slowdown_multiplier: 4,
    network: '4G (rtt 150 ms, 1.6 Mbps down / 750 kbps up)',
    screen_emulation: 'Pixel 4a/6a class, 4x CPU throttling',
    flags: [
      '--only-categories=performance',
      '--throttling-method=simulate',
      '--throttling.rttMs=150',
      '--throttling.throughputKbps=1600',
      '--throttling.uploadThroughputKbps=750',
      '--throttling.cpuSlowdownMultiplier=4',
      '--output=json',
      '--output-path=stdout',
    ],
  },
};

// Lighthouse is Chromium-only. WebKit/Safari measurements come from the web-webkit runner
// (Safari + Web Inspector timeline), not from this adapter.
export const UNSUPPORTED_PROFILES = ['web-webkit', 'server-ref', 'desktop-ref', 'mobile-ref', 'mobile-low-end'];

export function flagsForProfile(profile) {
  const entry = LIGHTHOUSE_FLAGS[profile];
  if (!entry) {
    if (UNSUPPORTED_PROFILES.includes(profile)) {
      throw new Error(
        `profile "${profile}" has no Lighthouse config: this adapter covers ${Object.keys(LIGHTHOUSE_FLAGS).join(', ')} only`,
      );
    }
    throw new Error(`unknown profile "${profile}"`);
  }
  return entry;
}
