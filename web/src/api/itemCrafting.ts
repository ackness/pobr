import type { CraftBase, CraftCatalog } from './generated/catalog.js';

/** Web display names are added from locale data after reading the WASM catalog. */
export type CraftingMetadata = Omit<CraftCatalog, 'bases'> & {
  bases: (CraftBase & { display_names?: Partial<Record<'zh-CN' | 'zh-TW', string>> })[];
};
