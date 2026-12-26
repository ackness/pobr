import { useId } from "react";
import type { ArtManifest, SpriteFrame } from "../../lib/artAtlas";

interface ArtSpriteProps {
  manifest: ArtManifest | null;
  frame: SpriteFrame | null;
  size?: number;
  className?: string;
  alt?: string;
}

/** Renders a single sprite slice from a WebP atlas sheet using SVG `<pattern>` for crisp scaling. */
export function ArtSprite({
  manifest,
  frame,
  size = 32,
  className,
  alt = "",
}: ArtSpriteProps) {
  const patternId = useId();
  if (!manifest || !frame) return null;
  const sheet = manifest.sheets[frame.sheet];
  if (!sheet) return null;
  const url = sheet.url || `/data/art/${sheet.file}`;
  const aspect = frame.w / Math.max(1, frame.h);
  const w = aspect >= 1 ? size : Math.round(size * aspect);
  const h = aspect >= 1 ? Math.round(size / aspect) : size;

  return (
    <svg
      width={w}
      height={h}
      viewBox={`0 0 ${frame.w} ${frame.h}`}
      className={className}
      role={alt ? "img" : undefined}
      aria-label={alt || undefined}
      aria-hidden={alt ? undefined : true}
    >
      <defs>
        <pattern
          id={patternId}
          patternUnits="userSpaceOnUse"
          x="0"
          y="0"
          width={frame.w}
          height={frame.h}
        >
          <image
            href={url}
            x={-frame.x}
            y={-frame.y}
            width={sheet.width}
            height={sheet.height}
          />
        </pattern>
      </defs>
      <rect x="0" y="0" width={frame.w} height={frame.h} fill={`url(#${patternId})`} />
    </svg>
  );
}
