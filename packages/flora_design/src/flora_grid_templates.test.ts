import { describe, expect, it } from "vitest";
import {
  FLORA_GRID_WEB_BASE_HEIGHT,
  FLORA_GRID_WEB_BASE_WIDTH,
  SPX_LADDER,
  applyWebGridFrameCssVars,
  gridCanvasSize,
  pickGridTemplate,
  placeGridCanvas,
  resolveWebGridFrame,
  sPx
} from "./flora_grid_templates.js";

describe("gridCanvasSize", () => {
  it("keeps integer steps at s=1 and s=1.2", () => {
    const s1 = gridCanvasSize(pickGridTemplate({ family: "web", width: 1920, height: 945 }));
    expect(s1.step).toBe(15);
    expect(s1.stepFine).toBe(5);
    expect(s1.width).toBe(1920);
    expect(s1.height).toBe(945);
    expect(s1.cols).toBe(128);
    expect(s1.rows).toBe(63);

    const s12 = gridCanvasSize(
      pickGridTemplate({ family: "web", width: 2304, height: 1134 })
    );
    expect(s12.step).toBe(18);
    expect(s12.stepFine).toBe(6);
    expect(s12.width).toBe(2304);
    expect(s12.height).toBe(1134);
  });
});

describe("pickGridTemplate web", () => {
  it("selects s=1 at 1920×945", () => {
    expect(pickGridTemplate({ family: "web", width: 1920, height: 945 }).s).toBe(1);
  });

  it("keeps s=1 with letterbox at 1920×1080", () => {
    const t = pickGridTemplate({ family: "web", width: 1920, height: 1080 });
    expect(t.s).toBe(1);
    const canvas = gridCanvasSize(t);
    const place = placeGridCanvas({
      viewportW: 1920,
      viewportH: 1080,
      canvas
    });
    expect(place.cropX).toBe(0);
    expect(place.cropY).toBe(0);
    expect(place.top).toBe(Math.round((1080 - 945) / 2));
  });

  it("selects s=1.2 at 2304×1134", () => {
    expect(pickGridTemplate({ family: "web", width: 2304, height: 1134 }).s).toBe(1.2);
  });

  it("selects s=1.4 at 2560×1440 with side crop", () => {
    const t = pickGridTemplate({ family: "web", width: 2560, height: 1440 });
    expect(t.s).toBe(1.4);
    const place = placeGridCanvas({
      viewportW: 2560,
      viewportH: 1440,
      canvas: gridCanvasSize(t)
    });
    expect(place.cropX).toBe((2688 - 2560) / 2);
    expect(place.cropY).toBe(0);
  });

  it("selects s=2 at 3840×2160", () => {
    expect(pickGridTemplate({ family: "web", width: 3840, height: 2160 }).s).toBe(2);
  });

  it("selects s=0.6 at 1366×768", () => {
    const t = pickGridTemplate({ family: "web", width: 1366, height: 768 });
    expect(t.s).toBe(0.6);
    const canvas = gridCanvasSize(t);
    const place = placeGridCanvas({
      viewportW: 1366,
      viewportH: 768,
      canvas
    });
    expect(place.cropX).toBe(0);
    expect(place.cropY).toBe(0);
  });

  it("keeps s=0.8 with side crop down to 1440×756", () => {
    const min = pickGridTemplate({ family: "web", width: 1440, height: 756 });
    expect(min.s).toBe(0.8);
    const place = placeGridCanvas({
      viewportW: 1440,
      viewportH: 800,
      canvas: gridCanvasSize(min)
    });
    expect(place.cropX).toBe(48);
    expect(place.cropY).toBe(0);
  });

  it("holds s=0.8 with a 17px scrollbar at 1519×800", () => {
    const t = pickGridTemplate({ family: "web", width: 1519, height: 800 });
    expect(t.s).toBe(0.8);
    const place = placeGridCanvas({
      viewportW: 1519,
      viewportH: 800,
      canvas: gridCanvasSize(t)
    });
    expect(place.cropX).toBe(8.5);
    expect(place.cropY).toBe(0);
  });

  it("drops to s=0.6 below the side crop limit and never crops vertically", () => {
    expect(pickGridTemplate({ family: "web", width: 1439, height: 800 }).s).toBe(0.6);
    expect(pickGridTemplate({ family: "web", width: 1536, height: 755 }).s).toBe(0.6);
  });

  it("holds s=1.2 by height at 1134−17, drops at 1134−18", () => {
    const prev = pickGridTemplate({ family: "web", width: 2304, height: 1134 });
    expect(prev.s).toBe(1.2);
    const hold = pickGridTemplate({
      family: "web",
      width: 2304,
      height: 1134 - 17,
      previousId: prev.id
    });
    expect(hold.s).toBe(1.2);
    const drop = pickGridTemplate({
      family: "web",
      width: 2304,
      height: 1134 - 18,
      previousId: prev.id
    });
    expect(drop.s).toBe(1);
  });

  it("drops s=1.2 below the side crop limit at 2160−1", () => {
    const prev = pickGridTemplate({ family: "web", width: 2304, height: 1134 });
    expect(pickGridTemplate({ family: "web", width: 2160, height: 1134 }).s).toBe(1.2);
    expect(
      pickGridTemplate({ family: "web", width: 2159, height: 1134, previousId: prev.id }).s
    ).toBe(1);
  });

  it("crops when below min template", () => {
    const t = pickGridTemplate({ family: "web", width: 800, height: 400 });
    expect(t.s).toBe(0.6);
    const canvas = gridCanvasSize(t);
    const place = placeGridCanvas({
      viewportW: 800,
      viewportH: 400,
      canvas
    });
    expect(place.cropX).toBeGreaterThan(0);
    expect(place.cropY).toBeGreaterThan(0);
    expect(place.left).toBe(Math.round(0 - place.cropX));
  });
});

describe("pickGridTemplate mobile", () => {
  it("selects s=1 at 390", () => {
    expect(pickGridTemplate({ family: "mobile", width: 390, height: 844 }).s).toBe(1);
  });

  it("selects s=1.2 at min-side 800", () => {
    expect(pickGridTemplate({ family: "mobile", width: 800, height: 1280 }).s).toBe(1.2);
  });

  it("selects s=1.4 at min-side 1024", () => {
    expect(pickGridTemplate({ family: "mobile", width: 1024, height: 1366 }).s).toBe(1.4);
  });

  it("holds s=1.2 with hysteresis at 768−17, drops at 768−18", () => {
    const prev = pickGridTemplate({ family: "mobile", width: 800, height: 1280 });
    expect(prev.s).toBe(1.2);
    const hold = pickGridTemplate({
      family: "mobile",
      width: 768 - 17,
      height: 1280,
      previousId: prev.id
    });
    expect(hold.s).toBe(1.2);
    const drop = pickGridTemplate({
      family: "mobile",
      width: 768 - 18,
      height: 1280,
      previousId: prev.id
    });
    expect(drop.s).toBe(1);
  });
});

describe("placeGridCanvas", () => {
  it("centers the s=1 canvas in a taller viewport", () => {
    const place = placeGridCanvas({
      viewportW: FLORA_GRID_WEB_BASE_WIDTH,
      viewportH: 1080,
      canvas: { width: FLORA_GRID_WEB_BASE_WIDTH, height: FLORA_GRID_WEB_BASE_HEIGHT }
    });
    expect(place.cropX).toBe(0);
    expect(place.cropY).toBe(0);
    expect(place.left).toBe(0);
    expect(place.top).toBe(Math.round((1080 - FLORA_GRID_WEB_BASE_HEIGHT) / 2));
  });
});

describe("3×grid slot", () => {
  it("is 45 at s=1 and 54 at s=1.2", () => {
    const phone = gridCanvasSize(
      pickGridTemplate({ family: "mobile", width: 390, height: 844 })
    );
    const tablet = gridCanvasSize(
      pickGridTemplate({ family: "mobile", width: 800, height: 1280 })
    );
    expect(3 * phone.step).toBe(45);
    expect(3 * tablet.step).toBe(54);
  });
});

describe("sPx", () => {
  it("rounds 2×0.6 to 1", () => {
    expect(sPx(2, 0.6)).toBe(1);
  });

  it("rounds 22×0.6 to 13", () => {
    expect(sPx(22, 0.6)).toBe(13);
  });

  it("rounds 15×1.2 to 18", () => {
    expect(sPx(15, 1.2)).toBe(18);
  });
});

describe("applyWebGridFrameCssVars", () => {
  it("writes --flora-grid-s and ladder --flora-sPx-N from template.s", () => {
    const vars = new Map<string, string>();
    const host = {
      style: {
        setProperty: (name: string, value: string) => {
          vars.set(name, value);
        }
      }
    };
    applyWebGridFrameCssVars(host, resolveWebGridFrame(1366, 768));
    expect(vars.get("--flora-grid-s")).toBe("0.6");
    expect(vars.get("--flora-sPx-2")).toBe("1px");
    expect(vars.get("--flora-sPx-22")).toBe("13px");
    for (const n of SPX_LADDER) {
      expect(vars.get(`--flora-sPx-${n}`)).toBe(`${sPx(n, 0.6)}px`);
    }

    vars.clear();
    applyWebGridFrameCssVars(host, resolveWebGridFrame(2560, 1440));
    expect(vars.get("--flora-grid-s")).toBe("1.4");
    expect(vars.get("--flora-sPx-15")).toBe("21px");
  });
});
