import { Fragment, useMemo, useState } from "react";
import { NotebookPenIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Textarea } from "../../components/ui/Field";
import { PanelChoices, PanelHeader } from "../../components/ui/Panel";
import { useBuild } from "../../engine/BuildProvider";
import { localizeStageName } from "../../engine/catalog";
import { useI18n } from "../../i18n";
import { parseInlineTokens, parseMarkdownBlocks } from "./markdown";

type NotesMode = "write" | "preview";

function InlineMarkdown({ text }: { text: string }) {
  const tokens = useMemo(() => parseInlineTokens(text), [text]);
  return (
    <>
      {tokens.map((tok, i) => {
        if (tok.kind === "code") {
          return (
            <code
              key={i}
              className="rounded-app-sm bg-surface-raised px-1.5 py-0.5 font-mono text-[0.8125em] text-fg"
            >
              {tok.text}
            </code>
          );
        }
        if (tok.kind === "bold") {
          return (
            <strong key={i} className="font-semibold text-fg">
              {tok.text}
            </strong>
          );
        }
        if (tok.kind === "italic") {
          return (
            <em key={i} className="italic text-fg-subtle">
              {tok.text}
            </em>
          );
        }
        if (tok.kind === "link") {
          return (
            <a
              key={i}
              href={tok.href}
              target="_blank"
              rel="noopener noreferrer"
              className="text-primary underline decoration-primary/50 underline-offset-2 hover:decoration-primary break-all"
            >
              {tok.label}
            </a>
          );
        }
        return <Fragment key={i}>{tok.text}</Fragment>;
      })}
    </>
  );
}

export function NotesPanel() {
  const { t } = useI18n();
  const {
    activeBuildName,
    activeStageName,
    activeClass,
    activeAsc,
    build,
    notes,
    setNotes,
    localizeAscendancy,
    translateName,
  } = useBuild();

  const [mode, setMode] = useState<NotesMode>("write");
  const blocks = useMemo(() => parseMarkdownBlocks(notes), [notes]);

  const stageLabel = localizeStageName(activeStageName, (index) =>
    t("library.stageIndex", { index }),
  );
  const classLabel = activeAsc
    ? localizeAscendancy(activeAsc.id, activeAsc.name)
    : activeClass
      ? localizeAscendancy(activeClass.name, activeClass.name)
      : build.class_name ?? "";
  const subtitle = [classLabel, `Lv.${build.level}`, t("notes.desc")]
    .filter(Boolean)
    .join(" · ");

  const lineCount = notes ? notes.replace(/\r\n?/g, "\n").split("\n").length : 0;
  const charCount = notes.length;

  const modeOptions = [
    ["write", t("notes.write")],
    ["preview", t("notes.preview")],
  ] as const;

  return (
    <div className="flex flex-col gap-5 min-h-[calc(100dvh-10rem)]">
      <PanelHeader title={translateName(activeBuildName)} description={subtitle}>
        <div className="flex flex-wrap items-center gap-2">
          <Badge variant="outline">{stageLabel}</Badge>
          <div
            className="inline-flex items-center gap-1"
            role="group"
            aria-label={t("notes.modeLabel")}
          >
            <PanelChoices options={modeOptions} value={mode} onValueChange={setMode} />
          </div>
        </div>
      </PanelHeader>

      {mode === "write" ? (
        <section className="surface-card flex-1 flex flex-col p-[var(--space-panel)] gap-3 min-h-[26rem]">
          <Textarea
            aria-label={t("notes.title")}
            value={notes}
            onValueChange={setNotes}
            placeholder={t("notes.placeholder")}
            rows={16}
            className="flex-1 min-h-[22rem] font-mono text-xs sm:text-sm leading-relaxed resize-y"
          />
          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/70 pt-2.5 text-[0.6875rem] text-muted">
            <span className="truncate">{t("notes.markdownHint")}</span>
            <span className="tabular-nums font-mono shrink-0">
              {t("notes.stats", { lines: lineCount, chars: charCount })}
            </span>
          </div>
        </section>
      ) : blocks.length === 0 ? (
        <section className="surface-card flex-1 flex flex-col items-center justify-center text-center p-10 gap-3 min-h-[22rem]">
          <NotebookPenIcon className="size-7 text-muted" aria-hidden="true" />
          <div className="space-y-1 max-w-sm">
            <h2 className="text-sm font-semibold text-fg">{t("notes.emptyTitle")}</h2>
            <p className="text-xs text-muted leading-relaxed">{t("notes.emptyDesc")}</p>
          </div>
          <Button size="sm" variant="primary" onClick={() => setMode("write")}>
            {t("notes.startWriting")}
          </Button>
        </section>
      ) : (
        <article className="surface-card flex-1 p-5 sm:p-6 space-y-3.5 text-sm leading-relaxed text-fg-subtle min-h-[22rem] max-w-4xl">
          {blocks.map((block, index) => {
            if (block.kind === "hr") {
              return <hr key={index} className="border-border my-4" />;
            }
            if (block.kind === "heading") {
              if (block.level === 1) {
                return (
                  <h2
                    key={index}
                    className="text-lg font-semibold text-fg tracking-tight pt-1 border-b border-border/60 pb-1.5"
                  >
                    <InlineMarkdown text={block.text} />
                  </h2>
                );
              }
              if (block.level === 2) {
                return (
                  <h3 key={index} className="text-base font-semibold text-fg pt-1">
                    <InlineMarkdown text={block.text} />
                  </h3>
                );
              }
              return (
                <h4 key={index} className="text-sm font-semibold text-fg pt-0.5">
                  <InlineMarkdown text={block.text} />
                </h4>
              );
            }
            if (block.kind === "ul") {
              return (
                <ul key={index} className="list-disc pl-5 space-y-1">
                  {block.items.map((item, j) => (
                    <li key={j}>
                      <InlineMarkdown text={item} />
                    </li>
                  ))}
                </ul>
              );
            }
            if (block.kind === "ol") {
              return (
                <ol key={index} className="list-decimal pl-5 space-y-1">
                  {block.items.map((item, j) => (
                    <li key={j}>
                      <InlineMarkdown text={item} />
                    </li>
                  ))}
                </ol>
              );
            }
            return (
              <p key={index} className="whitespace-pre-wrap break-words">
                {block.lines.map((line, j) => (
                  <Fragment key={j}>
                    {j > 0 && <br />}
                    <InlineMarkdown text={line} />
                  </Fragment>
                ))}
              </p>
            );
          })}
        </article>
      )}
    </div>
  );
}
