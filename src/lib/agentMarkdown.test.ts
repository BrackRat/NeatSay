import { parseBlocks, parseInline } from "./agentMarkdown.ts";

function assertJson(actual: unknown, expected: unknown, msg: string): void {
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) throw new Error(`Assertion failed: ${msg}\n  got  ${a}\n  want ${e}`);
}

// Inline: links show their text, code and bold keep their content.
assertJson(
  parseInline("见 [a.jpg](file:///C:/x/a.jpg) 和 `b.png`，**完成**"),
  [
    { t: "text", v: "见 " },
    { t: "link", v: "a.jpg", href: "file:///C:/x/a.jpg" },
    { t: "text", v: " 和 " },
    { t: "code", v: "b.png" },
    { t: "text", v: "，" },
    { t: "bold", v: "完成" },
  ],
  "inline spans",
);
// A bare web link is a link too; an unclosed marker stays text.
assertJson(
  parseInline("看 https://x.dev/a 这里 **没关"),
  [
    { t: "text", v: "看 " },
    { t: "link", v: "https://x.dev/a", href: "https://x.dev/a" },
    { t: "text", v: " 这里 **没关" },
  ],
  "bare url, unclosed bold",
);
// A link whose text wraps across a line break in the source still parses.
assertJson(parseInline("[a\nb](https://x.dev)"), [{ t: "link", v: "a b", href: "https://x.dev" }], "wrapped link text");

// Blocks: paragraphs, headings, lists, fenced code.
assertJson(
  parseBlocks("已转换：\n\n## 结果\n- 一\n- 二\n1. 甲\n\n```ps\nGet-Item x\n```\n末尾"),
  [
    { t: "p", v: "已转换：" },
    { t: "h", v: "结果", level: 2 },
    { t: "ul", items: ["一", "二"] },
    { t: "ol", items: ["甲"] },
    { t: "code", v: "Get-Item x" },
    { t: "p", v: "末尾" },
  ],
  "blocks",
);
// Lines of one paragraph join; a still-open fence (streaming) shows as code.
assertJson(parseBlocks("第一行\n第二行\n\n```\nhalf"), [{ t: "p", v: "第一行\n第二行" }, { t: "code", v: "half" }], "join, open fence");
// A list item that wraps onto an indented line keeps it.
assertJson(parseBlocks("- 长的\n  续行\n- 下一个"), [{ t: "ul", items: ["长的 续行", "下一个"] }], "wrapped list item");

// Tables, quotes and rules.
assertJson(
  parseBlocks("| 文件 | 大小 |\n|---|---:|\n| a.jpg | 76 KB |\n| b.jpg | 124 KB |"),
  [{ t: "table", head: ["文件", "大小"], align: ["left", "right"], rows: [["a.jpg", "76 KB"], ["b.jpg", "124 KB"]] }],
  "table",
);
assertJson(parseBlocks("> 注意\n> 第二行\n\n---\n后"), [{ t: "quote", v: "注意\n第二行" }, { t: "hr" }, { t: "p", v: "后" }], "quote and rule");
// Heading levels are kept; italic and strike are spans.
assertJson(parseBlocks("### 小标题"), [{ t: "h", v: "小标题", level: 3 }], "heading level");
assertJson(
  parseInline("*斜* 和 ~~删~~"),
  [{ t: "em", v: "斜" }, { t: "text", v: " 和 " }, { t: "del", v: "删" }],
  "em and del",
);

console.log("agentMarkdown tests passed");
