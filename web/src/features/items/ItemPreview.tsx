import { useLayoutEffect, useRef, useState, type ComponentProps } from "react";
import { Tooltip, TooltipContent, TooltipTrigger } from "@ui-sdk/react/tooltip";
import { useBuild } from "../../engine/BuildProvider";
import { parseRawItemText, type ItemRarity, type ParsedItemMeta } from "../../engine/pobXmlMeta";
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

function ItemPreviewContent({ item, baseId, side, anchor }: {
  item?: ParsedItemMeta;
  baseId?: string;
  side: "left" | "right" | "bottom";
  anchor?: ComponentProps<typeof TooltipContent>["anchor"];
}) {
  return (
    <TooltipContent
      anchor={anchor}
      side={side}
      align={anchor ? "center" : "start"}
      sideOffset={GAP}
      collisionPadding={PADDING}
      style={{ width: WIDTH, pointerEvents: anchor ? "none" : undefined }}
      className="max-w-(--available-width) max-h-(--available-height) overflow-y-auto rounded-app shadow-[var(--shadow-overlay)]"
    >
      {item && <Poe2ItemFrame item={item} baseId={baseId} compact />}
    </TooltipContent>
  );
}

function previewSide({ left, right }: DOMRect, side: "left" | "right") {
  return Math.max(left, window.innerWidth - right) < WIDTH + GAP + PADDING ? "bottom" : side;
}

export function CanvasItemPreview({ item, rect }: { item: ParsedItemMeta; rect: DOMRect }) {
  return (
    <Tooltip defaultOpen>
      <ItemPreviewContent
        item={item}
        baseId={item.baseTypeId}
        side={previewSide(rect, "right")}
        anchor={{ getBoundingClientRect: () => rect }}
      />
    </Tooltip>
  );
}

type Props = ComponentProps<typeof TooltipTrigger> & {
  item?: ParsedItemMeta;
  baseId?: string;
  side?: "left" | "right";
};

export function ItemPreview({ item, baseId, side = "right", disabled, ...trigger }: Props) {
  const { localizeBase } = useBuild();
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [placement, setPlacement] = useState<"left" | "right" | "bottom">(side);
  const enabled = !disabled && !!(item || baseId);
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

  return (
    <Tooltip disabled={!enabled} delay={0} closeDelay={0} open={open} onOpenChange={setOpen}>
      <TooltipTrigger ref={anchor} {...trigger} />
      <ItemPreviewContent item={preview} baseId={baseId} side={placement} />
    </Tooltip>
  );
}
