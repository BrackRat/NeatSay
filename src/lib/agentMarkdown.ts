// A small Markdown reader for agent replies: the few forms agents actually
// write (paragraphs, headings, lists, fenced code, links, code, bold).

export type Span =
  | { t: "text"; v: string }
  | { t: "code"; v: string }
  | { t: "bold"; v: string }
  | { t: "link"; v: string; href: string };

export type Block =
  | { t: "p"; v: string }
  | { t: "h"; v: string }
  | { t: "ul"; items: string[] }
  | { t: "ol"; items: string[] }
  | { t: "code"; v: string };

const INLINE = /`([^`\n]+)`|\*\*([^*]+?)\*\*|\[([^\]]+)\]\(([^)\s]+)\)|(https?:\/\/[^\s<>()（）]+[^\s<>()（）.,;:!?，。；：！？])/g;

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
    else if (m[3] !== undefined) out.push({ t: "link", v: m[3].replace(/\s*\n\s*/g, " "), href: m[4] });
    else out.push({ t: "link", v: m[5], href: m[5] });
    at = m.index + m[0].length;
  }
  text(src.slice(at));
  return out;
}

const UL = /^\s*[-*+]\s+(.*)$/;
const OL = /^\s*\d+[.)]\s+(.*)$/;
const H = /^#{1,6}\s+(.*)$/;

export function parseBlocks(src: string): Block[] {
  const lines = src.replace(/\r\n/g, "\n").split("\n");
  const out: Block[] = [];
  let para: string[] = [];
  const flush = () => {
    if (para.length) out.push({ t: "p", v: para.join("\n") });
    para = [];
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
    const h = H.exec(line);
    const li = UL.exec(line) ?? OL.exec(line);
    if (!line.trim()) {
      flush();
    } else if (h) {
      flush();
      out.push({ t: "h", v: h[1].trim() });
    } else if (li) {
      flush();
      const kind = UL.test(line) ? "ul" : "ol";
      const last = out[out.length - 1];
      if (last?.t === kind) last.items.push(li[1]);
      else out.push({ t: kind, items: [li[1]] });
    } else if (/^\s+\S/.test(line) && (out[out.length - 1]?.t === "ul" || out[out.length - 1]?.t === "ol") && !para.length) {
      // A wrapped list item continues on an indented line.
      const last = out[out.length - 1] as { items: string[] };
      last.items[last.items.length - 1] += " " + line.trim();
    } else {
      para.push(line);
    }
  }
  flush();
  return out;
}
