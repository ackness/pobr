import { Switch } from "../../components/ui/Switch";
import { useBuild } from "../../engine/BuildProvider";
import { choiceRewards, fixedRewards, logbookBoons, readReward } from "../../engine/questRewards";
import { useI18n } from "../../i18n";

export function QuestRewards() {
  const { build, changeReward } = useBuild();
  const { t } = useI18n();
  const toggles = (ids: (typeof fixedRewards[number][0] | typeof logbookBoons[number])[]) => (
    <div className="grid gap-x-5 sm:grid-cols-2 xl:grid-cols-3">
      {ids.map((id) => (
        <label key={id} className="flex items-center justify-between gap-2 border-b border-border/60 py-2 text-xs cursor-pointer">
          <span>
            <span className="block font-medium text-fg">{t(`quest.${id}`)}</span>
            <span className="text-muted">{t(`reward.${id}`)}</span>
          </span>
          <Switch
            aria-label={t(`quest.${id}`)}
            checked={readReward(build, id) !== undefined}
            onCheckedChange={(on) => changeReward(id, on ? id : undefined)}
          />
        </label>
      ))}
    </div>
  );

  return (
    <div className="rounded-app border border-border bg-surface p-4 space-y-5">
      <section>
        <h2 className="text-sm font-semibold">{t("scenario.fixedRewards")}</h2>
        {toggles(fixedRewards.map(([id]) => id))}
      </section>
      <section>
        <h2 className="text-sm font-semibold mb-3">{t("scenario.choiceRewards")}</h2>
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          {choiceRewards.map(([id, , options]) => {
            const selected = readReward(build, id);
            const unknown = selected !== undefined && !options.some((v) => v === selected);
            return (
              <label key={id} className="flex flex-col gap-1 min-w-0 text-xs">
                <span className="font-medium">{t(`quest.${id}`)}</span>
                <select
                  className="w-full h-[var(--control-h)] rounded-app-sm border border-border-strong bg-surface-raised px-2 text-fg"
                  value={selected ?? ""}
                  onChange={(e) => changeReward(id, Number(e.target.value) || undefined)}
                >
                  <option value="">{t("scenario.noReward")}</option>
                  {unknown ? <option value={selected} disabled>{t("scenario.unknownReward")} #{selected}</option> : null}
                  {options.map((v) => <option key={v} value={v}>{t(`reward.${v}`)}</option>)}
                </select>
                {selected === 28333 ? <span className="text-muted">{t("scenario.rakiata")}</span> : null}
              </label>
            );
          })}
        </div>
      </section>
      <section>
        <h2 className="text-sm font-semibold">{t("scenario.logbookBoons")}</h2>
        {toggles([...logbookBoons])}
      </section>
    </div>
  );
}
