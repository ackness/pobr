import { isValidElement, useLayoutEffect, useRef, useState, type ComponentProps } from "react";
import { Tooltip, TooltipContent, TooltipTrigger } from "@ui-sdk/react/tooltip";
import { useBuild } from "../../engine/BuildProvider";
import { parseRawItemText, type ItemRarity, type ParsedItemMeta } from "../../engine/pobXmlMeta";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import { useI18n } from "../../i18n";
import { annotationKey } from "../notes/annotations";
import { ElementNoteBanner } from "../notes/AnnotationEditorPopover";
import { Poe2ItemFrame } from "./Poe2ItemFrame";

export const RARITY_TEXT: Record<ItemRarity, string> = {
  NORMAL: "text-[var(--rarity-normal)]",
  MAGIC: "text-[var(--rarity-magic)]",
  RARE: "text-[var(--rarity-rare)]",
  UNIQUE: "text-[var(--rarity-unique)]",
};

const WIDTH = 344;
const GAP = 14;
const PADDING = 12;

function ItemPreviewContent({ item, baseId, note, side, anchor }: {
  item?: ParsedItemMeta;
  baseId?: string;
  note?: string;
  side: "left" | "right" | "bottom";
  anchor?: ComponentProps<typeof TooltipContent>["anchor"];
}) {
  const hasNote = Boolean(note?.trim());
  return (
    <TooltipContent
      anchor={anchor}
      side={side}
      align={anchor ? "center" : "start"}
      sideOffset={GAP}
      collisionPadding={PADDING}
      style={{ width: WIDTH, pointerEvents: anchor ? "none" : undefined }}
      className="max-w-(--available-width) max-h-(--available-height) overflow-y-auto rounded-app shadow-[var(--shadow-overlay)] space-y-1.5"
    >
      {item && <Poe2ItemFrame item={item} baseId={baseId} compact />}
      {hasNote && (
        <ElementNoteBanner
          note={note}
          compact
          className="bg-surface-overlay/96 backdrop-blur"
        />
      )}
    </TooltipContent>
  );
}

function previewSide({ left, right }: DOMRect, side: "left" | "right") {
  return Math.max(left, window.innerWidth - right) < WIDTH + GAP + PADDING ? "bottom" : side;
}

export function CanvasItemPreview({
  item,
  rect,
  note,
}: {
  item: ParsedItemMeta;
  rect: DOMRect;
  note?: string;
}) {
  return (
    <Tooltip defaultOpen>
      <ItemPreviewContent
        item={item}
        baseId={item.baseTypeId}
        note={note}
        side={previewSide(rect, "right")}
        anchor={{ getBoundingClientRect: () => rect }}
      />
    </Tooltip>
  );
}

type Props = ComponentProps<typeof TooltipTrigger> & {
  item?: ParsedItemMeta;
  baseId?: string;
  note?: string;
  showNote?: boolean;
  side?: "left" | "right";
};

function inferPaperSlot(renderProp: Props["render"]): PaperSlotId | undefined {
  if (!isValidElement(renderProp)) return undefined;
  const slot = (renderProp.props as Record<string, unknown>)["data-slot"];
  if (typeof slot === "string" && PAPER_SLOT_MAP.has(slot as PaperSlotId)) {
    return slot as PaperSlotId;
  }
  return undefined;
}

export function ItemPreview({
  item,
  baseId,
  note,
  showNote = true,
  side = "right",
  disabled,
  children,
  ...trigger
}: Props) {
  const { t } = useI18n();
  const { localizeBase, stageAnnotations } = useBuild();
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [placement, setPlacement] = useState<"left" | "right" | "bottom">(side);
  const inferredSlot = inferPaperSlot(trigger.render);
  const resolvedNote =
    note !== undefined
      ? note
      : inferredSlot
        ? stageAnnotations[annotationKey("slot", inferredSlot)]
        : undefined;
  const hasNote = Boolean(resolvedNote?.trim());
  const visibleNote = showNote ? resolvedNote : undefined;
  const enabled = !disabled && !!(item || baseId || (showNote && hasNote));
  if (!enabled && open) setOpen(false);
  const preview = open ? item ?? (baseId ? parseRawItemText("preview", localizeBase(baseId)) : undefined) : undefined;

  useLayoutEffect(() => {
    if (!open) return;
    const element = anchor.current!;
    const update = () => setPlacement(previewSide(element.getBoundingClientRect(), side));
    const closeOnFocus = (event: FocusEvent) => {
      if (!element.contains(event.target as Node)) setOpen(false);
    };
    update();
    window.addEventListener("resize", update);
    document.addEventListener("focusin", closeOnFocus);
    return () => {
      window.removeEventListener("resize", update);
      document.removeEventListener("focusin", closeOnFocus);
    };
  }, [open, side]);

  const noteDot = inferredSlot && hasNote ? (
    <span
      aria-hidden="true"
      title={t("notes.noteIndicator")}
      className="pointer-events-none absolute top-1 left-1 size-2 rounded-full bg-amber-400 ring-1 ring-bg/90"
    />
  ) : null;

  return (
    <Tooltip disabled={!enabled} delay={0} closeDelay={0} open={open} onOpenChange={setOpen}>
      <TooltipTrigger ref={anchor} {...trigger}>
        {noteDot
          ? typeof children === "function"
            ? (state) => (
                <>
                  {children(state)}
                  {noteDot}
                </>
              )
            : (
                <>
                  {children}
                  {noteDot}
                </>
              )
          : children}
      </TooltipTrigger>
      <ItemPreviewContent item={preview} baseId={baseId} note={visibleNote} side={placement} />
    </Tooltip>
  );
}
