import { describe, expect, test } from "bun:test";
import { isSafeHttpUrl, parseInlineTokens, parseMarkdownBlocks } from "./markdown";

describe("notes safe markdown parser", () => {
  test("parses headings, lists, horizontal rules, and paragraphs", () => {
    const blocks = parseMarkdownBlocks(
      [
        "# Upgrade Goals",
        "- Craft +5 staff",
        "* Cap chaos res",
        "",
        "## Boss Rotation",
        "1. Apply curse",
        "2. Trigger burst",
        "---",
        "Line one",
        "Line two",
        "### Note",
      ].join("\n"),
    );

    expect(blocks).toEqual([
      { kind: "heading", level: 1, text: "Upgrade Goals" },
      { kind: "ul", items: ["Craft +5 staff", "Cap chaos res"] },
      { kind: "heading", level: 2, text: "Boss Rotation" },
      { kind: "ol", items: ["Apply curse", "Trigger burst"] },
      { kind: "hr" },
      { kind: "paragraph", lines: ["Line one", "Line two"] },
      { kind: "heading", level: 3, text: "Note" },
    ]);
  });

  test("parses bold, italic, inline code, and safe http/https links", () => {
    const tokens = parseInlineTokens(
      "Use **Arc** with *echo* and `20/20` via [PoB](https://pobb.in/abc) or [Docs](http://example.com/a).",
    );
    expect(tokens).toEqual([
      { kind: "text", text: "Use " },
      { kind: "bold", text: "Arc" },
      { kind: "text", text: " with " },
      { kind: "italic", text: "echo" },
      { kind: "text", text: " and " },
      { kind: "code", text: "20/20" },
      { kind: "text", text: " via " },
      { kind: "link", label: "PoB", href: "https://pobb.in/abc" },
      { kind: "text", text: " or " },
      { kind: "link", label: "Docs", href: "http://example.com/a" },
      { kind: "text", text: "." },
    ]);
  });

  test("rejects javascript:, data:, vbscript:, and protocol-relative links as plain text", () => {
    expect(isSafeHttpUrl("https://pobb.in/xyz")).toBe(true);
    expect(isSafeHttpUrl("http://localhost:3000")).toBe(true);
    expect(isSafeHttpUrl("javascript:alert(1)")).toBe(false);
    expect(isSafeHttpUrl("JAVASCRIPT:alert(1)")).toBe(false);
    expect(isSafeHttpUrl("data:text/html,<script>alert(1)</script>")).toBe(false);
    expect(isSafeHttpUrl("vbscript:msgbox(1)")).toBe(false);
    expect(isSafeHttpUrl("//evil.example/payload")).toBe(false);

    const tokens = parseInlineTokens(
      "Click [xss](javascript:alert(1)) and [data](data:text/html,hi) and <script>alert(1)</script>",
    );
    expect(tokens.every((tok) => tok.kind === "text")).toBe(true);
  });
});
