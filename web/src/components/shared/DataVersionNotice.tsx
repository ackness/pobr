import { useEffect, useRef, useState } from "react";
import { Button } from "@ui-sdk/react/button";
import { RefreshCwIcon, XIcon } from "lucide-react";
import { useBuild } from "../../engine/BuildProvider";
import { useI18n } from "../../i18n";

export const SESSION_VERSION_KEY = "pobr.sessionVersion.v1";
export const DISMISSED_VERSION_KEY = "pobr.dismissedVersion.v1";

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

export function readSessionVersionSnapshot(
  storage: Storage | null = defaultStorage(),
): DeployedVersionInfo | null {
  if (!storage) return null;
  try {
    const raw = storage.getItem(SESSION_VERSION_KEY);
    if (!raw) return null;
    return parseVersionInfo(JSON.parse(raw));
  } catch {
    return null;
  }
}

export function writeSessionVersionSnapshot(
  info: DeployedVersionInfo,
  storage: Storage | null = defaultStorage(),
): void {
  if (!storage) return;
  try {
    storage.setItem(SESSION_VERSION_KEY, JSON.stringify(info));
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

export function clearSessionVersionSnapshot(
  storage: Storage | null = defaultStorage(),
): void {
  if (!storage) return;
  try {
    storage.removeItem(SESSION_VERSION_KEY);
    storage.removeItem(DISMISSED_VERSION_KEY);
  } catch {
    // Ignore storage restrictions.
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
    // Ignore storage restrictions.
  }
}

/**
 * Compares the freshly fetched `/version.json` against the loaded runtime pack/core
 * and an optional initial session snapshot.
 */
export function detectVersionMismatch(
  deployed: DeployedVersionInfo,
  loaded: LoadedRuntimeVersion,
  sessionBaseline?: DeployedVersionInfo | null,
): { mismatch: VersionMismatch | null; refreshedBaseline: boolean } {
  const fingerprint = versionFingerprint(deployed);
  const loadedPack =
    loaded.pack && loaded.pack !== "unknown" ? loaded.pack.trim() : undefined;
  const loadedSha = nonEmptyString(loaded.factsSha256);
  const loadedCore = nonEmptyString(loaded.coreVersion);

  if (loadedSha && deployed.facts_sha256 && loadedSha !== deployed.facts_sha256) {
    return {
      mismatch: {
        reason: "pack",
        fingerprint,
        currentPack: loadedPack,
        nextPack: deployed.game_patch,
      },
      refreshedBaseline: false,
    };
  }

  if (loadedPack && deployed.game_patch && loadedPack !== deployed.game_patch) {
    return {
      mismatch: {
        reason: "pack",
        fingerprint,
        currentPack: loadedPack,
        nextPack: deployed.game_patch,
      },
      refreshedBaseline: false,
    };
  }

  if (loadedCore && deployed.core_version && loadedCore !== deployed.core_version) {
    return {
      mismatch: {
        reason: "build",
        fingerprint,
        currentCore: loadedCore,
        nextCore: deployed.core_version,
      },
      refreshedBaseline: false,
    };
  }

  if (sessionBaseline) {
    const baselineFp = versionFingerprint(sessionBaseline);
    if (baselineFp !== fingerprint) {
      // If the runtime was already manually reloaded onto `deployed` (e.g. F5),
      // its loaded pack/core now matches `deployed` while `sessionBaseline` lags behind.
      const runtimeCaughtUp =
        Boolean(loadedSha && deployed.facts_sha256 === loadedSha && sessionBaseline.facts_sha256 && sessionBaseline.facts_sha256 !== loadedSha) ||
        Boolean(loadedPack && deployed.game_patch === loadedPack && sessionBaseline.game_patch && sessionBaseline.game_patch !== loadedPack) ||
        Boolean(loadedCore && deployed.core_version === loadedCore && sessionBaseline.core_version && sessionBaseline.core_version !== loadedCore);
      if (runtimeCaughtUp) {
        return { mismatch: null, refreshedBaseline: true };
      }
      const packChanged =
        (deployed.facts_sha256 && sessionBaseline.facts_sha256 && deployed.facts_sha256 !== sessionBaseline.facts_sha256) ||
        (deployed.game_patch && sessionBaseline.game_patch && deployed.game_patch !== sessionBaseline.game_patch);
      return {
        mismatch: {
          reason: packChanged ? "pack" : "build",
          fingerprint,
          currentPack: sessionBaseline.game_patch ?? loadedPack,
          nextPack: deployed.game_patch,
          currentCore: sessionBaseline.core_version ?? loadedCore,
          nextCore: deployed.core_version,
        },
        refreshedBaseline: false,
      };
    }
  }

  return { mismatch: null, refreshedBaseline: false };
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

export function DataVersionNotice() {
  const { t } = useI18n();
  const { healthState, engineMode, catalog } = useBuild();
  const [mismatch, setMismatch] = useState<VersionMismatch | null>(null);
  const checkedRef = useRef(false);

  const loadedPack = healthState.status === "online" ? healthState.info.pack : undefined;
  const loadedCore =
    healthState.status === "online" && engineMode === "wasm"
      ? healthState.info.core_version
      : undefined;
  const loadedSha = catalog?.raw?.meta?.facts_sha256;
  const ready = healthState.status === "online" || Boolean(loadedSha);

  useEffect(() => {
    if (import.meta.env?.DEV || typeof window === "undefined" || typeof window.fetch !== "function") {
      return;
    }
    if (!ready || checkedRef.current) return;
    checkedRef.current = true;

    const controller = new AbortController();
    void fetchDeployedVersion(window.fetch.bind(window), controller.signal).then((deployed) => {
      if (controller.signal.aborted || !deployed) return;
      const baseline = readSessionVersionSnapshot();
      const { mismatch: detected, refreshedBaseline } = detectVersionMismatch(
        deployed,
        { pack: loadedPack, factsSha256: loadedSha, coreVersion: loadedCore },
        baseline,
      );
      if (!detected) {
        if (!baseline || refreshedBaseline) writeSessionVersionSnapshot(deployed);
        return;
      }
      if (!isDismissedFingerprint(detected.fingerprint)) {
        setMismatch(detected);
      }
    });

    return () => controller.abort();
  }, [ready, loadedPack, loadedSha, loadedCore]);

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
          clearSessionVersionSnapshot();
          window.location.reload();
        }}
        className="px-1.5 py-0.5 rounded-app-sm bg-primary/15 hover:bg-primary/25 text-primary font-semibold cursor-pointer transition-colors"
      >
        {t("version.reload")}
      </Button>
      <Button
        onClick={() => {
          dismissFingerprint(mismatch.fingerprint);
          setMismatch(null);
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
