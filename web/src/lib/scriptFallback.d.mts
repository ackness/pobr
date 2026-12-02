import type { Lang } from './i18n';
import type { GameNameRequest } from './nativeDisplayNames';
import type { DisplayText, TextOrigin } from './nativeDisplayTexts';

export interface WasmMentionReplacement {
  target: string;
  target_script_convert?: boolean;
  aliases: string[];
}

export interface WasmLocalizedText {
  text: string;
  origin: TextOrigin | null;
  script_convert?: boolean;
  mentions?: WasmMentionReplacement[];
}

export function chineseScript(text: string, lang: Lang): string;
export function applyLocalizedText(item: WasmLocalizedText, lang: Lang): DisplayText;
export function applyLocalizedTexts(items: readonly WasmLocalizedText[], lang: Lang): DisplayText[];
export function encodeNameRequests(requests: readonly GameNameRequest[]): string;
