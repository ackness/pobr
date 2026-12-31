export type MarkdownBlock =
  | { kind: "heading"; level: 1 | 2 | 3; text: string }
  | { kind: "hr" }
  | { kind: "ul"; items: string[] }
  | { kind: "ol"; items: string[] }
  | { kind: "paragraph"; lines: string[] };

export type InlineToken =
  | { kind: "text"; text: string }
  | { kind: "code"; text: string }
  | { kind: "bold"; text: string }
  | { kind: "italic"; text: string }
  | { kind: "link"; label: string; href: string };

const HEADING_RE = /^(#{1,3})\s+(.+)$/;
const HR_RE = /^(?:-{3,}|\*{3,}|_{3,})$/;
const UL_RE = /^[-*]\s+(.+)$/;
const OL_RE = /^\d+\.\s+(.+)$/;

export function isSafeHttpUrl(raw: string): boolean {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.startsWith("//")) return false;
  try {
    const parsed = new URL(trimmed);
    return parsed.protocol === "https:" || parsed.protocol === "http:";
  } catch {
    return false;
  }
}

export function parseMarkdownBlocks(source: string): MarkdownBlock[] {
  const lines = source.replace(/\r\n?/g, "\n").split("\n");
  const blocks: MarkdownBlock[] = [];
  let i = 0;

  while (i < lines.length) {
    const raw = lines[i]!;
    const trimmed = raw.trim();
    if (!trimmed) {
      i += 1;
      continue;
    }

    if (HR_RE.test(trimmed)) {
      blocks.push({ kind: "hr" });
      i += 1;
      continue;
    }

    const heading = HEADING_RE.exec(trimmed);
    if (heading) {
      blocks.push({
        kind: "heading",
        level: heading[1]!.length as 1 | 2 | 3,
        text: heading[2]!.trim(),
      });
      i += 1;
      continue;
    }

    if (UL_RE.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length) {
        const match = UL_RE.exec(lines[i]!.trim());
        if (!match) break;
        items.push(match[1]!.trim());
        i += 1;
      }
      blocks.push({ kind: "ul", items });
      continue;
    }

    if (OL_RE.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length) {
        const match = OL_RE.exec(lines[i]!.trim());
        if (!match) break;
        items.push(match[1]!.trim());
        i += 1;
      }
      blocks.push({ kind: "ol", items });
      continue;
    }

    const paragraph: string[] = [];
    while (i < lines.length) {
      const current = lines[i]!.trim();
      if (!current || HR_RE.test(current) || HEADING_RE.test(current) || UL_RE.test(current) || OL_RE.test(current)) {
        break;
      }
      paragraph.push(lines[i]!);
      i += 1;
    }
    if (paragraph.length) blocks.push({ kind: "paragraph", lines: paragraph });
  }

  return blocks;
}

const INLINE_RE = /`([^`\n]+)`|\[([^\]\n]+)\]\(([^)\s]+)\)|\*\*([^*\n]+)\*\*|\*([^*\n]+)\*/g;

export function parseInlineTokens(input: string): InlineToken[] {
  const tokens: InlineToken[] = [];
  let cursor = 0;

  for (const match of input.matchAll(INLINE_RE)) {
    const start = match.index ?? 0;
    if (start > cursor) {
      tokens.push({ kind: "text", text: input.slice(cursor, start) });
    }
    const [full, code, linkLabel, linkHref, bold, italic] = match;
    if (code !== undefined) {
      tokens.push({ kind: "code", text: code });
    } else if (linkLabel !== undefined && linkHref !== undefined) {
      if (isSafeHttpUrl(linkHref)) {
        tokens.push({ kind: "link", label: linkLabel, href: linkHref.trim() });
      } else {
        tokens.push({ kind: "text", text: full });
      }
    } else if (bold !== undefined) {
      tokens.push({ kind: "bold", text: bold });
    } else if (italic !== undefined) {
      tokens.push({ kind: "italic", text: italic });
    }
    cursor = start + full.length;
  }

  if (cursor < input.length) {
    tokens.push({ kind: "text", text: input.slice(cursor) });
  }
  return tokens;
}
