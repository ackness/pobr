import { BuildLinkError, buildCodeTarget, isBuildCode } from '../../public/build-import.mjs';
import { t, type Lang, type UiKey } from '../lib/i18n';
import type { PobrBackend } from './backend';
import { formatApiError, parseApiError } from './error';

const UNSUPPORTED_TREE = 'build.unsupportedTreeVersion';

/** Client-side cap on locally imported build/backup files (matches Worker import limit). */
export const MAX_IMPORT_FILE_BYTES = 4 * 1024 * 1024;

/** Keep unknown planner diagnostics intact, including their original file names. */
export function plannerExportWarning(message: string, lang: Lang): string {
  const variant = /^(.+): passive (\d+) variant (\d+) was omitted because planner \.build cannot encode it\.$/u.exec(message);
  if (!variant) return message;
  const [, name, node, effect] = variant;
  return t(lang, 'plannerFile.variantOmitted', { name, node, effect });
}

export function isUnsupportedTreeVersion(version: string | null | undefined, current: string | null | undefined): boolean {
  const label = version?.trim();
  return Boolean(label && label !== 'Default' && current && label !== current);
}

export function requireCurrentTree(version: string | null | undefined, current: string | null | undefined) {
  if (isUnsupportedTreeVersion(version, current)) throw new Error(UNSUPPORTED_TREE);
}

export function formatBuildImportError(error: unknown): string {
  return parseApiError(error).code === 'unknown_tree_version' ? UNSUPPORTED_TREE : formatApiError(error);
}

/** Recover metadata for a saved session, even if its optional source was unreadable. */
export async function decodeSavedBuild(backend: PobrBackend, code: string) {
  let decoded;
  try {
    decoded = await backend.decodeBuild(code);
  } catch (error) {
    if (formatBuildImportError(error) === UNSUPPORTED_TREE) throw new Error(UNSUPPORTED_TREE);
    return null;
  }
  requireCurrentTree(decoded?.tree.tree_version, backend.dataInfo?.tree_version);
  return decoded;
}

const LINK_ERRORS = {
  invalid_url: 'build.linkInvalid', unsupported_host: 'build.linkHost', ninja_profile: 'build.linkNinjaProfile',
  too_large: 'build.linkTooLarge', invalid_response: 'build.linkInvalidResponse', timeout: 'build.linkTimeout',
  not_found: 'build.linkNotFound', unavailable: 'build.linkUnavailable', upstream: 'build.linkUpstream', network: 'build.linkNetwork',
  wegame_unavailable: 'build.wegameUnavailable',
} satisfies Record<string, UiKey>;

/** Import errors keep stable keys until rendered in the selected UI language. */
export function buildImportErrorMessage(message: string, lang: Lang): string {
  return message === 'build.invalidLevel' || message === UNSUPPORTED_TREE || message === 'build.importChanged'
    || message === 'build.fileTooLarge'
    || Object.values(LINK_ERRORS).includes(message as typeof LINK_ERRORS[keyof typeof LINK_ERRORS])
    ? t(lang, message as UiKey) : message;
}

/** Resolve a public share before the pure WASM decoder runs. */
export async function resolveBuildInput(input: string): Promise<string> {
  const text = input.trim();
  if (!/^https?:\/\//i.test(text)) return text;
  let url: URL;
  try { url = new URL(text); } catch { throw new Error(LINK_ERRORS.invalid_url); }
  if (url.hostname !== 'www.wegame.com.cn') {
    try { buildCodeTarget(text); } catch (error) {
      throw new Error(error instanceof BuildLinkError ? LINK_ERRORS[error.code] : LINK_ERRORS.invalid_url);
    }
    const signal = AbortSignal.timeout(20000);
    let response: Response;
    let data: { code?: unknown; error_code?: string } | null;
    try {
      response = await fetch('/api/import/build-code', {
        method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ url: text }), signal,
      });
      data = await response.json().catch(() => null);
      if (signal.aborted) throw new Error(LINK_ERRORS.timeout);
    } catch {
      throw new Error(signal.aborted ? LINK_ERRORS.timeout : LINK_ERRORS.network);
    }
    if (!response.ok) {
      const fallback = response.status === 504 ? LINK_ERRORS.timeout : LINK_ERRORS.upstream;
      throw new Error(data?.error_code && Object.hasOwn(LINK_ERRORS, data.error_code)
        ? LINK_ERRORS[data.error_code as keyof typeof LINK_ERRORS] : fallback);
    }
    if (!isBuildCode(data?.code)) throw new Error(LINK_ERRORS.invalid_response);
    return data.code;
  }
  const signal = AbortSignal.timeout(20000);
  let response: Response;
  let data: { format?: unknown; error?: unknown; error_code?: unknown } | null;
  try {
    response = await fetch('/api/import/wegame', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ url: text }),
      signal,
    });
    data = await response.json().catch(() => null);
    if (signal.aborted) throw new Error(LINK_ERRORS.timeout);
  } catch {
    throw new Error(signal.aborted ? LINK_ERRORS.timeout : LINK_ERRORS.network);
  }
  if (!response.ok || data?.format !== 'wegame') {
    // A stable code is localized here; free text only comes from workers that predate the codes.
    // Non-JSON 5xx bodies come from proxy/gateway failures rather than a missing Pages worker.
    if (typeof data?.error_code === 'string' && Object.hasOwn(LINK_ERRORS, data.error_code)) {
      throw new Error(LINK_ERRORS[data.error_code as keyof typeof LINK_ERRORS]);
    }
    if (typeof data?.error === 'string' && data.error) throw new Error(data.error);
    if (response.status === 504) throw new Error(LINK_ERRORS.timeout);
    if (response.status >= 500 || response.status === 424) throw new Error(LINK_ERRORS.upstream);
    throw new Error(LINK_ERRORS.wegame_unavailable);
  }
  return JSON.stringify(data);
}

/** Classify ownership before validation; a rejected PoBR save must never reach
 * another format's permissive decoder. Presence, not validity, identifies it.
 */
export function buildFileKind(input: string): 'workspace' | 'session' | 'external' {
  let parsed: unknown;
  try { parsed = JSON.parse(input); } catch { return 'external'; }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return 'external';
  if (Object.hasOwn(parsed, 'workspace')) return 'workspace';
  if (Object.hasOwn(parsed, 'state') || 'format' in parsed && parsed.format === 'pobr-build') return 'session';
  // Older session envelopes have no format marker. A damaged envelope may
  // have lost its state, but its version/notes pair still belongs to PoBR.
  if (Object.hasOwn(parsed, 'version') && Object.hasOwn(parsed, 'notes')) return 'session';
  return 'external';
}
