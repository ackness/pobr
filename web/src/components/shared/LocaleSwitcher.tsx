import { useI18n } from "../../i18n";
import { LOCALES, type Locale } from "../../i18n/types";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "../ui/SegmentedControl";

const LOCALE_SHORT: Record<Locale, string> = { en: "EN", "zh-CN": "简", "zh-TW": "繁" };

export function LocaleSwitcher() {
  const { locale, setLocale, t } = useI18n();
  return (
    <SegmentedControl
      aria-label={t("topbar.localeLabel")}
      data-size="sm"
      value={locale}
      onValueChange={(value) => value && setLocale(value as Locale)}
    >
      <SegmentedControlIndicator />
      {LOCALES.map((loc) => (
        <SegmentedControlItem key={loc} value={loc} lang={loc}>
          {LOCALE_SHORT[loc]}
        </SegmentedControlItem>
      ))}
    </SegmentedControl>
  );
}
