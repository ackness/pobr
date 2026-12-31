import { describe, expect, test } from "bun:test";
import {
  clearSessionVersionSnapshot,
  detectVersionMismatch,
  dismissFingerprint,
  fetchDeployedVersion,
  isDismissedFingerprint,
  parseVersionInfo,
  readSessionVersionSnapshot,
  versionFingerprint,
  writeSessionVersionSnapshot,
  type DeployedVersionInfo,
} from "./DataVersionNotice";

function memoryStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear() {
      map.clear();
    },
    getItem(key: string) {
      return map.has(key) ? map.get(key)! : null;
    },
    key(index: number) {
      return [...map.keys()][index] ?? null;
    },
    removeItem(key: string) {
      map.delete(key);
    },
    setItem(key: string, value: string) {
      map.set(key, value);
    },
  };
}

describe("DataVersionNotice", () => {
  test("parseVersionInfo validates finalize.mjs /version.json schema and rejects invalid payloads", () => {
    expect(parseVersionInfo(null)).toBeNull();
    expect(parseVersionInfo("<html>404</html>")).toBeNull();
    expect(parseVersionInfo({})).toBeNull();
    expect(
      parseVersionInfo({
        game_patch: "0.4.0g",
        facts_sha256: "abc123",
        realm: "international",
        schema_version: 2,
        revision: "0123456789abcdef0123456789abcdef01234567",
        core_version: "0.1.14",
      }),
    ).toEqual({
      game_patch: "0.4.0g",
      facts_sha256: "abc123",
      realm: "international",
      schema_version: 2,
      revision: "0123456789abcdef0123456789abcdef01234567",
      core_version: "0.1.14",
    });
  });

  test("returns no mismatch when deployed version matches loaded pack, sha, and core", () => {
    const deployed: DeployedVersionInfo = {
      game_patch: "0.4.0g",
      facts_sha256: "sha-a",
      core_version: "0.1.14",
      revision: "aaaa",
    };
    const res = detectVersionMismatch(
      deployed,
      { pack: "0.4.0g", factsSha256: "sha-a", coreVersion: "0.1.14" },
      deployed,
    );
    expect(res.mismatch).toBeNull();
    expect(res.refreshedBaseline).toBe(false);
  });

  test("detects game pack mismatch by facts_sha256 or game_patch", () => {
    const bySha = detectVersionMismatch(
      { game_patch: "0.4.0g", facts_sha256: "sha-new", core_version: "0.1.14" },
      { pack: "0.4.0g", factsSha256: "sha-old", coreVersion: "0.1.14" },
    );
    expect(bySha.mismatch?.reason).toBe("pack");
    expect(bySha.mismatch?.nextPack).toBe("0.4.0g");

    const byPatch = detectVersionMismatch(
      { game_patch: "0.4.1", facts_sha256: "sha-new" },
      { pack: "0.4.0g" },
    );
    expect(byPatch.mismatch?.reason).toBe("pack");
    expect(byPatch.mismatch?.currentPack).toBe("0.4.0g");
    expect(byPatch.mismatch?.nextPack).toBe("0.4.1");
  });

  test("detects core_version and session revision build mismatches, and handles F5 catch-up", () => {
    const coreDiff = detectVersionMismatch(
      { game_patch: "0.4.0g", facts_sha256: "sha-a", core_version: "0.1.15" },
      { pack: "0.4.0g", factsSha256: "sha-a", coreVersion: "0.1.14" },
    );
    expect(coreDiff.mismatch?.reason).toBe("build");
    expect(coreDiff.mismatch?.nextCore).toBe("0.1.15");

    const revDiff = detectVersionMismatch(
      { game_patch: "0.4.0g", facts_sha256: "sha-a", core_version: "0.1.14", revision: "rev-2" },
      { pack: "0.4.0g", factsSha256: "sha-a", coreVersion: "0.1.14" },
      { game_patch: "0.4.0g", facts_sha256: "sha-a", core_version: "0.1.14", revision: "rev-1" },
    );
    expect(revDiff.mismatch?.reason).toBe("build");

    // After manual browser reload (F5), loaded pack now matches deployed even though sessionStorage still holds old pack.
    const caughtUp = detectVersionMismatch(
      { game_patch: "0.4.1", facts_sha256: "sha-new", core_version: "0.1.14", revision: "rev-2" },
      { pack: "0.4.1", factsSha256: "sha-new", coreVersion: "0.1.14" },
      { game_patch: "0.4.0g", facts_sha256: "sha-old", core_version: "0.1.14", revision: "rev-1" },
    );
    expect(caughtUp.mismatch).toBeNull();
    expect(caughtUp.refreshedBaseline).toBe(true);
  });

  test("dismissal and session snapshot storage round-trip cleanly", () => {
    const storage = memoryStorage();
    const v1: DeployedVersionInfo = { game_patch: "0.4.0g", facts_sha256: "sha-1", revision: "r1" };
    const v2: DeployedVersionInfo = { game_patch: "0.4.1", facts_sha256: "sha-2", revision: "r2" };

    expect(readSessionVersionSnapshot(storage)).toBeNull();
    writeSessionVersionSnapshot(v1, storage);
    expect(readSessionVersionSnapshot(storage)).toEqual(v1);

    const fp2 = versionFingerprint(v2);
    expect(isDismissedFingerprint(fp2, storage)).toBe(false);
    dismissFingerprint(fp2, storage);
    expect(isDismissedFingerprint(fp2, storage)).toBe(true);
    // A newer version fingerprint is not dismissed.
    expect(isDismissedFingerprint(versionFingerprint({ ...v2, revision: "r3" }), storage)).toBe(false);

    clearSessionVersionSnapshot(storage);
    expect(readSessionVersionSnapshot(storage)).toBeNull();
    expect(isDismissedFingerprint(fp2, storage)).toBe(false);
  });

  test("fetchDeployedVersion silently returns null on 404, HTML response, or network error", async () => {
    const notFound = await fetchDeployedVersion(async () => new Response("Not found", { status: 404 }));
    expect(notFound).toBeNull();

    const htmlFallback = await fetchDeployedVersion(
      async () =>
        new Response("<!doctype html><html></html>", {
          status: 200,
          headers: { "content-type": "text/html" },
        }),
    );
    expect(htmlFallback).toBeNull();

    const netErr = await fetchDeployedVersion(async () => {
      throw new Error("offline");
    });
    expect(netErr).toBeNull();

    const ok = await fetchDeployedVersion(
      async () =>
        new Response(JSON.stringify({ game_patch: "0.4.0g", facts_sha256: "abc", core_version: "0.1.14" }), {
          status: 200,
          headers: { "content-type": "application/json" },
        }),
    );
    expect(ok).toEqual({ game_patch: "0.4.0g", facts_sha256: "abc", core_version: "0.1.14" });
  });
});
