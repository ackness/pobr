import { describe, expect, test } from "bun:test";
import { Window } from "happy-dom";
import { act, createElement as h } from "react";
import { createRoot } from "react-dom/client";
import { BuildProvider } from "../../engine/BuildProvider";
import type { EngineAdapter } from "../../engine/types";
import { I18nProvider } from "../../i18n";
import { memoryStorage } from "../../test/memoryStorage";
import {
  clearDismissedVersion,
  DataVersionNotice,
  detectVersionMismatch,
  dismissFingerprint,
  fetchDeployedVersion,
  isDismissedFingerprint,
  parseVersionInfo,
  versionFingerprint,
  type DeployedVersionInfo,
} from "./DataVersionNotice";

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
    const mismatch = detectVersionMismatch(
      deployed,
      { pack: "0.4.0g", factsSha256: "sha-a", coreVersion: "0.1.14" },
      deployed,
    );
    expect(mismatch).toBeNull();
  });

  test("detects game pack mismatch by facts_sha256 or game_patch", () => {
    const bySha = detectVersionMismatch(
      { game_patch: "0.4.0g", facts_sha256: "sha-new", core_version: "0.1.14" },
      { pack: "0.4.0g", factsSha256: "sha-old", coreVersion: "0.1.14" },
    );
    expect(bySha?.reason).toBe("pack");
    expect(bySha?.nextPack).toBe("0.4.0g");

    const byPatch = detectVersionMismatch(
      { game_patch: "0.4.1", facts_sha256: "sha-new" },
      { pack: "0.4.0g" },
    );
    expect(byPatch?.reason).toBe("pack");
    expect(byPatch?.currentPack).toBe("0.4.0g");
    expect(byPatch?.nextPack).toBe("0.4.1");
  });

  test("detects core_version and in-memory revision changes without sticky F5 false positives", () => {
    const coreDiff = detectVersionMismatch(
      { game_patch: "0.4.0g", facts_sha256: "sha-a", core_version: "0.1.15" },
      { pack: "0.4.0g", factsSha256: "sha-a", coreVersion: "0.1.14" },
    );
    expect(coreDiff?.reason).toBe("build");
    expect(coreDiff?.nextCore).toBe("0.1.15");

    // Live tab re-checks and observes a newer revision vs its in-memory initial fetch.
    const revDiff = detectVersionMismatch(
      { game_patch: "0.4.0g", facts_sha256: "sha-a", core_version: "0.1.14", revision: "rev-2" },
      { pack: "0.4.0g", factsSha256: "sha-a", coreVersion: "0.1.14" },
      { game_patch: "0.4.0g", facts_sha256: "sha-a", core_version: "0.1.14", revision: "rev-1" },
    );
    expect(revDiff?.reason).toBe("build");

    // After F5 on a revision-only deploy, fresh page load initializes baseline to rev-2: no mismatch.
    const afterF5 = detectVersionMismatch(
      { game_patch: "0.4.0g", facts_sha256: "sha-a", core_version: "0.1.14", revision: "rev-2" },
      { pack: "0.4.0g", factsSha256: "sha-a", coreVersion: "0.1.14" },
      { game_patch: "0.4.0g", facts_sha256: "sha-a", core_version: "0.1.14", revision: "rev-2" },
    );
    expect(afterF5).toBeNull();
  });

  test("dismissal storage round-trips cleanly and clears on reload", () => {
    const storage = memoryStorage();
    const v2: DeployedVersionInfo = { game_patch: "0.4.1", facts_sha256: "sha-2", revision: "r2" };
    const fp2 = versionFingerprint(v2);

    expect(isDismissedFingerprint(fp2, storage)).toBe(false);
    dismissFingerprint(fp2, storage);
    expect(isDismissedFingerprint(fp2, storage)).toBe(true);
    expect(isDismissedFingerprint(versionFingerprint({ ...v2, revision: "r3" }), storage)).toBe(false);

    clearDismissedVersion(storage);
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

  test("does not self-abort /version.json when health and catalog resolve staggered, and avoids sticky F5 banner", async () => {
    const dom = new Window();
    const versionDeferred = Promise.withResolvers<Response>();
    const catalogDeferred = Promise.withResolvers<Response>();
    const healthDeferred = Promise.withResolvers<{ status: string; pack?: string; core_version?: string }>();
    let versionFetches = 0;
    let versionAborted = false;

    const fetchMock = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (url === "/version.json") {
        versionFetches += 1;
        init?.signal?.addEventListener("abort", () => {
          versionAborted = true;
        });
        return versionDeferred.promise;
      }
      if (url === "/data/ui-catalog.json") {
        return catalogDeferred.promise;
      }
      return new Response(null, { status: 404 });
    }) as typeof fetch;

    const globals: Record<string, unknown> = {
      window: dom,
      document: dom.document,
      Node: dom.Node,
      Element: dom.Element,
      MutationObserver: dom.MutationObserver,
      Event: dom.Event,
      ...Object.fromEntries(
        Object.keys(dom)
          .filter((key) => /^HTML\w*Element$/.test(key))
          .map((key) => [key, Reflect.get(dom, key)]),
      ),
      IS_REACT_ACT_ENVIRONMENT: true,
      fetch: fetchMock,
    };
    const saved = Object.getOwnPropertyDescriptors(globalThis);
    Object.assign(globalThis, globals);

    const container = dom.document.createElement("div");
    dom.document.body.appendChild(container);
    const root = createRoot(container);
    const adapter = {
      health: () => healthDeferred.promise,
    } as unknown as EngineAdapter;

    try {
      await act(async () => {
        root.render(
          h(
            I18nProvider,
            null,
            h(BuildProvider, {
              adapterOverride: adapter,
              children: h(DataVersionNotice, { enabled: true }),
            }),
          ),
        );
      });

      // Resolve health first, then catalog — `/version.json` must NOT be aborted by either update.
      await act(async () => {
        healthDeferred.resolve({ status: "ok", pack: "0.4.0g", core_version: "0.1.14" });
      });
      await act(async () => {
        catalogDeferred.resolve(
          Response.json({
            meta: { schema_version: 2, game_patch: "0.4.0g", realm: "international", facts_sha256: "sha-old" },
            classes: [],
            bases: [],
            passives: [],
            minions: [],
            skills: [],
          }),
        );
      });
      expect(versionFetches).toBe(1);
      expect(versionAborted).toBe(false);

      // Now `/version.json` resolves with a newer facts_sha256 -> banner appears!
      await act(async () => {
        versionDeferred.resolve(
          Response.json({
            game_patch: "0.4.1",
            facts_sha256: "sha-new",
            core_version: "0.1.14",
            revision: "rev-2",
          }),
        );
      });

      const status = container.querySelector('[role="status"]');
      expect(status).not.toBeNull();
      expect(status?.textContent).toContain("0.4.1");
    } finally {
      await act(async () => root.unmount());
      container.remove();
      await dom.happyDOM.close();
      for (const key of Object.keys(globals)) {
        if (saved[key]) Object.defineProperty(globalThis, key, saved[key]);
        else Reflect.deleteProperty(globalThis, key);
      }
    }
  });
});
