import type { Lang } from './i18n';
import type { DisplayText, TextOrigin } from './nativeDisplayTexts';

export type LegacyGameLocale = 'zh-CN' | 'zh-TW' | undefined;

export function isContinuation(source: string, translated: string | undefined): boolean;
export function lineText(source: string, translated: string | undefined): string;
export function mergeModifierContinuations(lines: readonly string[]): string[];
export function itemBaseRequest(name: string, raw: string): { kind: 'base'; name: string; id?: string };
export function cleanLine(line: string): string;
export function localizeStructLineForLocale(line: string, locale: LegacyGameLocale): string | null;
export function linesToTranslateForLocale(lines: readonly string[], locale: LegacyGameLocale): string[];
export function localizedLinesDetailedForLocale(
  lines: readonly string[],
  lang: Lang,
  locale: LegacyGameLocale,
  translated: readonly ({ text: string; origin?: TextOrigin | null } | undefined)[],
): DisplayText[];
export function localizedLinesForLocale(
  lines: string[],
  lang: Lang,
  locale: LegacyGameLocale,
  translated: readonly (string | undefined)[],
): string[];
