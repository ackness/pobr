import { parseApiItem } from "./wegameMeta";
import { createEntryId } from "./workspaceStore";
import type { ParsedItemMeta } from "./pobXmlMeta";

export interface Candidate {
  item: ParsedItemMeta;
  price?: { amount: number; currency: string };
}

export function parseTradeItems(input: string): Candidate[] {
  if (input.length > 1024 * 1024 || new TextEncoder().encode(input).length > 1024 * 1024)
    throw new RangeError();
  const data = JSON.parse(input);
  const rows = Array.isArray(data) ? data : (data?.result ?? data?.items ?? [data]);
  if (!Array.isArray(rows) || !rows.length || rows.length > 30) throw new RangeError();
  return rows.map((row) => {
    const source = row?.item ?? row;
    if (!source || typeof source !== "object") throw new TypeError();
    const item = parseApiItem(source, createEntryId("itm"));
    if (!item.baseName || item.modLines!.length > 100 || item.rawText.length > 16384)
      throw new TypeError();
    const price = row.listing?.price ?? row.price;
    return {
      item,
      price:
        Number.isFinite(price?.amount) && typeof price?.currency === "string"
          ? { amount: price.amount, currency: price.currency }
          : undefined,
    };
  });
}
