import { ArrowLeftIcon, ArrowUpRightIcon } from "lucide-react";
import { useEffect } from "react";
import { BrandMark } from "../../components/shared/BrandMark";
import { LocaleSwitcher } from "../../components/shared/LocaleSwitcher";
import { useI18n } from "../../i18n";
import type { Release } from "./releases";

const changelog = "https://github.com/ackness/pobr/blob/master/CHANGELOG.md";

export function UpdatesPage({ releases }: { releases: Release[] }) {
  const { t, locale } = useI18n();
  const dates = new Intl.DateTimeFormat(locale, { dateStyle: "long", timeZone: "UTC" });
  useEffect(() => {
    document.title = `${t("updates.title")} · PoBR`;
  }, [t]);

  return (
    <div className="mx-auto max-w-4xl px-5 sm:px-8">
      <header className="flex items-center justify-between gap-3 border-b border-border py-4">
        <a href="/" className="inline-flex items-center gap-2 text-sm text-fg-subtle hover:text-primary">
          <BrandMark className="size-6" />
          <span className="hidden font-semibold text-fg sm:inline">PoBR</span>
          <ArrowLeftIcon className="size-4 sm:ms-3" aria-hidden="true" />
          {t("updates.back")}
        </a>
        <LocaleSwitcher />
      </header>
      <main className="pb-12">
        <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-2 border-b border-border-strong pt-8 pb-5">
          <h1 className="text-2xl font-semibold">{t("updates.title")}</h1>
          <a href={changelog} className="inline-flex items-center gap-1 text-sm text-fg-subtle hover:text-primary">
            {t("updates.changelog")} <ArrowUpRightIcon className="size-4" aria-hidden="true" />
          </a>
        </div>
        {releases.map(({ version, date, highlights }) => {
          const tag = `v${version}`;
          // GitHub strips brackets and dots in "## [version] - date" and replaces both spaces with dashes.
          const anchor = `${version.toLowerCase().replaceAll(".", "")}---${date}`;
          const language = highlights[locale] ? locale : "en";
          return (
            <article key={tag} id={tag} className="grid gap-3 border-b border-border py-6 sm:grid-cols-[10rem_1fr] sm:gap-6">
              <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1 sm:flex-col">
                <h2 className="font-mono text-base font-semibold">
                  <a
                    className="inline-flex items-center gap-1 text-primary hover:underline"
                    href={`${changelog}#${anchor}`}
                    aria-label={t("updates.notes", { version: tag })}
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
        })}
      </main>
    </div>
  );
}
