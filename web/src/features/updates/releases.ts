import { LOCALES, type Locale } from "../../i18n/types";

export interface Release {
  version: string;
  date: string;
  highlights: Partial<Record<Locale, string[]>>;
}

const headings = { en: "Highlights", "zh-CN": "更新要点", "zh-TW": "更新重點" } as const;

export function readReleases(changelog: string): Release[] {
  const releases: Release[] = [];
  for (const section of changelog.split(/^## /m)) {
    const header = /^\[(\d+\.\d+\.\d+(?:-[\w.-]+)?)\] - (\d{4}-\d{2}-\d{2})\r?\n/.exec(section);
    if (!header) continue;
    const [, version, date] = header;
    const highlights: Release["highlights"] = {};
    for (const block of section.split(/^### /m).slice(1)) {
      const [title, ...lines] = block.split(/\r?\n/);
      const locale = LOCALES.find((key) => headings[key] === title);
      if (!locale) continue;
      const items = lines.filter((line) => line.startsWith("- ")).map((line) => line.slice(2).trim());
      if (items.length) highlights[locale] = items;
    }
    if (highlights.en) releases.push({ version, date, highlights });
  }
  return releases;
}
