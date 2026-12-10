import type { GemCatalogEntry } from '../api/types';
import type { Lang, UiKey } from './i18n';

export const SYNTHETIC_SKILL_LABELS: {
  readonly ThornsPlayer: 'skill.synthetic.ThornsPlayer';
  readonly EnemyExplode: 'skill.synthetic.EnemyExplode';
};

export function isSyntheticSkill(id: string): id is keyof typeof SYNTHETIC_SKILL_LABELS;
export function prettySkillId(id: string): string;
export function normalizeGemName(name: string): string;

export type SkillUiText = (lang: Lang, key: UiKey, values?: Readonly<Record<string, string | number>>) => string;
export type GemLocalizeName = (
  lang: Lang,
  english: string,
  zhCN?: string | null,
  zhTW?: string | null,
) => string;

export function markUntranslatedWith(name: string, original: string, lang: Lang, uiText: SkillUiText): string;
export function gemDisplayNameWith(
  entry: GemCatalogEntry,
  lang: Lang,
  localizeName: GemLocalizeName,
  uiText: SkillUiText,
): string;
export function skillDisplayNameWith(
  id: string,
  lang: Lang,
  byId: ReadonlyMap<string, GemCatalogEntry>,
  localizeName: GemLocalizeName,
  uiText: SkillUiText,
  originalName?: string,
): string;
