import { describe, expect, it } from "vitest";
import { runMigrations, type KeyValueStore } from "./migrations.js";

function memoryStore(initial: Record<string, string> = {}): KeyValueStore & {
  values: Record<string, string>;
} {
  const values: Record<string, string> = { ...initial };
  return {
    values,
    async getString(key) {
      return values[key] ?? null;
    },
    async setString(key, value) {
      values[key] = value;
    },
    async delete(key) {
      delete values[key];
    },
  };
}

function orderedMigrations(ran: number[]) {
  return [1, 2, 3].map((version) => ({
    version,
    up: async () => {
      ran.push(version);
    },
  }));
}

describe("runMigrations", () => {
  it("runs only migrations after a strict integer version", async () => {
    const store = memoryStore({ "flora.storage.version": "2" });
    const ran: number[] = [];
    await runMigrations(store, orderedMigrations(ran));
    expect(ran).toEqual([3]);
    expect(store.values["flora.storage.version"]).toBe("3");
  });

  it("treats a malformed version as unversioned instead of skipping migrations", async () => {
    for (const raw of ["2abc", "1e9", "-1", "NaN"]) {
      const store = memoryStore({ "flora.storage.version": raw });
      const ran: number[] = [];
      await runMigrations(store, orderedMigrations(ran));
      expect(ran).toEqual([1, 2, 3]);
      expect(store.values["flora.storage.version"]).toBe("3");
    }
  });

  it("does not run old migrations for a version ahead of the build", async () => {
    const store = memoryStore({ "flora.storage.version": "999" });
    const ran: number[] = [];
    await runMigrations(store, orderedMigrations(ran));
    expect(ran).toEqual([]);
  });
});
