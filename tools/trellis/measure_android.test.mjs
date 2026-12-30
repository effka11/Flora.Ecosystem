import assert from "node:assert/strict";
import { test } from "node:test";

import {
  PLATFORM,
  ROOT_RESOURCE_ID,
  assignRepeatIds,
  buildMeasurements,
  cellOf,
  edgeDp,
  measurementDocument,
  parseArguments,
  parseBounds,
  parseNodes,
  parseWmDensity,
  parseWmSize,
  pxToDp,
  startCommandArguments,
} from "./measure_android.mjs";

const SURFACE = "login";
const K = 5;
const DPI = 480;
const SIZE_PX = { widthPx: 1080, heightPx: 2340 };

function layout(overrides = {}) {
  return {
    path: "design/layout/mobile/login.json",
    frame: { cols: 72, rows: 156 },
    boxes: [
      { id: "top_bar" },
      { id: "email_field" },
      { id: "password_field" },
      { id: "submit_button" },
      { id: "login_error" },
    ],
    ...overrides,
  };
}

// Inline UIAutomator hierarchy of the measured SignIn surface. Pixel bounds are
// dp * 3 (density 480 dpi) relative to the window origin.
const HIERARCHY = `<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>
<hierarchy rotation="0">
  <node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="social.flora.mobile.dev" bounds="[0,0][1080,2340]">
    <node index="0" text="" resource-id="shell_root" class="android.view.View" package="social.flora.mobile.dev" bounds="[0,0][1080,2340]">
      <node index="0" text="" resource-id="top_bar" class="android.view.View" package="social.flora.mobile.dev" bounds="[0,0][1080,255]" />
      <node index="1" text="Sign in" resource-id="" class="android.widget.TextView" package="social.flora.mobile.dev" bounds="[132,90][312,150]" />
      <node index="2" text="Email" resource-id="email_field" class="android.widget.EditText" package="social.flora.mobile.dev" bounds="[60,330][1020,555]" />
      <node index="3" text="Password" resource-id="password_field" class="android.widget.EditText" package="social.flora.mobile.dev" bounds="[60,600][1020,825]" />
      <node index="4" text="Sign in" resource-id="submit_button" class="android.widget.Button" package="social.flora.mobile.dev" bounds="[60,870][1020,1050]" />
      <node index="5" text="" resource-id="login_error" class="android.view.View" package="social.flora.mobile.dev" bounds="[60,1095][1020,1275]" />
    </node>
  </node>
</hierarchy>`;

function measure(xml = HIERARCHY, options = {}) {
  return buildMeasurements({
    surface: SURFACE,
    k: K,
    layout: layout(options.layout ?? {}),
    sizePx: SIZE_PX,
    densityDpi: DPI,
    xml,
    ...options.build,
  });
}

// ---------------------------------------------------------------------------
// parseArguments
// ---------------------------------------------------------------------------

function validArgs(extra = []) {
  return [
    "--serial",
    "RFCY11L8FDL",
    "--activity",
    "social.flora.mobile.dev/social.flora.mobile.shell.FloraShellActivity",
    "--surface",
    "login",
    "--k",
    "5",
    "--out",
    "target/wave164/mobile_login_measure.json",
    ...extra,
  ];
}

test("parseArguments: full invocation with defaults", () => {
  assert.deepEqual(parseArguments(validArgs()), {
    ok: true,
    options: {
      help: false,
      serial: "RFCY11L8FDL",
      activity:
        "social.flora.mobile.dev/social.flora.mobile.shell.FloraShellActivity",
      surface: "login",
      k: 5,
      out: "target/wave164/mobile_login_measure.json",
      layout: null,
      extras: [],
    },
  });
});

test("parseArguments: --layout is optional and --help wins", () => {
  const parsed = parseArguments(
    validArgs(["--layout", "design/layout/mobile/login.json"]),
  );
  assert.equal(parsed.ok, true);
  assert.equal(parsed.options.layout, "design/layout/mobile/login.json");

  const help = parseArguments(["--help"]);
  assert.equal(help.ok, true);
  assert.equal(help.options.help, true);
});

test("parseArguments: missing required flags are rejected", () => {
  for (const missing of [
    "--serial",
    "--activity",
    "--surface",
    "--k",
    "--out",
  ]) {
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
});

test("parseArguments: unknown, duplicate and valueless flags are rejected", () => {
  const cases = [
    validArgs(["--nope"]),
    validArgs(["--serial", "OTHER"]),
    validArgs(["--k"]),
    validArgs(["--surface", "Login"]),
    validArgs(["--k", "0"]),
    validArgs(["--k", "2.5"]),
    validArgs(["--activity", "social.flora.mobile.dev"]),
    validArgs(["--serial", "a;b"]),
  ];
  for (const argv of cases) {
    const parsed = parseArguments(argv);
    assert.equal(parsed.ok, false, argv.join(" "));
    assert.equal(typeof parsed.message, "string");
    assert.notEqual(parsed.message.length, 0);
  }
});

// ---------------------------------------------------------------------------
// --extra (debug intent extras)
// ---------------------------------------------------------------------------

test("parseArguments: --extra is repeatable and keeps both pairs in order", () => {
  const parsed = parseArguments(
    validArgs([
      "--extra",
      "flora_shell_screen=not_found",
      "--extra",
      "flag=true",
    ]),
  );
  assert.equal(parsed.ok, true);
  assert.deepEqual(parsed.options.extras, [
    { key: "flora_shell_screen", value: "not_found" },
    { key: "flag", value: "true" },
  ]);
});

test("parseArguments: --extra keeps `=` characters of the value", () => {
  const parsed = parseArguments(validArgs(["--extra", "token=a=b"]));
  assert.equal(parsed.ok, true);
  assert.deepEqual(parsed.options.extras, [{ key: "token", value: "a=b" }]);
});

test("parseArguments: malformed --extra forms are rejected", () => {
  const cases = [
    validArgs(["--extra"]),
    validArgs(["--extra", "--surface"]),
    validArgs(["--extra", "nokey"]),
    validArgs(["--extra", "=value"]),
    validArgs(["--extra", "key="]),
    validArgs(["--extra", "1key=value"]),
    validArgs(["--extra", "bad key=value"]),
  ];
  for (const argv of cases) {
    const parsed = parseArguments(argv);
    assert.equal(parsed.ok, false, argv.join(" "));
    assert.match(parsed.message, /--extra/);
  }
});

test("startCommandArguments builds the am start command with extras", () => {
  const activity =
    "social.flora.mobile.dev/social.flora.mobile.shell.FloraShellActivity";
  assert.deepEqual(startCommandArguments(activity), [
    "shell",
    "am",
    "start",
    "-W",
    "-n",
    activity,
  ]);
  assert.deepEqual(
    startCommandArguments(activity, [
      { key: "flora_shell_screen", value: "not_found" },
      { key: "flag", value: "true" },
    ]),
    [
      "shell",
      "am",
      "start",
      "-W",
      "--activity-single-top",
      "-n",
      activity,
      "--es",
      "flora_shell_screen",
      "not_found",
      "--es",
      "flag",
      "true",
    ],
  );
});

// ---------------------------------------------------------------------------
// wm size / wm density
// ---------------------------------------------------------------------------

test("parseWmSize reads physical size and prefers an override", () => {
  assert.deepEqual(parseWmSize("Physical size: 1080x2340\n"), {
    widthPx: 1080,
    heightPx: 2340,
  });
  assert.deepEqual(
    parseWmSize("Physical size: 1080x2340\nOverride size: 720x1560\n"),
    { widthPx: 720, heightPx: 1560 },
  );
  assert.equal(parseWmSize("Physical size: unknown"), null);
  assert.equal(parseWmSize(""), null);
});

test("parseWmDensity reads physical density and prefers an override", () => {
  assert.deepEqual(parseWmDensity("Physical density: 480\n"), { dpi: 480 });
  assert.deepEqual(
    parseWmDensity("Physical density: 480\nOverride density: 420\n"),
    { dpi: 420 },
  );
  assert.equal(parseWmDensity("Physical density: unknown"), null);
  assert.equal(parseWmDensity(""), null);
});

// ---------------------------------------------------------------------------
// bounds and nodes
// ---------------------------------------------------------------------------

test("parseBounds accepts the uiautomator form and rejects degenerate rects", () => {
  assert.deepEqual(parseBounds("[0,0][1080,2340]"), {
    left: 0,
    top: 0,
    right: 1080,
    bottom: 2340,
  });
  assert.deepEqual(parseBounds("[60,330][1020,555]"), {
    left: 60,
    top: 330,
    right: 1020,
    bottom: 555,
  });
  assert.equal(parseBounds("[10,10][10,20]"), null);
  assert.equal(parseBounds("[10,10][20,10]"), null);
  assert.equal(parseBounds("0,0,20,20"), null);
  assert.equal(parseBounds(""), null);
});

test("parseNodes reads resource ids, decoded text and bounds", () => {
  const nodes = parseNodes(
    '<hierarchy><node resource-id="shell_root" text="A &amp; B" class="android.view.View" bounds="[0,0][1080,2340]" /><node resource-id="email_field" text="" bounds="[60,330][1020,555]" /></hierarchy>',
  );
  assert.equal(nodes.length, 2);
  assert.deepEqual(nodes[0], {
    resourceId: "shell_root",
    text: "A & B",
    className: "android.view.View",
    packageName: "",
    bounds: { left: 0, top: 0, right: 1080, bottom: 2340 },
  });
  assert.equal(nodes[1].resourceId, "email_field");
  assert.equal(nodes[1].text, "");
  assert.equal(parseNodes("").length, 0);
});

// ---------------------------------------------------------------------------
// unit conversion
// ---------------------------------------------------------------------------

test("pxToDp and edgeDp convert with the display density", () => {
  assert.equal(pxToDp(0, 480), 0);
  assert.equal(pxToDp(255, 480), 85);
  assert.equal(pxToDp(1080, 480), 360);
  assert.equal(edgeDp(330, 0, 480), 110);
  assert.equal(edgeDp(555, 0, 480), 185);
  assert.equal(edgeDp(255, 0, 420), 97);
});

test("cellOf accepts whole cells and rejects fractions", () => {
  assert.equal(cellOf(0, 5), 0);
  assert.equal(cellOf(85, 5), 17);
  assert.equal(cellOf(365, 5), 73);
  assert.equal(cellOf(37, 5), null);
  assert.equal(cellOf(85, 0), null);
});

// ---------------------------------------------------------------------------
// measurements document
// ---------------------------------------------------------------------------

test("buildMeasurements converts the inline hierarchy to frame-relative dp", () => {
  assert.deepEqual(measure(), {
    surface: "login",
    platform: "mobile",
    k: 5,
    boxes: [
      { id: "top_bar", left: 0, top: 0, right: 360, bottom: 85 },
      { id: "email_field", left: 20, top: 110, right: 340, bottom: 185 },
      { id: "password_field", left: 20, top: 200, right: 340, bottom: 275 },
      { id: "submit_button", left: 20, top: 290, right: 340, bottom: 350 },
      { id: "login_error", left: 20, top: 365, right: 340, bottom: 425 },
    ],
  });
  assert.equal(PLATFORM, "mobile");
  assert.equal(ROOT_RESOURCE_ID, "shell_root");
});

test("buildMeasurements subtracts a root origin that is not at zero", () => {
  const shifted = HIERARCHY.replace(/\[([^\]]+)\]\[([^\]]+)\]/g, (raw) => {
    const match = /^\[(\d+),(\d+)\]\[(\d+),(\d+)\]$/.exec(raw);
    const [left, top, right, bottom] = match.slice(1).map(Number);
    return `[${left + 30},${top + 60}][${right + 30},${bottom + 60}]`;
  });
  const document = measure(shifted);
  assert.deepEqual(document.boxes[1], {
    id: "email_field",
    left: 20,
    top: 110,
    right: 340,
    bottom: 185,
  });
});

test("buildMeasurements falls back to the window root when shell_root is absent", () => {
  const document = measure(
    HIERARCHY.replace('resource-id="shell_root"', 'resource-id=""'),
  );
  assert.equal(document.boxes.length, 5);
  assert.deepEqual(document.boxes[0], {
    id: "top_bar",
    left: 0,
    top: 0,
    right: 360,
    bottom: 85,
  });
});

test("buildMeasurements errors clearly when a box id is missing", () => {
  assert.throws(
    () =>
      measure(
        HIERARCHY.replace('resource-id="submit_button"', 'resource-id=""'),
      ),
    /missing box id\(s\) in the UI hierarchy: submit_button/,
  );
});

test("buildMeasurements rejects edges that are not whole cells", () => {
  assert.throws(
    () =>
      measure(HIERARCHY.replace("[60,330][1020,555]", "[63,330][1020,555]")),
    /box "email_field": left edge 21 dp is not a multiple of k=5/,
  );
});

test("buildMeasurements rejects a layout frame that does not match the window", () => {
  assert.throws(
    () => measure(HIERARCHY, { layout: { frame: { cols: 72, rows: 155 } } }),
    /content root frame 72x156 cells does not match the layout frame 72x155/,
  );
});

// ---------------------------------------------------------------------------
// repeat rows
// ---------------------------------------------------------------------------

const REPEAT_LAYOUT = {
  path: "design/layout/mobile/settings.json",
  frame: { cols: 72, rows: 156 },
  boxes: [
    { id: "top_bar" },
    {
      id: "sections",
      repeat: { item: "section", axis: "y", item_h: 17, gap: 2 },
    },
    { id: "section" },
  ],
};

const REPEAT_HIERARCHY = `<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>
<hierarchy rotation="0">
  <node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="social.flora.mobile.dev" bounds="[0,0][1080,2340]">
    <node index="0" text="" resource-id="shell_root" class="android.view.View" package="social.flora.mobile.dev" bounds="[0,0][1080,2340]">
      <node index="0" text="" resource-id="top_bar" class="android.view.View" package="social.flora.mobile.dev" bounds="[0,0][1080,255]" />
      <node index="1" text="" resource-id="sections" class="android.view.View" package="social.flora.mobile.dev" bounds="[60,330][1020,2295]" />
      <node index="2" text="Account" resource-id="section" class="android.view.View" package="social.flora.mobile.dev" bounds="[60,330][1020,585]" />
      <node index="3" text="Privacy" resource-id="section" class="android.view.View" package="social.flora.mobile.dev" bounds="[60,600][1020,855]" />
      <node index="4" text="Security" resource-id="section" class="android.view.View" package="social.flora.mobile.dev" bounds="[60,870][1020,1125]" />
    </node>
  </node>
</hierarchy>`;

function measureRepeat(xml = REPEAT_HIERARCHY) {
  return buildMeasurements({
    surface: "settings",
    k: K,
    layout: REPEAT_LAYOUT,
    sizePx: SIZE_PX,
    densityDpi: DPI,
    xml,
  });
}

test("assignRepeatIds numbers rows from zero", () => {
  assert.deepEqual(assignRepeatIds("section", 3), [
    "section[0]",
    "section[1]",
    "section[2]",
  ]);
  assert.deepEqual(assignRepeatIds("section", 0), []);
});

test("buildMeasurements expands a repeat template into numbered rows", () => {
  const document = measureRepeat();
  assert.deepEqual(
    document.boxes.map((box) => box.id),
    ["top_bar", "sections", "section[0]", "section[1]", "section[2]"],
  );
  assert.deepEqual(document.boxes[2], {
    id: "section[0]",
    left: 20,
    top: 110,
    right: 340,
    bottom: 195,
  });
  assert.deepEqual(document.boxes[3], {
    id: "section[1]",
    left: 20,
    top: 200,
    right: 340,
    bottom: 285,
  });
  assert.deepEqual(document.boxes[4], {
    id: "section[2]",
    left: 20,
    top: 290,
    right: 340,
    bottom: 375,
  });
});

test("buildMeasurements rejects a repeat template with no rendered rows", () => {
  assert.throws(
    () =>
      measureRepeat(
        REPEAT_HIERARCHY.replaceAll('resource-id="section"', 'resource-id=""'),
      ),
    /missing box id\(s\) in the UI hierarchy: section/,
  );
});

const REPEAT_CHILD_LAYOUT = {
  path: "design/layout/mobile/notifications.json",
  frame: { cols: 72, rows: 156 },
  boxes: [
    { id: "top_bar" },
    {
      id: "list",
      repeat: { item: "row", axis: "y", item_h: 24, gap: 0 },
    },
    { id: "row", parent: "list" },
    { id: "row_icon", parent: "row" },
    { id: "row_body", parent: "row" },
    { id: "row_text", parent: "row_body" },
  ],
};

const REPEAT_CHILD_HIERARCHY = `<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>
<hierarchy rotation="0">
  <node index="0" resource-id="shell_root" bounds="[0,0][1080,2340]">
    <node index="0" resource-id="top_bar" bounds="[0,0][1080,255]" />
    <node index="1" resource-id="list" bounds="[0,390][1080,2085]" />
    <node index="2" resource-id="row" bounds="[0,0][1080,360]">
      <node index="0" resource-id="row_icon" bounds="[45,105][180,240]" />
      <node index="1" resource-id="row_body" bounds="[225,75][1005,495]">
        <node index="0" resource-id="row_text" bounds="[225,75][1005,195]" />
      </node>
    </node>
    <node index="3" resource-id="row" bounds="[0,360][1080,720]">
      <node index="0" resource-id="row_icon" bounds="[45,465][180,600]" />
      <node index="1" resource-id="row_body" bounds="[225,435][1005,855]">
        <node index="0" resource-id="row_text" bounds="[225,435][1005,555]" />
      </node>
    </node>
  </node>
</hierarchy>`;

test("buildMeasurements numbers descendants of a repeat template per row", () => {
  const document = buildMeasurements({
    surface: "notifications",
    k: K,
    layout: REPEAT_CHILD_LAYOUT,
    sizePx: SIZE_PX,
    densityDpi: DPI,
    xml: REPEAT_CHILD_HIERARCHY,
  });
  assert.deepEqual(
    document.boxes.map((box) => box.id),
    [
      "top_bar",
      "list",
      "row[0]",
      "row[1]",
      "row_icon[0]",
      "row_icon[1]",
      "row_body[0]",
      "row_body[1]",
      "row_text[0]",
      "row_text[1]",
    ],
  );
  assert.deepEqual(
    document.boxes.find((box) => box.id === "row_text[1]"),
    {
      id: "row_text[1]",
      left: 75,
      top: 145,
      right: 335,
      bottom: 185,
    },
  );
});

test("buildMeasurements rejects a repeat template child with no rows", () => {
  assert.throws(
    () =>
      buildMeasurements({
        surface: "notifications",
        k: K,
        layout: REPEAT_CHILD_LAYOUT,
        sizePx: SIZE_PX,
        densityDpi: DPI,
        xml: REPEAT_CHILD_HIERARCHY.replaceAll(
          'resource-id="row_text"',
          'resource-id=""',
        ),
      }),
    /missing box id\(s\) in the UI hierarchy: row_text/,
  );
});

test("measurementDocument has the exact conformance shape", () => {
  const document = measurementDocument({
    surface: "login",
    k: 5,
    boxes: [
      { id: "top_bar", left: 0, top: 0, right: 360, bottom: 85, extra: 1 },
    ],
  });
  assert.deepEqual(Object.keys(document), [
    "surface",
    "platform",
    "k",
    "boxes",
  ]);
  assert.deepEqual(document, {
    surface: "login",
    platform: "mobile",
    k: 5,
    boxes: [{ id: "top_bar", left: 0, top: 0, right: 360, bottom: 85 }],
  });
});
