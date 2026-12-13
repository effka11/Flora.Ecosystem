import assert from "node:assert/strict";
import { test } from "node:test";

import {
  assignRepeatIds,
  boxSelector,
  classPrefix,
  DEFAULT_LOGIN_MIN_FILL_SECONDS,
  measurementDocument,
  parseArguments,
  rectRelativeTo,
  redactSecret,
} from "./measure_web.mjs";

function validArgs(extra = []) {
  return [
    "--url",
    "http://localhost:3000/feed",
    "--surface",
    "feed",
    "--platform",
    "web",
    "--k",
    "5",
    "--out",
    "measurements/feed.json",
    ...extra,
  ];
}

// ---------------------------------------------------------------------------
// parseArguments
// ---------------------------------------------------------------------------

test("parseArguments: full invocation with defaults", () => {
  assert.deepEqual(parseArguments(validArgs()), {
    ok: true,
    options: {
      help: false,
      root: ".",
      url: "http://localhost:3000/feed",
      surface: "feed",
      platform: "web",
      k: 5,
      out: "measurements/feed.json",
      cookies: [],
    },
  });

  const rooted = parseArguments(validArgs(["--root", "fixture"]));
  assert.equal(rooted.ok, true);
  assert.equal(rooted.options.root, "fixture");
  assert.equal(rooted.options.k, 5);
});

test("parseArguments: --cookie is repeatable and splits at the first =", () => {
  const parsed = parseArguments(
    validArgs([
      "--cookie",
      "__Host-flora_refresh=session-1",
      "--cookie",
      "theme=dark=blue",
    ]),
  );
  assert.equal(parsed.ok, true);
  assert.deepEqual(parsed.options.cookies, [
    { name: "__Host-flora_refresh", value: "session-1" },
    { name: "theme", value: "dark=blue" },
  ]);
});

test("parseArguments: --help wins before required values are checked", () => {
  const parsed = parseArguments(["--help"]);
  assert.equal(parsed.ok, true);
  assert.equal(parsed.options.help, true);
});

test("parseArguments: missing required flags are rejected", () => {
  for (const missing of ["--url", "--surface", "--platform", "--k", "--out"]) {
    const argv = [];
    for (let index = 0; index < validArgs().length; index += 2) {
      if (validArgs()[index] !== missing) {
        argv.push(validArgs()[index], validArgs()[index + 1]);
      }
    }
    const parsed = parseArguments(argv);
    assert.equal(parsed.ok, false, `${missing} must be required`);
    assert.match(parsed.message, /required/);
  }
  assert.equal(parseArguments([]).ok, false);
});

test("parseArguments: unknown, duplicated and valueless flags are rejected", () => {
  const cases = [
    validArgs(["--nope"]),
    validArgs(["--url", "http://localhost:3000/feed"]),
    validArgs(["--cookie"]),
    validArgs(["--cookie", "--surface"]),
    validArgs(["--cookie", "token"]),
    validArgs(["--url"]),
  ];
  for (const argv of cases) {
    const parsed = parseArguments(argv);
    assert.equal(parsed.ok, false, argv.join(" "));
    assert.equal(typeof parsed.message, "string");
    assert.notEqual(parsed.message.length, 0);
  }
});

test("parseArguments: platform, surface, k and url are validated", () => {
  const invalid = [
    ["--platform", "desktop"],
    ["--surface", "../feed"],
    ["--surface", "Feed"],
    ["--k", "0"],
    ["--k", "2.5"],
    ["--k", "abc"],
    ["--url", "ftp://localhost/feed"],
    ["--url", "not a url"],
  ];
  for (const [flag, value] of invalid) {
    const argv = validArgs();
    argv[argv.indexOf(flag) + 1] = value;
    const parsed = parseArguments(argv);
    assert.equal(parsed.ok, false, `${flag} ${value}`);
  }
});

test("parseArguments: login flags are both-or-neither with a default fill delay", () => {
  const anonymous = parseArguments(validArgs());
  assert.equal(anonymous.ok, true);
  assert.equal(anonymous.options.login, undefined);

  const signedIn = parseArguments(
    validArgs([
      "--login-identifier",
      "alice@example.com",
      "--login-password",
      "secret",
    ]),
  );
  assert.equal(signedIn.ok, true);
  assert.deepEqual(signedIn.options.login, {
    identifier: "alice@example.com",
    password: "secret",
    minFillSeconds: DEFAULT_LOGIN_MIN_FILL_SECONDS,
  });
  assert.equal(DEFAULT_LOGIN_MIN_FILL_SECONDS, 3);

  for (const partial of [
    ["--login-identifier", "alice@example.com"],
    ["--login-password", "secret"],
    ["--login-min-fill-seconds", "5"],
  ]) {
    const parsed = parseArguments(validArgs(partial));
    assert.equal(parsed.ok, false, partial.join(" "));
    assert.match(parsed.message, /--login/);
  }
});

test("parseArguments: login min-fill is a non-negative integer", () => {
  const explicit = parseArguments(
    validArgs([
      "--login-identifier",
      "alice@example.com",
      "--login-password",
      "secret",
      "--login-min-fill-seconds",
      "7",
    ]),
  );
  assert.equal(explicit.ok, true);
  assert.equal(explicit.options.login.minFillSeconds, 7);

  for (const value of ["2.5", "-1", "abc", "99999999999999999999"]) {
    const parsed = parseArguments(
      validArgs([
        "--login-identifier",
        "alice@example.com",
        "--login-password",
        "secret",
        "--login-min-fill-seconds",
        value,
      ]),
    );
    assert.equal(parsed.ok, false, `min fill ${value}`);
    assert.match(parsed.message, /non-negative integer/);
  }
});

test("parseArguments: login flags follow the strict duplicate and value rules", () => {
  const cases = [
    validArgs([
      "--login-identifier",
      "a",
      "--login-identifier",
      "b",
      "--login-password",
      "s",
    ]),
    validArgs(["--login-identifier", "a", "--login-password"]),
    validArgs(["--login-identifier", "", "--login-password", "s"]),
    validArgs(["--login-identifier", "a", "--login-password", ""]),
    validArgs([
      "--login-identifier",
      "a",
      "--login-password",
      "s",
      "--login-min-fill-seconds",
      "1",
      "--login-min-fill-seconds",
      "2",
    ]),
  ];
  for (const argv of cases) {
    const parsed = parseArguments(argv);
    assert.equal(parsed.ok, false, argv.join(" "));
    assert.equal(typeof parsed.message, "string");
  }
});

test("redactSecret removes every copy of the secret", () => {
  assert.equal(
    redactSecret("bad secret here: secret", "secret"),
    "bad [redacted] here: [redacted]",
  );
  assert.equal(redactSecret("clean message", "secret"), "clean message");
  assert.equal(redactSecret("clean message", ""), "clean message");
});

// ---------------------------------------------------------------------------
// class names and repeat ids
// ---------------------------------------------------------------------------

test("classPrefix and boxSelector match the generated trellis classes", () => {
  const prefix = classPrefix("web", "feed");
  assert.equal(prefix, "flora-trellis-web-feed-");
  assert.equal(
    boxSelector(prefix, "post_text"),
    ".flora-trellis-web-feed-post_text",
  );
  assert.equal(
    boxSelector(classPrefix("gov", "overview"), "header"),
    ".flora-trellis-gov-overview-header",
  );
});

test("assignRepeatIds numbers rows from zero", () => {
  assert.deepEqual(assignRepeatIds("post", 3), [
    "post[0]",
    "post[1]",
    "post[2]",
  ]);
  assert.deepEqual(assignRepeatIds("post", 0), []);
});

// ---------------------------------------------------------------------------
// frame-relative rounding
// ---------------------------------------------------------------------------

test("rectRelativeTo subtracts the frame origin and rounds every edge", () => {
  const origin = { left: 0.5, top: 0.5, right: 1920.5, bottom: 1080.5 };
  assert.deepEqual(
    rectRelativeTo(
      { left: 24.4, top: 12.5, right: 240.6, bottom: 60.49 },
      origin,
    ),
    { left: 24, top: 12, right: 240, bottom: 60 },
  );
  assert.deepEqual(
    rectRelativeTo(
      { left: 0.5, top: 0.5, right: 1920.5, bottom: 1080.5 },
      origin,
    ),
    { left: 0, top: 0, right: 1920, bottom: 1080 },
  );
});

test("rectRelativeTo keeps the frame's near edge at zero", () => {
  const origin = { left: 12.25, top: 3.75, right: 500, bottom: 500 };
  assert.deepEqual(
    rectRelativeTo(
      { left: 12.25, top: 3.75, right: 37.25, bottom: 28.75 },
      origin,
    ),
    { left: 0, top: 0, right: 25, bottom: 25 },
  );
});

// ---------------------------------------------------------------------------
// measurements document
// ---------------------------------------------------------------------------

test("measurementDocument has the exact conformance shape", () => {
  const document = measurementDocument({
    surface: "feed",
    platform: "web",
    k: 5,
    boxes: [
      { id: "title", left: 240, top: 15, right: 1920, bottom: 60, extra: 1 },
      { id: "post[0]", left: 240, top: 155, right: 1920, bottom: 305 },
    ],
  });
  assert.deepEqual(Object.keys(document), [
    "surface",
    "platform",
    "k",
    "boxes",
  ]);
  assert.deepEqual(Object.keys(document.boxes[0]), [
    "id",
    "left",
    "top",
    "right",
    "bottom",
  ]);
  assert.deepEqual(document, {
    surface: "feed",
    platform: "web",
    k: 5,
    boxes: [
      { id: "title", left: 240, top: 15, right: 1920, bottom: 60 },
      { id: "post[0]", left: 240, top: 155, right: 1920, bottom: 305 },
    ],
  });
});
