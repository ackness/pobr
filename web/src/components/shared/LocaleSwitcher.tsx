import { sharedMessage } from "../../i18n/shared";
import { LOCALES, type Locale } from "../../i18n/types";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "../ui/SegmentedControl";

const LOCALE_SHORT: Record<Locale, string> = { en: "EN", "zh-CN": "简", "zh-TW": "繁" };

export function LocaleSwitcher({ locale, setLocale }: { locale: Locale; setLocale: (locale: Locale) => void }) {
  return (
    <SegmentedControl
      aria-label={sharedMessage(locale, "topbar.localeLabel")}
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
