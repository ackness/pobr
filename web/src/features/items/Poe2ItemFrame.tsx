import { ArtSprite } from "../../components/shared/ArtSprite";
import type { ItemRarity, ParsedItemMeta } from "../../engine/pobXmlMeta";
import { useI18n } from "../../i18n";
import {
  resolveItemSprite,
  useArtManifest,
  type ArtManifest,
  type SpriteFrame,
} from "../../lib/artAtlas";

function UiSlice({
  manifest,
  frame,
  className,
}: {
  manifest: ArtManifest | null;
  frame: SpriteFrame | undefined;
  className?: string;
}) {
  if (!manifest || !frame) return null;
  const sheet = manifest.sheets[frame.sheet];
  if (!sheet) return null;
  const url = sheet.url || `/data/art/${sheet.file}`;
  return (
    <div
      aria-hidden="true"
      className={className}
      style={{
        backgroundImage: `url(${url})`,
        backgroundPosition: `-${frame.x}px -${frame.y}px`,
        backgroundSize: `${sheet.width}px ${sheet.height}px`,
        width: `${frame.w}px`,
        height: `${frame.h}px`,
      }}
    />
  );
}

const RARITY_HEADER_PREFIX: Record<ItemRarity, string> = {
  NORMAL: "header_normal",
  MAGIC: "header_magic",
  RARE: "header_rare",
  UNIQUE: "header_unique",
};

interface Poe2ItemFrameProps {
  item: ParsedItemMeta;
  baseId?: string;
  localizedBaseName?: string;
  compact?: boolean;
}

/** Authentic PoE2 3-slice ornamental item card using real `manifest.ui` + item WebP art. */
export function Poe2ItemFrame({
  item,
  baseId,
  localizedBaseName,
  compact = false,
}: Poe2ItemFrameProps) {
  const { t } = useI18n();
  const manifest = useArtManifest();
  const ui = manifest?.ui;
  const prefix = RARITY_HEADER_PREFIX[item.rarity] ?? "header_normal";
  const isTwoLine =
    item.rarity === "RARE" ||
    item.rarity === "UNIQUE" ||
    (item.title && item.baseName && item.title !== item.baseName);

  const sprite = resolveItemSprite(
    manifest,
    baseId,
    item.rarity === "UNIQUE" ? item.title : item.baseName,
  );
  const runeFrame = ui?.rune_socket_filled;
  const emblemFrame = item.desecrated
    ? ui?.emblem_desecrated
    : item.fractured
      ? ui?.emblem_fractured
      : item.corrupted
        ? ui?.emblem_vaal
        : undefined;

  const baseSubtitle =
    localizedBaseName && localizedBaseName !== item.title
      ? localizedBaseName
      : item.baseName !== item.title
        ? item.baseName
        : null;

  return (
    <div className="poe2-item-card text-xs" data-rarity={item.rarity}>
      {/* Ornamental PoE2 Header */}
      <div className="poe2-header-bar">
        {ui?.[`${prefix}_left`] && ui?.[`${prefix}_right`] ? (
          <div className="poe2-header-slices justify-between items-center opacity-75">
            <UiSlice
              manifest={manifest}
              frame={ui[`${prefix}_left`]}
              className="shrink-0 h-full scale-y-110 origin-left"
            />
            <UiSlice
              manifest={manifest}
              frame={ui[`${prefix}_right`]}
              className="shrink-0 h-full scale-y-110 origin-right"
            />
          </div>
        ) : null}

        {emblemFrame ? (
          <div className="absolute left-2.5 top-1/2 -translate-y-1/2 z-[2] opacity-85">
            <ArtSprite manifest={manifest} frame={emblemFrame} size={18} />
          </div>
        ) : null}

        <div className="poe2-header-content">
          <div
            className="font-semibold text-[0.875rem] leading-tight tracking-tight"
            style={{ color: "var(--rarity-c)" }}
          >
            {item.title}
          </div>
          {isTwoLine && baseSubtitle ? (
            <div
              className="text-xs leading-tight mt-0.5 opacity-90"
              style={{ color: "var(--rarity-c)" }}
            >
              {baseSubtitle}
            </div>
          ) : null}
        </div>
      </div>

      {/* Body: Item Art + Metadata + Implicits + Explicits */}
      <div className={compact ? "px-3 py-2.5 space-y-2" : "px-3.5 py-3 space-y-2.5"}>
        <div className="flex items-center justify-center gap-3">
          {sprite ? (
            <div className="relative p-1.5 rounded-app-sm bg-[#08090b] border border-white/5">
              <ArtSprite
                manifest={manifest}
                frame={sprite}
                size={compact ? 56 : 74}
              />
              {item.runeCount > 0 ? (
                <div className="absolute -bottom-1.5 left-1/2 -translate-x-1/2 flex items-center gap-0.5">
                  {Array.from({ length: Math.min(item.runeCount, 4) }).map(
                    (_, i) =>
                      runeFrame ? (
                        <ArtSprite
                          key={i}
                          manifest={manifest}
                          frame={runeFrame}
                          size={14}
                        />
                      ) : (
                        <span
                          key={i}
                          className="size-2.5 rounded-full bg-primary border border-black"
                        />
                      ),
                  )}
                </div>
              ) : null}
            </div>
          ) : null}

          <div className="text-[11px] text-muted space-y-0.5 text-left">
            {item.itemLevel ? (
              <div>
                {t("items.ilvl")}:{" "}
                <span className="text-fg font-mono">{item.itemLevel}</span>
              </div>
            ) : null}
            {item.quality ? (
              <div>
                {t("items.quality")}:{" "}
                <span className="text-[#88a8ff] font-mono">
                  +{item.quality}%
                </span>
              </div>
            ) : null}
            {item.sockets ? (
              <div>
                Sockets:{" "}
                <span className="text-fg font-mono">{item.sockets}</span>
              </div>
            ) : null}
          </div>
        </div>

        {item.implicits.length > 0 ? (
          <>
            <div className="poe2-sep" />
            <ul className="m-0 p-0 list-none space-y-1 text-center">
              {item.implicits.map((line, i) => (
                <li
                  key={i}
                  className="text-[12px] text-[#9eb6ff] leading-snug"
                >
                  {line}
                </li>
              ))}
            </ul>
          </>
        ) : null}

        {item.explicits.length > 0 ? (
          <>
            <div className="poe2-sep" />
            <ul className="m-0 p-0 list-none space-y-1 text-center">
              {item.explicits.map((line, i) => (
                <li
                  key={i}
                  className="text-[12px] text-[#889fff] leading-snug"
                >
                  {line}
                </li>
              ))}
            </ul>
          </>
        ) : null}

        {item.corrupted ? (
          <>
            <div className="poe2-sep" />
            <div className="text-center text-xs font-semibold text-[#d94d4d]">
              {t("items.corrupted")}
            </div>
          </>
        ) : null}
      </div>
    </div>
  );
}
