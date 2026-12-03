import { describe, expect, it } from "vitest";

import {
  FloraFilesError,
  MAX_FILE_BYTES,
  MAX_SELECTION_BYTES,
  createFloraFilesApi,
  sanitizeFloraFileName,
} from "./flora_files";
import type {
  FloraFileAsset,
  FloraFilesNativeModule,
  PickDocumentsOptions,
} from "./flora_files";

const CACHE_BASE = "file:///data/user/0/social.flora.mobile/cache/flora_files/";
const CACHE_URI = `${CACHE_BASE}report.pdf`;

type FakeNativeModule = FloraFilesNativeModule & {
  pickRequests: { multiple: boolean; mimeTypes: string[] }[];
  infoRequests: string[];
  deleteRequests: string[];
  clearCount: number;
};

function createAsset(overrides: Partial<FloraFileAsset> = {}): FloraFileAsset {
  return {
    uri: CACHE_URI,
    name: "report.pdf",
    mimeType: "application/pdf",
    sizeBytes: 1024,
    ...overrides,
  };
}

function createFakeNative(overrides: Partial<FloraFilesNativeModule> = {}): FakeNativeModule {
  const fake: FakeNativeModule = {
    pickRequests: [],
    infoRequests: [],
    deleteRequests: [],
    clearCount: 0,
    async pickDocuments(options) {
      fake.pickRequests.push(options);
      return [];
    },
    async getInfo(uri) {
      fake.infoRequests.push(uri);
      return { exists: true, sizeBytes: 1024, mimeType: "application/pdf" };
    },
    async deleteCacheFile(uri) {
      fake.deleteRequests.push(uri);
    },
    async clearCache() {
      fake.clearCount += 1;
    },
    ...overrides,
  };
  return fake;
}

describe("pickDocuments options", () => {
  it("defaults to a single document with the any-type MIME filter", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);

    await api.pickDocuments();

    expect(native.pickRequests).toEqual([{ multiple: false, mimeTypes: ["*/*"] }]);
  });

  it("normalizes MIME filters and deduplicates them", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);

    await api.pickDocuments({
      multiple: true,
      mimeTypes: [" IMAGE/PNG ", "", "image/png", "application/pdf ", "*/*"],
    });

    expect(native.pickRequests).toEqual([
      { multiple: true, mimeTypes: ["image/png", "application/pdf", "*/*"] },
    ]);
  });

  it("falls back to any type when every MIME filter is blank", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);

    await api.pickDocuments({ mimeTypes: ["", "   "] });

    expect(native.pickRequests[0]).toEqual({ multiple: false, mimeTypes: ["*/*"] });
  });

  it("rejects a non-boolean multiple flag before calling the platform", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);
    const options = { multiple: "yes" } as unknown as PickDocumentsOptions;

    await expect(api.pickDocuments(options)).rejects.toMatchObject({ code: "invalid_options" });
    expect(native.pickRequests).toHaveLength(0);
  });

  it("rejects a non-array MIME filter list", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);
    const options = { mimeTypes: "image/png" } as unknown as PickDocumentsOptions;

    await expect(api.pickDocuments(options)).rejects.toMatchObject({ code: "invalid_options" });
    expect(native.pickRequests).toHaveLength(0);
  });

  it("rejects non-string MIME filters", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);
    const options = { mimeTypes: ["image/png", 42] } as unknown as PickDocumentsOptions;

    await expect(api.pickDocuments(options)).rejects.toMatchObject({ code: "invalid_options" });
    expect(native.pickRequests).toHaveLength(0);
  });

  it("rejects a non-object options value", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);

    await expect(
      api.pickDocuments(null as unknown as PickDocumentsOptions),
    ).rejects.toMatchObject({ code: "invalid_options" });
    expect(native.pickRequests).toHaveLength(0);
  });
});

describe("pickDocuments results", () => {
  it("trims a multi-selection to one asset when multiple is not requested", async () => {
    const native = createFakeNative();
    native.pickDocuments = async (options) => {
      native.pickRequests.push(options);
      return [
        createAsset(),
        createAsset({ uri: `${CACHE_BASE}notes.txt`, name: "notes.txt", mimeType: "text/plain" }),
      ];
    };
    const api = createFloraFilesApi(native);

    const assets = await api.pickDocuments();

    expect(assets).toEqual([createAsset()]);
  });

  it("keeps every asset for a multiple selection", async () => {
    const native = createFakeNative();
    native.pickDocuments = async (options) => {
      native.pickRequests.push(options);
      return [
        createAsset(),
        createAsset({ uri: `${CACHE_BASE}notes.txt`, name: "notes.txt", mimeType: "text/plain" }),
      ];
    };
    const api = createFloraFilesApi(native);

    const assets = await api.pickDocuments({ multiple: true });

    expect(assets).toHaveLength(2);
    expect(assets[1]).toEqual({
      uri: `${CACHE_BASE}notes.txt`,
      name: "notes.txt",
      mimeType: "text/plain",
      sizeBytes: 1024,
    });
  });

  it("sanitizes hostile display names returned by the platform", async () => {
    const native = createFakeNative();
    native.pickDocuments = async () => [
      createAsset({ name: "../../evil\u0000\nname.txt" }),
    ];
    const api = createFloraFilesApi(native);

    const assets = await api.pickDocuments();

    expect(assets[0].name).toBe("evilname.txt");
  });

  it("rejects an asset outside the module cache", async () => {
    const native = createFakeNative();
    native.pickDocuments = async () => [createAsset({ uri: "content://media/external/42" })];
    const api = createFloraFilesApi(native);

    await expect(api.pickDocuments()).rejects.toMatchObject({ code: "outside_cache" });
  });

  it("rejects a non-array native result", async () => {
    const native = createFakeNative();
    native.pickDocuments = async () => ({ uri: CACHE_URI });
    const api = createFloraFilesApi(native);

    await expect(api.pickDocuments()).rejects.toMatchObject({ code: "invalid_response" });
  });

  it("rejects an asset with a fractional size", async () => {
    const native = createFakeNative();
    native.pickDocuments = async () => [createAsset({ sizeBytes: 1024.5 })];
    const api = createFloraFilesApi(native);

    await expect(api.pickDocuments()).rejects.toMatchObject({ code: "invalid_response" });
  });

  it("rejects a file above the per-file cap", async () => {
    const native = createFakeNative();
    native.pickDocuments = async () => [createAsset({ sizeBytes: MAX_FILE_BYTES + 1 })];
    const api = createFloraFilesApi(native);

    await expect(api.pickDocuments()).rejects.toMatchObject({ code: "file_too_large" });
  });

  it("accepts a file exactly at the per-file cap", async () => {
    const native = createFakeNative();
    native.pickDocuments = async () => [createAsset({ sizeBytes: MAX_FILE_BYTES })];
    const api = createFloraFilesApi(native);

    const assets = await api.pickDocuments();

    expect(assets).toHaveLength(1);
  });

  it("rejects a selection above the total cap", async () => {
    const chunkBytes = 52 * 1024 * 1024;
    const native = createFakeNative();
    native.pickDocuments = async () =>
      Array.from({ length: 5 }, (_unused, index) =>
        createAsset({
          uri: `${CACHE_BASE}part-${index}.bin`,
          name: `part-${index}.bin`,
          mimeType: "application/octet-stream",
          sizeBytes: chunkBytes,
        }),
      );
    const api = createFloraFilesApi(native);

    await expect(api.pickDocuments({ multiple: true })).rejects.toMatchObject({
      code: "selection_too_large",
    });
  });

  it("accepts a selection exactly at the total cap", async () => {
    const native = createFakeNative();
    native.pickDocuments = async () =>
      Array.from({ length: 4 }, (_unused, index) =>
        createAsset({
          uri: `${CACHE_BASE}chunk-${index}.bin`,
          name: `chunk-${index}.bin`,
          mimeType: "application/octet-stream",
          sizeBytes: MAX_FILE_BYTES,
        }),
      );
    const api = createFloraFilesApi(native);

    const assets = await api.pickDocuments({ multiple: true });

    expect(assets).toHaveLength(4);
    expect(assets.reduce((total, asset) => total + asset.sizeBytes, 0)).toBe(MAX_SELECTION_BYTES);
  });

  it("propagates a native picking error unchanged", async () => {
    const failure = new FloraFilesError("pick_in_progress", "busy");
    const native = createFakeNative();
    native.pickDocuments = async () => {
      throw failure;
    };
    const api = createFloraFilesApi(native);

    await expect(api.pickDocuments()).rejects.toBe(failure);
  });
});

describe("cache-only URIs", () => {
  it("rejects a content URI for getInfo without calling the platform", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);

    await expect(api.getInfo("content://media/external/42")).rejects.toMatchObject({
      code: "outside_cache",
    });
    expect(native.infoRequests).toHaveLength(0);
  });

  it("rejects a file URI outside the module cache", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);

    await expect(
      api.getInfo("file:///data/user/0/social.flora.mobile/cache/other/secret.txt"),
    ).rejects.toMatchObject({ code: "outside_cache" });
    expect(native.infoRequests).toHaveLength(0);
  });

  it("rejects path traversal in a cache URI", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);

    await expect(
      api.deleteCacheFile(`${CACHE_BASE}../secret.txt`),
    ).rejects.toMatchObject({ code: "outside_cache" });
    expect(native.deleteRequests).toHaveLength(0);
  });

  it("rejects a malformed or relative URI", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);

    await expect(api.deleteCacheFile("report.pdf")).rejects.toMatchObject({
      code: "outside_cache",
    });
    expect(native.deleteRequests).toHaveLength(0);
  });

  it("passes a cache URI to getInfo and returns its info", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);

    const info = await api.getInfo(CACHE_URI);

    expect(native.infoRequests).toEqual([CACHE_URI]);
    expect(info).toEqual({ exists: true, sizeBytes: 1024, mimeType: "application/pdf" });
  });

  it("keeps a null MIME type from the native info call", async () => {
    const native = createFakeNative();
    native.getInfo = async () => ({ exists: false, sizeBytes: 0, mimeType: null });
    const api = createFloraFilesApi(native);

    await expect(api.getInfo(CACHE_URI)).resolves.toEqual({
      exists: false,
      sizeBytes: 0,
      mimeType: null,
    });
  });

  it("rejects a malformed native info result", async () => {
    const native = createFakeNative();
    native.getInfo = async () => ({ exists: "yes", sizeBytes: 0, mimeType: null });
    const api = createFloraFilesApi(native);

    await expect(api.getInfo(CACHE_URI)).rejects.toMatchObject({ code: "invalid_response" });
  });

  it("deletes a cache file through the platform", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);

    await api.deleteCacheFile(CACHE_URI);

    expect(native.deleteRequests).toEqual([CACHE_URI]);
  });

  it("propagates a native delete error unchanged", async () => {
    const failure = new Error("native delete failed");
    const native = createFakeNative();
    native.deleteCacheFile = async () => {
      throw failure;
    };
    const api = createFloraFilesApi(native);

    await expect(api.deleteCacheFile(CACHE_URI)).rejects.toBe(failure);
  });

  it("clears the cache through the platform", async () => {
    const native = createFakeNative();
    const api = createFloraFilesApi(native);

    await api.clearCache();

    expect(native.clearCount).toBe(1);
  });
});

describe("sanitizeFloraFileName", () => {
  it("keeps only the last path segment", () => {
    expect(sanitizeFloraFileName("../../etc/passwd")).toBe("passwd");
    expect(sanitizeFloraFileName("C:\\Users\\egor\\Report.PDF")).toBe("Report.PDF");
    expect(sanitizeFloraFileName("a/b\\\\c.txt")).toBe("c.txt");
  });

  it("removes control characters", () => {
    expect(sanitizeFloraFileName("\u0000\u0001report\u007F\u009F.pdf")).toBe("report.pdf");
  });

  it("collapses ASCII whitespace runs", () => {
    expect(sanitizeFloraFileName("quarterly \t\n report.pdf")).toBe("quarterly report.pdf");
  });

  it("trims whitespace and dots from both edges", () => {
    expect(sanitizeFloraFileName("  ...report.pdf...  ")).toBe("report.pdf");
  });

  it("falls back to the default name for an empty or dot-only segment", () => {
    expect(sanitizeFloraFileName("")).toBe("file");
    expect(sanitizeFloraFileName("   ")).toBe("file");
    expect(sanitizeFloraFileName("..")).toBe("file");
    expect(sanitizeFloraFileName("folder/")).toBe("folder");
  });

  it("caps the name at the published length", () => {
    expect(sanitizeFloraFileName("a".repeat(200))).toHaveLength(128);
  });
});

describe("a build without the native module", () => {
  it("fails every call with module_unavailable", async () => {
    const api = createFloraFilesApi(null);

    await expect(api.pickDocuments()).rejects.toMatchObject({ code: "module_unavailable" });
    await expect(api.getInfo(CACHE_URI)).rejects.toMatchObject({ code: "module_unavailable" });
    await expect(api.deleteCacheFile(CACHE_URI)).rejects.toMatchObject({
      code: "module_unavailable",
    });
    await expect(api.clearCache()).rejects.toMatchObject({ code: "module_unavailable" });
  });
});
