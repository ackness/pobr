import { NativeSelect } from "../../components/ui/Field";
import { Switch } from "../../components/ui/Switch";
import { useBuild } from "../../engine/BuildProvider";
import { choiceRewards, fixedRewards, logbookBoons, readReward } from "../../engine/questRewards";
import { useI18n } from "../../i18n";

export function QuestRewards() {
  const { build, changeReward } = useBuild();
  const { t } = useI18n();
  const toggles = (ids: typeof fixedRewards | typeof logbookBoons) => (
    <div className="grid gap-x-6 sm:grid-cols-2 xl:grid-cols-3">
      {ids.map((id) => (
        <label key={id} className="flex items-center justify-between gap-3 min-h-[2.75rem] border-b border-border/60 py-2 text-xs cursor-pointer">
          <span className="flex-1 min-w-0 leading-snug">
            <span className="block font-medium text-fg">{t(`quest.${id}`)}</span>
            <span className="block text-muted">{t(`reward.${id}`)}</span>
          </span>
          <Switch
            aria-label={t(`quest.${id}`)}
            checked={readReward(build, id) !== undefined}
            onCheckedChange={(on) => changeReward(id, on ? id : undefined)}
            className="shrink-0"
          />
        </label>
      ))}
    </div>
  );

  return (
    <div className="surface-card p-[var(--space-panel)] space-y-5">
      <section>
        <h2 className="text-sm font-semibold">{t("scenario.fixedRewards")}</h2>
        {toggles(fixedRewards)}
      </section>
      <section>
        <h2 className="text-sm font-semibold mb-3">{t("scenario.choiceRewards")}</h2>
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          {choiceRewards.map(([id, options]) => {
            const selected = readReward(build, id);
            const unknown = selected !== undefined && !options.some((v) => v === selected);
            return (
              <label key={id} className="flex flex-col gap-1 min-w-0 text-xs">
                <span className="font-medium">{t(`quest.${id}`)}</span>
                <NativeSelect
                  value={selected ?? ""}
                  onValueChange={(value) => changeReward(id, Number(value) || undefined)}
                >
                  <option value="">{t("scenario.noReward")}</option>
                  {unknown ? <option value={selected} disabled>{t("scenario.unknownReward")} #{selected}</option> : null}
                  {options.map((v) => <option key={v} value={v}>{t(`reward.${v}`)}</option>)}
                </NativeSelect>
                {selected === 28333 ? <span className="text-muted">{t("scenario.rakiata")}</span> : null}
              </label>
            );
          })}
        </div>
      </section>
      <section>
        <h2 className="text-sm font-semibold">{t("scenario.logbookBoons")}</h2>
        {toggles(logbookBoons)}
      </section>
    </div>
  );
}
