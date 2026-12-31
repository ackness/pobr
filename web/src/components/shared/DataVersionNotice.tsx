import { useEffect, useMemo, useRef, useState } from "react";
import { Button } from "@ui-sdk/react/button";
import { RefreshCwIcon, XIcon } from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { useI18n } from "../../i18n";

export const DISMISSED_VERSION_KEY = "pobr.dismissedVersion.v1";
const RECHECK_MIN_INTERVAL_MS = 60_000;

/** Exact JSON schema emitted by `web/scripts/finalize.mjs` into `/version.json`. */
export interface DeployedVersionInfo {
  game_patch?: string;
  facts_sha256?: string;
  realm?: string;
  schema_version?: number;
  revision?: string;
  core_version?: string;
}

export interface LoadedRuntimeVersion {
  pack?: string;
  factsSha256?: string;
  coreVersion?: string;
}

export interface VersionMismatch {
  reason: "pack" | "build";
  fingerprint: string;
  currentPack?: string;
  nextPack?: string;
  currentCore?: string;
  nextCore?: string;
}

function nonEmptyString(value: unknown): string | undefined {
  if (typeof value !== "string") return undefined;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : undefined;
}

export function parseVersionInfo(raw: unknown): DeployedVersionInfo | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const obj = raw as Record<string, unknown>;
  const game_patch = nonEmptyString(obj.game_patch);
  const facts_sha256 = nonEmptyString(obj.facts_sha256);
  const realm = nonEmptyString(obj.realm);
  const revision = nonEmptyString(obj.revision);
  const core_version = nonEmptyString(obj.core_version);
  const schema_version =
    typeof obj.schema_version === "number" && Number.isInteger(obj.schema_version)
      ? obj.schema_version
      : undefined;

  if (!game_patch && !facts_sha256 && !revision && !core_version) return null;
  return {
    ...(game_patch ? { game_patch } : {}),
    ...(facts_sha256 ? { facts_sha256 } : {}),
    ...(realm ? { realm } : {}),
    ...(schema_version !== undefined ? { schema_version } : {}),
    ...(revision ? { revision } : {}),
    ...(core_version ? { core_version } : {}),
  };
}

export function versionFingerprint(info: DeployedVersionInfo): string {
  const rev = info.revision && info.revision !== "local" ? info.revision : "";
  return [
    info.facts_sha256 ?? "",
    info.game_patch ?? "",
    info.core_version ?? "",
    rev,
  ].join("|");
}

function defaultStorage(): Storage | null {
  try {
    return typeof window === "undefined" ? null : window.sessionStorage;
  } catch {
    return null;
  }
}

export function isDismissedFingerprint(
  fingerprint: string,
  storage: Storage | null = defaultStorage(),
): boolean {
  if (!storage || !fingerprint) return false;
  try {
    return storage.getItem(DISMISSED_VERSION_KEY) === fingerprint;
  } catch {
    return false;
  }
}

export function dismissFingerprint(
  fingerprint: string,
  storage: Storage | null = defaultStorage(),
): void {
  if (!storage || !fingerprint) return;
  try {
    storage.setItem(DISMISSED_VERSION_KEY, fingerprint);
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

export function clearDismissedVersion(
  storage: Storage | null = defaultStorage(),
): void {
  if (!storage) return;
  try {
    storage.removeItem(DISMISSED_VERSION_KEY);
  } catch {
    // Ignore storage restrictions.
  }
}

/**
 * Compares the freshly fetched `/version.json` against the loaded runtime pack/core
 * and an optional in-memory baseline fetched when this page loaded.
 * Keeping the revision baseline strictly in memory prevents false positives after F5.
 */
export function detectVersionMismatch(
  deployed: DeployedVersionInfo,
  loaded: LoadedRuntimeVersion,
  inMemoryBaseline?: DeployedVersionInfo | null,
): VersionMismatch | null {
  const fingerprint = versionFingerprint(deployed);
  const loadedPack =
    loaded.pack && loaded.pack !== "unknown" ? loaded.pack.trim() : undefined;
  const loadedSha = nonEmptyString(loaded.factsSha256);
  const loadedCore = nonEmptyString(loaded.coreVersion);

  if (loadedSha && deployed.facts_sha256 && loadedSha !== deployed.facts_sha256) {
    return {
      reason: "pack",
      fingerprint,
      currentPack: loadedPack,
      nextPack: deployed.game_patch,
    };
  }

  if (loadedPack && deployed.game_patch && loadedPack !== deployed.game_patch) {
    return {
      reason: "pack",
      fingerprint,
      currentPack: loadedPack,
      nextPack: deployed.game_patch,
    };
  }

  if (loadedCore && deployed.core_version && loadedCore !== deployed.core_version) {
    return {
      reason: "build",
      fingerprint,
      currentCore: loadedCore,
      nextCore: deployed.core_version,
    };
  }

  if (inMemoryBaseline && versionFingerprint(inMemoryBaseline) !== fingerprint) {
    const packChanged =
      (deployed.facts_sha256 &&
        inMemoryBaseline.facts_sha256 &&
        deployed.facts_sha256 !== inMemoryBaseline.facts_sha256) ||
      (deployed.game_patch &&
        inMemoryBaseline.game_patch &&
        deployed.game_patch !== inMemoryBaseline.game_patch);
    return {
      reason: packChanged ? "pack" : "build",
      fingerprint,
      currentPack: inMemoryBaseline.game_patch ?? loadedPack,
      nextPack: deployed.game_patch,
      currentCore: inMemoryBaseline.core_version ?? loadedCore,
      nextCore: deployed.core_version,
    };
  }

  return null;
}

export async function fetchDeployedVersion(
  fetchImpl: typeof fetch = globalThis.fetch,
  signal?: AbortSignal,
): Promise<DeployedVersionInfo | null> {
  if (typeof fetchImpl !== "function") return null;
  try {
    const res = await fetchImpl("/version.json", {
      cache: "no-store",
      headers: { Accept: "application/json" },
      signal,
    });
    if (!res.ok) return null;
    const contentType = res.headers?.get?.("content-type") ?? "";
    if (contentType && !contentType.includes("json") && !contentType.includes("text/plain")) {
      return null;
    }
    const raw: unknown = await res.json();
    return parseVersionInfo(raw);
  } catch {
    return null;
  }
}

export function DataVersionNotice({
  enabled = !import.meta.env?.DEV,
  recheckIntervalMs = RECHECK_MIN_INTERVAL_MS,
}: {
  enabled?: boolean;
  recheckIntervalMs?: number;
} = {}) {
  const { t } = useI18n();
  const { healthState, engineMode, catalog } = useBuild();
  const [deployed, setDeployed] = useState<DeployedVersionInfo | null>(null);
  const [dismissedFp, setDismissedFp] = useState<string>("");
  const initialDeployedRef = useRef<DeployedVersionInfo | null>(null);
  const lastFetchedAtRef = useRef<number>(0);

  const loadedPack = healthState.status === "online" ? healthState.info.pack : undefined;
  const loadedCore =
    healthState.status === "online" && engineMode === "wasm"
      ? healthState.info.core_version
      : undefined;
  const loadedSha = catalog?.raw?.meta?.facts_sha256;

  // Fetch `/version.json` independently of staggered runtime/catalog hydration so loading
  // either source never aborts the check, and re-check on tab visibility return.
  useEffect(() => {
    if (!enabled || typeof window === "undefined" || typeof globalThis.fetch !== "function") {
      return;
    }
    let activeController: AbortController | null = null;
    let unmounted = false;

    const checkNow = (force: boolean) => {
      const now = Date.now();
      if (!force && now - lastFetchedAtRef.current < recheckIntervalMs) return;
      lastFetchedAtRef.current = now;
      activeController?.abort();
      const controller = new AbortController();
      activeController = controller;
      void fetchDeployedVersion(globalThis.fetch.bind(globalThis), controller.signal).then((info) => {
        if (unmounted || controller.signal.aborted || !info) return;
        if (!initialDeployedRef.current) initialDeployedRef.current = info;
        setDeployed(info);
      });
    };

    checkNow(true);

    const onVisibilityChange = () => {
      if (typeof document !== "undefined" && document.visibilityState === "visible") {
        checkNow(false);
      }
    };
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", onVisibilityChange);
    }

    return () => {
      unmounted = true;
      activeController?.abort();
      if (typeof document !== "undefined") {
        document.removeEventListener("visibilitychange", onVisibilityChange);
      }
    };
  }, [enabled, recheckIntervalMs]);

  const mismatch = useMemo(() => {
    if (!deployed) return null;
    const detected = detectVersionMismatch(
      deployed,
      { pack: loadedPack, factsSha256: loadedSha, coreVersion: loadedCore },
      initialDeployedRef.current,
    );
    if (!detected) return null;
    if (dismissedFp === detected.fingerprint || isDismissedFingerprint(detected.fingerprint)) {
      return null;
    }
    return detected;
  }, [deployed, loadedPack, loadedSha, loadedCore, dismissedFp]);

  if (!mismatch) return null;

  const label =
    mismatch.reason === "pack" && mismatch.nextPack
      ? t("version.packUpdate", { pack: mismatch.nextPack })
      : t("version.buildUpdate");
  const tooltip =
    mismatch.reason === "pack" && mismatch.nextPack
      ? t("version.tooltipPack", {
          next: mismatch.nextPack,
          current: mismatch.currentPack ?? "—",
        })
      : t("version.tooltipBuild");

  return (
    <div
      role="status"
      title={tooltip}
      className="inline-flex items-center gap-1 h-8 pl-2 pr-1 rounded-app-sm border border-primary/35 bg-accent/60 text-xs text-accent-fg shrink-0"
    >
      <RefreshCwIcon className="size-3 text-primary shrink-0" aria-hidden="true" />
      <span className="hidden md:inline font-medium whitespace-nowrap">{label}</span>
      <Button
        onClick={() => {
          clearDismissedVersion();
          window.location.reload();
        }}
        className="px-1.5 py-0.5 rounded-app-sm bg-primary/15 hover:bg-primary/25 text-primary font-semibold cursor-pointer transition-colors"
      >
        {t("version.reload")}
      </Button>
      <Button
        onClick={() => {
          dismissFingerprint(mismatch.fingerprint);
          setDismissedFp(mismatch.fingerprint);
        }}
        aria-label={t("version.dismiss")}
        title={t("version.dismiss")}
        className="inline-flex items-center justify-center size-5 rounded-app-sm text-muted hover:text-fg hover:bg-surface-raised/80 cursor-pointer transition-colors"
      >
        <XIcon className="size-3" aria-hidden="true" />
      </Button>
    </div>
  );
}
