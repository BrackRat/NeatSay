// A small Markdown reader for agent replies: the forms agents actually write
// (paragraphs, headings, lists, tables, quotes, rules, fenced code, and the
// inline links, code, bold, italic and strike).

export type Span =
  | { t: "text"; v: string }
  | { t: "code"; v: string }
  | { t: "bold"; v: string }
  | { t: "em"; v: string }
  | { t: "del"; v: string }
  | { t: "link"; v: string; href: string };

export type Align = "left" | "center" | "right";

export type Block =
  | { t: "p"; v: string }
  | { t: "h"; v: string; level: number }
  | { t: "ul"; items: string[] }
  | { t: "ol"; items: string[] }
  | { t: "quote"; v: string }
  | { t: "hr" }
  | { t: "table"; head: string[]; align: Align[]; rows: string[][] }
  | { t: "code"; v: string };

const INLINE =
  /`([^`\n]+)`|\*\*([^*]+?)\*\*|~~([^~]+?)~~|(?<![\w*])\*([^*\s][^*]*?)\*(?![\w*])|\[([^\]]+)\]\(([^)\s]+)\)|(https?:\/\/[^\s<>()（）]+[^\s<>()（）.,;:!?，。；：！？])/g;

export function parseInline(src: string): Span[] {
  const out: Span[] = [];
  const text = (v: string) => {
    if (!v) return;
    const last = out[out.length - 1];
    if (last?.t === "text") last.v += v;
    else out.push({ t: "text", v });
  };
  let at = 0;
  for (const m of src.matchAll(INLINE)) {
    text(src.slice(at, m.index));
    if (m[1] !== undefined) out.push({ t: "code", v: m[1] });
    else if (m[2] !== undefined) out.push({ t: "bold", v: m[2] });
    else if (m[3] !== undefined) out.push({ t: "del", v: m[3] });
    else if (m[4] !== undefined) out.push({ t: "em", v: m[4] });
    else if (m[5] !== undefined) out.push({ t: "link", v: m[5].replace(/\s*\n\s*/g, " "), href: m[6] });
    else out.push({ t: "link", v: m[7], href: m[7] });
    at = m.index + m[0].length;
  }
  text(src.slice(at));
  return out;
}

const UL = /^\s*[-*+]\s+(.*)$/;
const OL = /^\s*\d+[.)]\s+(.*)$/;
const H = /^(#{1,6})\s+(.*)$/;
const HR = /^\s*([-*_])(\s*\1){2,}\s*$/;
const QUOTE = /^\s*>\s?(.*)$/;
const ROW = /^\s*\|.*\|\s*$/;
const SEP = /^\s*\|(\s*:?-{2,}:?\s*\|)+\s*$/;

function cells(line: string): string[] {
  return line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());
}

function alignOf(cell: string): Align {
  const l = cell.startsWith(":");
  const r = cell.endsWith(":");
  return l && r ? "center" : r ? "right" : "left";
}

export function parseBlocks(src: string): Block[] {
  const lines = src.replace(/\r\n/g, "\n").split("\n");
  const out: Block[] = [];
  let para: string[] = [];
  const flush = () => {
    if (para.length) out.push({ t: "p", v: para.join("\n") });
    para = [];
  };
  const lastList = () => {
    const last = out[out.length - 1];
    return last && (last.t === "ul" || last.t === "ol") ? last : null;
  };
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (/^\s*```/.test(line)) {
      flush();
      const body: string[] = [];
      for (i++; i < lines.length && !/^\s*```/.test(lines[i]); i++) body.push(lines[i]);
      out.push({ t: "code", v: body.join("\n") });
      continue;
    }
    if (ROW.test(line) && i + 1 < lines.length && SEP.test(lines[i + 1])) {
      flush();
      const head = cells(line);
      const align = cells(lines[i + 1]).map(alignOf);
      const rows: string[][] = [];
      for (i += 2; i < lines.length && ROW.test(lines[i]); i++) rows.push(cells(lines[i]));
      i--;
      out.push({ t: "table", head, align, rows });
      continue;
    }
    if (QUOTE.test(line)) {
      flush();
      const body: string[] = [];
      for (; i < lines.length && QUOTE.test(lines[i]); i++) body.push(QUOTE.exec(lines[i])![1]);
      i--;
      out.push({ t: "quote", v: body.join("\n") });
      continue;
    }
    const h = H.exec(line);
    const li = UL.exec(line) ?? OL.exec(line);
    if (!line.trim()) {
      flush();
    } else if (HR.test(line) && !para.length) {
      out.push({ t: "hr" });
    } else if (h) {
      flush();
      out.push({ t: "h", v: h[2].trim(), level: h[1].length });
    } else if (li) {
      flush();
      const kind = UL.test(line) ? "ul" : "ol";
      const last = out[out.length - 1];
      if (last?.t === kind) last.items.push(li[1]);
      else out.push({ t: kind, items: [li[1]] });
    } else if (/^\s+\S/.test(line) && lastList() && !para.length) {
      // A wrapped list item continues on an indented line.
      const list = lastList()!;
      list.items[list.items.length - 1] += " " + line.trim();
    } else {
      para.push(line);
    }
  }
  flush();
  return out;
}
