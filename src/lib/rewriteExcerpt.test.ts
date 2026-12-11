import { ELLIPSIS, PARAGRAPH, rewriteExcerpt } from "./rewriteExcerpt.ts";

function check(ok: boolean, msg: string): void {
  if (!ok) throw new Error(`Assertion failed: ${msg}`);
}
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
const join = (t: string[]) => t.join("");

// Short text shows whole, with runs of spaces collapsed.
check(join(rewriteExcerpt("  明天  下午三点开会  ")) === "明天 下午三点开会", "join(rewriteExcerpt(\"  明天  下午三点开会  \"))");

// Paragraph breaks stay breaks (one token, however many newlines).
check(same(rewriteExcerpt("第一段\r\n\r\n第二段"), ["第", "一", "段", PARAGRAPH, "第", "二", "段"]), "rewriteExcerpt(\"第一段\\r\\n\\r\\n第二段\")");

// Embedded objects and zero-width marks are left out.
check(join(rewriteExcerpt("看\uFFFC这张图\u200B")) === "看这张图", "embedded objects and zero-width marks dropped");

// Exactly 40 characters still shows whole.
const forty = "一二三四五六七八九十".repeat(4);
check(join(rewriteExcerpt(forty)) === forty, "join(rewriteExcerpt(forty))");

// Longer: the first 18 and last 12 characters, joined by an ellipsis.
const long = "明天下午三点和产品组开个会讨论一下豆包接入方案顺便把词典的红点提示也过一遍然后再定下周的发布时间";
const ex = rewriteExcerpt(long);
const want = Array.from(long).slice(0, 18).join("") + ELLIPSIS + Array.from(long).slice(-12).join("");
check(join(ex) === want, "long text: first 18 + … + last 12");

// A break right at the cut does not sit next to the ellipsis; breaks inside are kept.
const paras = rewriteExcerpt("短段落\n" + "甲".repeat(15) + "\n" + "乙".repeat(30) + "\n收尾");
check(paras.filter((t) => t !== PARAGRAPH).length === 18 + 1 + 12, "paras.filter((t) => t !== PARAGRAPH).length");
check(paras[paras.indexOf(ELLIPSIS) - 1] !== PARAGRAPH, "paras[paras.indexOf(ELLIPSIS) - 1]");
check(paras[paras.indexOf(ELLIPSIS) + 1] !== PARAGRAPH, "paras[paras.indexOf(ELLIPSIS) + 1]");
check(paras[3] === PARAGRAPH, "paras[3]");

// Nothing left: nothing to show.
check(same(rewriteExcerpt(" \n\uFFFC\n "), []), "nothing left: nothing shown");

console.log("rewriteExcerpt: ok");
