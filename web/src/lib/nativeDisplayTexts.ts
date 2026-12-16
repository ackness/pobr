/** Who wrote a shown text that is not official: the translation library's own supplement
 * (`agent` = drafted by a model and reviewed, `human` = written by a person). Official text has
 * no origin (`null`). */
export type { TextOrigin, DetailedLine as DisplayText } from '../api/types';

/** Which texts of a catalog are the library's own supplement. Absent, or a text it does not
 * list, means official. */
export interface NativeDisplayOrigins {
  /** Literal English text -> origin of its `entries` translation. */
  entries?: Record<string, unknown>;
  /** `Table.Field` -> id -> origin of that scope record's translation. */
  scopes?: Record<string, Record<string, unknown>>;
}

/** A display-only projection of the translation library's source-bound catalog.
 * The full provenance and unresolved-record reasons stay in the producer receipt. */
export interface NativeDisplayTexts {
  schema: 'pobr-native-display-texts/v1';
  game_patch: string;
  realm: 'international' | 'china';
  locale: 'zh-CN' | 'zh-TW';
  catalog_sha256: string;
  entries: Record<string, string | null>;
  scopes: Record<string, Record<string, [string | null, string | null]>>;
  origins?: NativeDisplayOrigins;
}
