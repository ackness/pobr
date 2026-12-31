import { ArrowLeftIcon, ArrowUpRightIcon } from "lucide-react";
import { useCallback, useEffect } from "react";
import { BrandMark } from "../../components/shared/BrandMark";
import { LocaleSwitcher } from "../../components/shared/LocaleSwitcher";
import { Button } from "../../components/ui/Button";
import { useManualAnalysis } from "../../engine/useAnalysis";
import { sharedMessage, useLocaleState } from "../../i18n/shared";
import type { Locale } from "../../i18n/types";

interface Release {
  version: string;
  date: string;
  file: string;
  anchor: string;
  highlights: Partial<Record<Locale, string[]>>;
}

interface Archive {
  series: string;
  url: string;
}

export interface ReleaseIndex {
  recent: Release[];
  older: Archive[];
}

const repo = "https://github.com/ackness/pobr/blob/master";

function ReleaseList({ entries, locale }: { entries: Release[]; locale: Locale }) {
  const dates = new Intl.DateTimeFormat(locale, { dateStyle: "long", timeZone: "UTC" });
  return entries.map(({ version, date, file, anchor, highlights }) => {
    const tag = `v${version}`;
    const language = highlights[locale] ? locale : "en";
    return (
      <article key={tag} id={tag} className="grid gap-3 border-b border-border py-6 sm:grid-cols-[10rem_1fr] sm:gap-6">
        <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1 sm:flex-col">
          <h2 className="font-mono text-base font-semibold">
            <a
              className="inline-flex items-center gap-1 text-primary hover:underline"
              href={`${repo}/${file}#${anchor}`}
              aria-label={sharedMessage(locale, "updates.notes", { version: tag })}
            >
              {tag} <ArrowUpRightIcon className="size-3.5" aria-hidden="true" />
            </a>
          </h2>
          <time dateTime={date} className="text-sm text-muted">{dates.format(new Date(date))}</time>
        </div>
        <ul lang={language} className="list-disc space-y-2 ps-4 leading-relaxed wrap-anywhere marker:text-muted">
          {highlights[language]?.map((line) => <li key={line}>{line}</li>)}
        </ul>
      </article>
    );
  });
}

function validRelease({ version, date, file, anchor, highlights }: Release, series: string) {
  if (!version.startsWith(series + ".") || !Number.isFinite(Date.parse(date))) return false;
  if (file !== "CHANGELOG.md" && file !== `changelog/${series}.md`) return false;
  if (!anchor || !highlights.en) return false;
  return Object.values(highlights).every((lines) =>
    Array.isArray(lines) && lines.length > 0 && lines.every((line) => typeof line === "string")
  );
}

function OlderSeries({ series, url, locale }: Archive & { locale: Locale }) {
  const load = useCallback(async (signal: AbortSignal) => {
    const response = await fetch(url, { signal });
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    const entries: Release[] = await response.json();
    if (!Array.isArray(entries) || !entries.length || !entries.every((entry) => validRelease(entry, series))) {
      throw new Error("Invalid release archive");
    }
    return entries;
  }, [series, url]);
  const { data, run, pending, error } = useManualAnalysis(load);

  return (
    <details className="border-b border-border" onToggle={(event) => {
      if (event.currentTarget.open && !data && !pending) void run();
    }}>
      <summary className="cursor-pointer py-3 font-mono text-sm text-fg-subtle hover:text-primary">
        v{series}.x
      </summary>
      {pending && <p role="status" className="pb-3 text-sm text-muted">{sharedMessage(locale, "updates.loading")}</p>}
      {error && <Button size="sm" className="mb-3" onClick={() => void run()}>{sharedMessage(locale, "updates.retry")}</Button>}
      {data && <ReleaseList entries={data} locale={locale} />}
    </details>
  );
}

export function UpdatesPage({ releases }: { releases: ReleaseIndex }) {
  const [locale, setLocale] = useLocaleState();
  const title = sharedMessage(locale, "updates.title");
  useEffect(() => {
    document.title = `${title} · PoBR`;
  }, [title]);

  return (
    <div className="mx-auto max-w-4xl px-5 sm:px-8">
      <header className="flex items-center justify-between gap-3 border-b border-border py-4">
        <a href="/" className="inline-flex items-center gap-2 text-sm text-fg-subtle hover:text-primary">
          <BrandMark className="size-6" />
          <span className="hidden font-semibold text-fg sm:inline">PoBR</span>
          <ArrowLeftIcon className="size-4 sm:ms-3" aria-hidden="true" />
          {sharedMessage(locale, "updates.back")}
        </a>
        <LocaleSwitcher locale={locale} setLocale={setLocale} />
      </header>
      <main className="pb-12">
        <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-2 border-b border-border-strong pt-8 pb-5">
          <h1 className="text-2xl font-semibold">{title}</h1>
          <a href={`${repo}/CHANGELOG.md`} className="inline-flex items-center gap-1 text-sm text-fg-subtle hover:text-primary">
            {sharedMessage(locale, "updates.changelog")} <ArrowUpRightIcon className="size-4" aria-hidden="true" />
          </a>
        </div>
        <ReleaseList entries={releases.recent} locale={locale} />
        {releases.older.length > 0 && (
          <section className="pt-6">
            <h2 className="mb-2 text-lg font-semibold">{sharedMessage(locale, "updates.earlier")}</h2>
            {releases.older.map((archive) => <OlderSeries key={archive.series} {...archive} locale={locale} />)}
          </section>
        )}
      </main>
    </div>
  );
}
