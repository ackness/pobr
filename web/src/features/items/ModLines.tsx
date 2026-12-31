import { useState, type Dispatch, type SetStateAction } from "react";
import { PlusIcon, Trash2Icon } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { useI18n } from "../../i18n";

export function AffixStatus({ value, change, line }: {
  value: string;
  change: (value: string) => void;
  line?: number;
}) {
  const { t } = useI18n();
  const label = t("items.affixStatus");
  return (
    <NativeSelect
      aria-label={line ? `${label} ${line}` : label}
      value={value}
      onValueChange={change}
      className="w-20 shrink-0 bg-bg px-1.5! text-[0.6875rem] text-fg-subtle"
    >
      <option value="">{t("items.statusNormal")}</option>
      {(["crafted", "fractured", "desecrated"] as const).map((tag) => (
        <option key={tag} value={tag}>{t(`items.${tag}`)}</option>
      ))}
    </NativeSelect>
  );
}

export function ModLines({
  lines,
  update,
  implicit = false,
  original,
  toggleOriginal,
}: {
  lines: string[];
  update: Dispatch<SetStateAction<string[]>>;
  implicit?: boolean;
  original: boolean;
  toggleOriginal?: () => void;
}) {
  const { t, locale } = useI18n();
  const { translateMod } = useBuild();
  const [draft, setDraft] = useState("");
  const title = t(implicit ? "items.editImplicits" : "items.editExplicits");
  function add() {
    if (!draft.trim()) return;
    update([...lines, implicit ? `{custom}${draft.trim()}` : draft.trim()]);
    setDraft("");
  }
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center justify-between gap-2 text-xs font-semibold text-fg-subtle">
        {title}
        {toggleOriginal && (locale !== "en" || lines.some((l) => /[\u4e00-\u9fff]/.test(l))) && (
          <Button size="sm" variant="ghost" onClick={toggleOriginal}>
            {t(original ? "items.showTranslated" : "items.showOriginal")}
          </Button>
        )}
      </div>
      {lines.map((line, i) => {
        const prefix = /^(?:\{[^}]+\}\s*)+/.exec(line)?.[0] ?? "";
        const status =
          /^\{(crafted|fractured|desecrated)\}/i.exec(prefix)?.[1]?.toLowerCase() ?? "";
        const text = line.slice(prefix.length);
        const edit = (value: string) => update(lines.map((x, j) => (i === j ? value : x)));
        return (
          <div key={i} className="flex items-center gap-1.5">
            {!implicit && (
              <AffixStatus value={status} line={i+1} change={(tag) =>
                edit((tag ? `{${tag}}` : "") + line.replace(/^\{(crafted|fractured|desecrated)\}\s*/i, ""))
              } />
            )}
            <Input
              aria-label={`${title} ${i + 1}`}
              value={original ? text : translateMod(text)}
              onValueChange={(v) => edit(prefix + v)}
            />
            <Button
              size="sm"
              variant="outline"
              aria-label={`${t("skills.remove")} · ${title} ${i+1}`}
              onClick={() => update(lines.filter((_, j) => j !== i))}
            >
              <Trash2Icon className="size-3.5" />
            </Button>
          </div>
        );
      })}
      <div className="flex items-center gap-1.5">
        <Input
          value={draft}
          onValueChange={setDraft}
          placeholder={t("items.addModPlaceholder")}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.nativeEvent.isComposing) {
              e.preventDefault();
              add();
            }
          }}
        />
        <Button
          size="sm"
          aria-label={`${t("items.crafterAdd")} · ${title}`}
          disabled={!draft.trim()}
          onClick={add}
        >
          <PlusIcon className="size-3.5" />
        </Button>
      </div>
    </div>
  );
}
