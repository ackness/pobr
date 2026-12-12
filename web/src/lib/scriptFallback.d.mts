import type { Lang } from './i18n';
import type { ClassNames } from '../api/types';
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

export function ensureChineseScript(lang: Lang): Promise<void>;
export function subscribeChineseScript(listener: () => void): () => void;
export function chineseScriptVersion(): number;
export function chineseScript(text: string, lang: Lang): string;
export function scopedClassName(names: ClassNames, english: string, group: 'classes' | 'ascendancies',
  locale: 'zh-CN' | 'zh-TW'): string | undefined;
export function applyLocalizedText(item: WasmLocalizedText, lang: Lang): DisplayText;
export function applyLocalizedTexts(items: readonly WasmLocalizedText[], lang: Lang): DisplayText[];
export function needsScriptConversion(items: readonly WasmLocalizedText[]): boolean;
export function applyLocalizedTextsAsync(items: readonly WasmLocalizedText[], lang: Lang): Promise<DisplayText[]>;
export function encodeNameRequests(requests: readonly GameNameRequest[]): string;
