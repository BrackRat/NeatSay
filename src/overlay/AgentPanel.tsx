import * as React from "react";
import {
  ArrowsLeftRight,
  Brain,
  CaretRight,
  CircleNotch,
  FileText,
  Globe,
  ListChecks,
  MagnifyingGlass,
  PencilSimple,
  TerminalWindow,
  Trash,
  Wrench,
  X,
  type Icon,
} from "@phosphor-icons/react";
import {
  agentAnswerPermission,
  agentCancel,
  agentClose,
  copyText,
  openUrl,
  revealFile,
} from "@/lib/tauri";
import { fileUrl, formatElapsed, isFinished, phaseLabel, toolGlyph } from "@/lib/agentPanel";
import { parseBlocks, parseInline, type Block } from "@/lib/agentMarkdown";
import { basename, groupTimeline, toolLabel, toolSummary } from "@/lib/agentTimeline";
import { lineDiff } from "@/lib/lineDiff";
import { CALM, GLIDE, MORPH, lerp, revealStep, safeCut, settle, smoothstep, stepSpring, type Spring } from "@/lib/motion";
import type { AgentToolView, AgentView, PastTurn } from "@/lib/types";

// Colours come from the panel's theme (globals.css: [data-ns-panel], .ns-alu).
const BG = "var(--ap-bg)";
const RAISED = "var(--ap-raised)";
const MUTED = "var(--ap-muted)";
const FAINT = "var(--ap-faint)";
const LINE = "var(--ap-line)";
const INK = "var(--ap-ink)";
const ACC = "var(--ap-acc)";
const ERR = "var(--ap-err)";
const BTN = "inline-flex h-7 items-center rounded-md px-2.5 text-[11.5px] font-medium transition-colors";
const BTN_QUIET = `${BTN} bg-(--ap-btn) text-(--ap-btn-ink) hover:bg-(--ap-btn-hover)`;
const BTN_ACCENT = `${BTN} bg-(--ap-acc) text-(--ap-on-acc) hover:bg-(--ap-acc-hover)`;
/** Tallest the panel grows (CSS px); past it the timeline scrolls. */
const PANEL_MAX = 584;
const PANEL_W = 480;
/** Room the window keeps below the panel and above it. */
const PANEL_GAP = 56;

const KIND_ICON: Record<string, Icon> = {
  execute: TerminalWindow,
  read: FileText,
  edit: PencilSimple,
  delete: Trash,
  move: ArrowsLeftRight,
  search: MagnifyingGlass,
  fetch: Globe,
  think: Brain,
};

const active = (t: AgentToolView) => t.status === "in_progress" || t.status === "pending";

/** Height-animated show/hide. */
function Collapse({ open, children }: { open: boolean; children: React.ReactNode }) {
  return (
    <div
      className="grid transition-[grid-template-rows,opacity] duration-200 ease-out"
      style={{ gridTemplateRows: open ? "1fr" : "0fr", opacity: open ? 1 : 0 }}
    >
      <div className="min-h-0 overflow-hidden">{open ? children : null}</div>
    </div>
  );
}

function Caret({ open }: { open: boolean }) {
  return (
    <CaretRight
      size={10}
      weight="bold"
      className="shrink-0 transition-transform duration-200"
      style={{ transform: open ? "rotate(90deg)" : undefined, color: FAINT }}
    />
  );
}

function openLink(href: string) {
  if (href.startsWith("file:")) void revealFile(href);
  else if (/^https?:/.test(href)) void openUrl(href);
}

function Inline({ src }: { src: string }) {
  return (
    <>
      {parseInline(src).map((s, i) => {
        switch (s.t) {
          case "text":
            return <React.Fragment key={i}>{s.v}</React.Fragment>;
          case "bold":
            return <strong key={i} className="font-semibold text-(--ap-strong)">{s.v}</strong>;
          case "em":
            return <em key={i}>{s.v}</em>;
          case "del":
            return <del key={i} className="text-(--ap-muted)">{s.v}</del>;
          case "code":
            return (
              <code key={i} className="rounded-[4px] bg-(--ap-btn) px-[5px] py-px font-mono text-[11.5px] text-(--ap-btn-ink)">
                {s.v}
              </code>
            );
          default: {
            const file = s.href.startsWith("file:");
            return (
              <a
                key={i}
                href={s.href}
                title={file ? decodeURI(s.href.replace(/^file:\/\/\//, "")) : s.href}
                onClick={(e) => {
                  e.preventDefault();
                  openLink(s.href);
                }}
                className="text-(--ap-ink) underline decoration-(--ap-link-line) underline-offset-[3px] transition-colors hover:decoration-(--ap-acc)"
                style={{ overflowWrap: "anywhere" }}
              >
                {s.v}
              </a>
            );
          }
        }
      })}
    </>
  );
}

function Markdown({ blocks }: { blocks: Block[] }) {
  return (
    <div className="space-y-2.5 text-[13px] leading-[21px] select-text" style={{ overflowWrap: "anywhere", color: "var(--ap-body)" }}>
      {blocks.map((b, i) => {
        switch (b.t) {
          case "h":
            return (
              <div key={i} className={b.level <= 2 ? "pt-1 text-[14px] font-semibold" : "pt-0.5 font-semibold"}>
                <Inline src={b.v} />
              </div>
            );
          case "ul":
          case "ol":
            return (
              <ul key={i} className="space-y-1">
                {b.items.map((it, j) => (
                  <li key={j} className="flex gap-2">
                    <span
                      className="shrink-0 text-right tabular-nums"
                      style={{ color: MUTED, width: b.t === "ol" ? 16 : 8 }}
                    >
                      {b.t === "ol" ? `${j + 1}.` : "•"}
                    </span>
                    <span className="min-w-0 flex-1">
                      <Inline src={it} />
                    </span>
                  </li>
                ))}
              </ul>
            );
          case "quote":
            return (
              <div key={i} className="border-l-2 border-(--ap-rule) pl-3 whitespace-pre-wrap" style={{ color: MUTED }}>
                <Inline src={b.v} />
              </div>
            );
          case "hr":
            return <div key={i} className="h-px" style={{ background: LINE }} />;
          case "table":
            return (
              <div key={i} className="ns-agent-scroll overflow-x-auto rounded-lg" style={{ boxShadow: `inset 0 0 0 1px ${LINE}` }}>
                <table className="w-full border-collapse text-[12px] leading-[18px]">
                  <thead>
                    <tr style={{ background: RAISED }}>
                      {b.head.map((c, j) => (
                        <th key={j} className="px-2.5 py-1.5 font-medium whitespace-nowrap" style={{ textAlign: b.align[j] ?? "left", color: MUTED }}>
                          <Inline src={c} />
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {b.rows.map((r, j) => (
                      <tr key={j} style={{ borderTop: `1px solid ${LINE}` }}>
                        {b.head.map((_, k) => (
                          <td key={k} className="px-2.5 py-1.5 tabular-nums" style={{ textAlign: b.align[k] ?? "left" }}>
                            <Inline src={r[k] ?? ""} />
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            );
          case "code":
            return (
              <pre
                key={i}
                className="ns-agent-scroll max-h-48 overflow-auto rounded-lg px-3 py-2 font-mono text-[11.5px] leading-[17px] text-(--ap-pre)"
                style={{ background: RAISED, boxShadow: `inset 0 0 0 1px ${LINE}` }}
              >
                {b.v}
              </pre>
            );
          default:
            return (
              <p key={i} className="whitespace-pre-wrap">
                <Inline src={b.v} />
              </p>
            );
        }
      })}
    </div>
  );
}

function DiffView({ path, oldText, newText }: { path: string; oldText: string | null; newText: string }) {
  const lines = React.useMemo(() => lineDiff(oldText, newText), [oldText, newText]);
  const added = lines.filter((l) => l.op === "+").length;
  const removed = lines.filter((l) => l.op === "-").length;
  return (
    <div className="overflow-hidden rounded-lg" style={{ background: RAISED, boxShadow: `inset 0 0 0 1px ${LINE}` }}>
      <div className="flex items-center gap-2 px-2.5 py-1.5 text-[11px]" style={{ borderBottom: `1px solid ${LINE}` }}>
        <button
          type="button"
          onClick={() => void revealFile(fileUrl(path))}
          title={path}
          className="min-w-0 truncate font-mono text-(--ap-pre) hover:text-(--ap-strong)"
        >
          {basename(path)}
        </button>
        <span className="flex-1" />
        {added ? <span className="font-mono text-(--ap-add-n)">+{added}</span> : null}
        {removed ? <span className="font-mono text-(--ap-del-n)">−{removed}</span> : null}
      </div>
      <div className="ns-agent-scroll max-h-52 overflow-auto py-1 font-mono text-[11px] leading-[17px]">
        {lines.map((l, i) => (
          <div
            key={i}
            className="flex min-w-max pr-3"
            style={{
              background: l.op === "+" ? "var(--ap-add-bg)" : l.op === "-" ? "var(--ap-del-bg)" : undefined,
              color: l.op === "+" ? "var(--ap-add)" : l.op === "-" ? "var(--ap-del)" : "var(--ap-ctx)",
            }}
          >
            <span className="w-6 shrink-0 text-center select-none" style={{ color: l.op === " " ? "var(--ap-ctx-op)" : undefined }}>
              {l.op === " " ? "" : l.op === "-" ? "−" : "+"}
            </span>
            <span className="whitespace-pre">{l.text || " "}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

function ToolDetail({ t }: { t: AgentToolView }) {
  const diffs = t.content.filter((c) => c.type === "diff");
  const isShell = t.kind === "execute";
  // Some agents put the command only in the title and the output only in text content.
  const command = isShell ? (t.command ?? (t.title || null)) : null;
  const textOut = t.content.flatMap((c) => (c.type === "text" ? [c.text] : [])).join("\n");
  const output = isShell ? (t.output ?? (textOut || null)) : t.output;
  const texts = isShell ? [] : t.content.filter((c) => c.type === "text");
  const shell = isShell && (command || output);
  return (
    <div className="space-y-1.5 pt-1.5 pb-1 pl-[22px]">
      {shell ? (
        <div
          className="ns-agent-scroll max-h-48 overflow-auto rounded-lg px-3 py-2 font-mono text-[11px] leading-[17px]"
          style={{ background: RAISED, boxShadow: `inset 0 0 0 1px ${LINE}` }}
        >
          {command ? (
            <div className="whitespace-pre-wrap text-(--ap-btn-ink)" style={{ overflowWrap: "anywhere" }}>
              <span className="select-none" style={{ color: FAINT }}>$ </span>
              {command}
            </div>
          ) : null}
          {output ? (
            <div className="mt-1 whitespace-pre-wrap" style={{ color: MUTED, overflowWrap: "anywhere" }}>
              {output.replace(/\r/g, "").trim()}
            </div>
          ) : null}
        </div>
      ) : null}
      {diffs.map((d, i) =>
        d.type === "diff" ? <DiffView key={i} path={d.path} oldText={d.old_text} newText={d.new_text} /> : null,
      )}
      {texts.map((c, i) =>
        c.type === "text" ? (
          <pre
            key={i}
            className="ns-agent-scroll max-h-40 overflow-auto rounded-lg px-3 py-2 font-mono text-[11px] leading-[17px] whitespace-pre-wrap"
            style={{ background: RAISED, boxShadow: `inset 0 0 0 1px ${LINE}`, color: MUTED, overflowWrap: "anywhere" }}
          >
            {c.text.trimEnd()}
          </pre>
        ) : null,
      )}
      {!isShell && t.output && !t.content.length ? (
        <pre
          className="ns-agent-scroll max-h-40 overflow-auto rounded-lg px-3 py-2 font-mono text-[11px] leading-[17px] whitespace-pre-wrap"
          style={{ background: RAISED, boxShadow: `inset 0 0 0 1px ${LINE}`, color: MUTED, overflowWrap: "anywhere" }}
        >
          {t.output.trimEnd()}
        </pre>
      ) : null}
      {t.locations.length && !diffs.length ? (
        <div className="flex flex-wrap gap-1">
          {t.locations.map((p) => (
            <button
              key={p}
              type="button"
              title={p}
              onClick={() => void revealFile(fileUrl(p))}
              className="max-w-full truncate rounded-md px-1.5 py-0.5 font-mono text-[10.5px] text-(--ap-tool) transition-colors hover:bg-(--ap-chip-hover) hover:text-(--ap-ink)"
              style={{ boxShadow: `inset 0 0 0 1px ${LINE}` }}
            >
              {basename(p)}
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}

function hasDetail(t: AgentToolView): boolean {
  return !!(t.command || t.output || t.content.length || t.locations.length);
}

function StatusMark({ status }: { status: string }) {
  if (status === "in_progress" || status === "pending")
    return <CircleNotch size={12} className="shrink-0 animate-spin" style={{ color: status === "pending" ? FAINT : MUTED }} />;
  if (status === "failed") return <X size={12} weight="bold" className="shrink-0" style={{ color: ERR }} />;
  return null;
}

function ToolRow({ t }: { t: AgentToolView }) {
  const [open, setOpen] = React.useState(false);
  const Glyph = KIND_ICON[t.kind] ?? Wrench;
  const detail = hasDetail(t);
  const label = toolLabel(t);
  const mono = t.kind === "execute";
  return (
    <div>
      <button
        type="button"
        disabled={!detail}
        onClick={() => setOpen((o) => !o)}
        className="group/row flex h-[26px] w-full items-center gap-2 rounded-md px-1 text-left transition-colors enabled:hover:bg-(--ap-hover)"
      >
        <Glyph size={13} className="shrink-0" style={{ color: t.status === "failed" ? ERR : MUTED }} />
        <span
          className={`min-w-0 flex-1 truncate ${mono ? "font-mono text-[11px]" : "text-[12px]"}`}
          style={{ color: t.status === "failed" ? ERR : "var(--ap-tool)" }}
          title={label}
        >
          {label}
        </span>
        <StatusMark status={t.status} />
        {detail ? <Caret open={open} /> : null}
      </button>
      <Collapse open={open && detail}>
        <ToolDetail t={t} />
      </Collapse>
    </div>
  );
}

function ToolGroup({ tools, live }: { tools: AgentToolView[]; live: boolean }) {
  const [open, setOpen] = React.useState(false);
  const running = live ? [...tools].reverse().find(active) : undefined;
  const failed = tools.filter((t) => t.status === "failed").length;
  const single = tools.length === 1;
  if (single && !running) return <ToolRow t={tools[0]} />;
  return (
    <div className="ns-rise">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        className="flex h-[26px] w-full items-center gap-2 rounded-md px-1 text-left transition-colors hover:bg-(--ap-hover)"
      >
        {running ? (
          <>
            <CircleNotch size={13} className="shrink-0 animate-spin" style={{ color: MUTED }} />
            <span
              className={`ns-shimmer min-w-0 flex-1 truncate ${running.kind === "execute" ? "font-mono text-[11px]" : "text-[12px]"}`}
            >
              {toolLabel(running)}
            </span>
          </>
        ) : (
          <span className="min-w-0 flex-1 truncate text-[12px]" style={{ color: MUTED }}>
            {toolSummary(tools)}
            {failed ? <span style={{ color: ERR }}>{`，${failed} 个失败`}</span> : null}
          </span>
        )}
        <Caret open={open} />
      </button>
      <Collapse open={open}>
        <div className="mt-0.5 ml-[7px] border-l pl-2" style={{ borderColor: LINE }}>
          {tools.map((t) => (
            <ToolRow key={t.id} t={t} />
          ))}
        </div>
      </Collapse>
    </div>
  );
}

function Thought({ text, live }: { text: string; live: boolean }) {
  const [open, setOpen] = React.useState(false);
  const has = !!text.trim();
  return (
    <div className="ns-rise">
      <button
        type="button"
        disabled={!has}
        onClick={() => setOpen((o) => !o)}
        className="flex h-[26px] w-full items-center gap-2 rounded-md px-1 text-left transition-colors enabled:hover:bg-(--ap-hover)"
      >
        <Brain size={13} className="shrink-0" style={{ color: MUTED }} />
        <span className={`flex-1 text-[12px] ${live ? "ns-shimmer" : ""}`} style={live ? undefined : { color: MUTED }}>
          {live ? "思考中" : "思考过程"}
        </span>
        {has ? <Caret open={open} /> : null}
      </button>
      <Collapse open={open && has}>
        <div
          className="ns-agent-scroll mt-1 mb-1 ml-[7px] max-h-44 overflow-y-auto border-l pr-1 pl-3 text-[12px] leading-[19px] whitespace-pre-wrap select-text"
          style={{ borderColor: LINE, color: MUTED }}
        >
          {text.trim()}
        </div>
      </Collapse>
    </div>
  );
}

function Plan({ plan }: { plan: AgentView["plan"] }) {
  const [open, setOpen] = React.useState(false);
  const done = plan.filter((p) => p.status === "completed").length;
  const current = plan.find((p) => p.status === "in_progress") ?? plan.find((p) => p.status !== "completed");
  return (
    <div className="sticky top-0 z-10 -mx-4 px-4 pt-2 pb-1.5" style={{ background: BG }}>
      <div className="overflow-hidden rounded-lg" style={{ background: RAISED, boxShadow: `inset 0 0 0 1px ${LINE}` }}>
        <button type="button" onClick={() => setOpen((o) => !o)} className="flex h-8 w-full items-center gap-2 px-2.5 text-left">
          <ListChecks size={13} className="shrink-0" style={{ color: MUTED }} />
          <span className="shrink-0 text-[11.5px] tabular-nums" style={{ color: MUTED }}>
            {done}/{plan.length}
          </span>
          <span className="min-w-0 flex-1 truncate text-[12px] text-(--ap-pre)">{current ? current.content : "全部完成"}</span>
          <Caret open={open} />
        </button>
        <div className="mx-2.5 h-[2px] overflow-hidden rounded-full bg-(--ap-track)">
          <div
            className="h-full rounded-full transition-[width] duration-500 ease-out"
            style={{ width: `${(done / Math.max(plan.length, 1)) * 100}%`, background: done === plan.length ? MUTED : ACC }}
          />
        </div>
        <Collapse open={open}>
          <ul className="space-y-0.5 px-2.5 pt-1.5 pb-2">
            {plan.map((p, i) => (
              <li key={i} className="flex gap-2 text-[11.5px] leading-[18px]">
                <span className="w-3 shrink-0 text-center" style={{ color: p.status === "in_progress" ? ACC : p.status === "completed" ? FAINT : MUTED }}>
                  {toolGlyph(p.status)}
                </span>
                <span
                  className={p.status === "completed" ? "line-through decoration-(--ap-strike)" : undefined}
                  style={{ color: p.status === "completed" ? FAINT : p.status === "in_progress" ? INK : MUTED }}
                >
                  {p.content}
                </span>
              </li>
            ))}
          </ul>
        </Collapse>
      </div>
    </div>
  );
}

/** Seconds since the task started, frozen once it ends. */
function useElapsed(key: string, running: boolean): number {
  const start = React.useRef({ key, at: Date.now() });
  if (start.current.key !== key) start.current = { key, at: Date.now() };
  const [now, setNow] = React.useState(Date.now());
  React.useEffect(() => {
    if (!running) return;
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [running]);
  const frozen = React.useRef<number | null>(null);
  if (running) frozen.current = null;
  else if (frozen.current == null) frozen.current = Date.now();
  return Math.max(0, (running ? now : (frozen.current ?? now)) - start.current.at);
}

/** Streamed text, shown at an even pace instead of in bursts as chunks arrive. */
function LiveText({ text }: { text: string }) {
  const shownRef = React.useRef(text.length);
  const [shown, setShown] = React.useState(text.length);
  React.useEffect(() => {
    if (shownRef.current > text.length) shownRef.current = text.length;
    if (shownRef.current === text.length) {
      setShown(text.length);
      return;
    }
    let raf = 0;
    let last = performance.now();
    const step = (now: number) => {
      const n = revealStep(shownRef.current, text.length, (now - last) / 1000);
      last = now;
      shownRef.current = n;
      setShown(n);
      if (n < text.length) raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [text]);
  const visible = safeCut(text, shown);
  const blocks = React.useMemo(() => parseBlocks(visible.trim()), [visible]);
  return <Markdown blocks={blocks} />;
}

/** What the user said, with where their pointer went while saying it. */
const Bubble = React.forwardRef<HTMLDivElement, { text: string; thumb: string | null; past?: boolean }>(function Bubble(
  { text, thumb, past },
  ref,
) {
  return (
    <div className="flex items-end justify-end gap-2 pt-3 pb-1">
      {thumb ? (
        <img
          src={`data:image/png;base64,${thumb}`}
          alt=""
          className="h-10 max-w-[96px] shrink-0 rounded-md object-cover"
          style={{ boxShadow: `0 0 0 1px ${LINE}`, opacity: past ? 0.6 : 1 }}
        />
      ) : null}
      <div
        ref={ref}
        className="max-w-[85%] rounded-[14px] rounded-br-[5px] px-3 py-[7px] text-[13px] leading-[20px] whitespace-pre-wrap select-text"
        style={{ background: past ? "var(--ap-past)" : "var(--ap-bubble)", color: past ? "var(--ap-past-ink)" : "var(--ap-bubble-ink)" }}
      >
        {text}
      </div>
    </div>
  );
});

/** A finished turn of the same conversation, read back as it ended. */
function EarlierTurn({ turn }: { turn: PastTurn }) {
  const items = React.useMemo(() => groupTimeline(turn.entries), [turn.entries]);
  return (
    <div>
      <Bubble text={turn.instruction} thumb={turn.attention_thumb} past />
      <div className="-mx-1 space-y-2 pt-2 pb-1">
        {items.map((it) =>
          it.kind === "text" ? (
            <div key={it.key} className="px-1 py-0.5 opacity-80">
              <Markdown blocks={parseBlocks(it.text.trim())} />
            </div>
          ) : it.kind === "tools" ? (
            <ToolGroup key={it.key} tools={it.tools} live={false} />
          ) : null,
        )}
        {turn.phase === "cancelled" ? (
          <div className="px-1 text-[11.5px]" style={{ color: FAINT }}>
            已中断
          </div>
        ) : turn.error ? (
          <div className="px-1 text-[11.5px]" style={{ color: FAINT }}>
            {turn.error}
          </div>
        ) : null}
      </div>
    </div>
  );
}

/** Where the capsule and its caption were when the panel took over (viewport px). */
export type Handoff = { capsule: DOMRect; caption: DOMRect | null; captionNode: HTMLElement | null };
/** A viewport rect the panel needs room for (CSS px). */
export type Reserve = { l: number; t: number; r: number; b: number };

type Motion = {
  h: Spring;
  w: Spring;
  s: Spring;
  g: Spring;
  w0: number;
  morph: boolean;
  ghost: DOMRect | null;
  syncScroll: boolean;
  written: number;
  last: number;
  raf: number;
  reserve: string;
};

/** The capsule while an agent works on a spoken task. */
export function AgentPanel({
  view,
  visible,
  docked = false,
  dockedElRef,
  takeHandoff,
  onReserve,
}: {
  view: AgentView;
  visible: boolean;
  /** Listening/polishing composer is docked beneath the panel: hide footer and outer shadow. */
  docked?: boolean;
  /** The docked composer element beneath the panel, observed so outer height never jumps. */
  dockedElRef?: React.RefObject<HTMLDivElement | null>;
  /** The capsule's last place, once, if the panel is taking over from it. */
  takeHandoff?: () => Handoff | null;
  onReserve?: (r: Reserve | null) => void;
}) {
  const finished = isFinished(view.phase);
  const running = !finished;
  const [copied, setCopied] = React.useState(false);
  const [entered, setEntered] = React.useState(false);
  const panelRef = React.useRef<HTMLDivElement>(null);
  const headRef = React.useRef<HTMLDivElement>(null);
  const footRef = React.useRef<HTMLDivElement>(null);
  const scrollRef = React.useRef<HTMLDivElement>(null);
  const contentRef = React.useRef<HTMLDivElement>(null);
  const bubbleRef = React.useRef<HTMLDivElement>(null);
  const replyRef = React.useRef<HTMLDivElement>(null);
  const ghostRef = React.useRef<HTMLDivElement>(null);
  const stickRef = React.useRef(true);
  const handoffRef = React.useRef<Handoff | null | undefined>(undefined);
  const motion = React.useRef<Motion>({
    h: { x: 0, v: 0 },
    w: { x: PANEL_W, v: 0 },
    s: { x: 0, v: 0 },
    g: { x: 100, v: 0 },
    w0: PANEL_W,
    morph: false,
    ghost: null,
    syncScroll: true,
    written: 0,
    last: 0,
    raf: 0,
    reserve: "",
  });
  const items = React.useMemo(() => groupTimeline(view.entries), [view.entries]);
  const ask = view.permission;
  const turnKey = `${view.agent_id}\u0000${view.earlier.length}\u0000${view.instruction}`;
  const elapsed = useElapsed(turnKey, running);
  const onReserveRef = React.useRef(onReserve);
  onReserveRef.current = onReserve;
  const didMountRef = React.useRef(false);
  const wasDockedRef = React.useRef(docked);
  const prevTurnKeyRef = React.useRef(turnKey);
  const dockedRef = React.useRef(docked);
  dockedRef.current = docked;
  const dockedElRefLatest = React.useRef(dockedElRef);
  dockedElRefLatest.current = dockedElRef;
  // Last docked composer height we accounted for in `m.h.x`, so toggling or resizing
  // the docked bar transfers height 1:1 with the panel without any frame-0 jump.
  const prevDockedHRef = React.useRef(0);
  // Monotonic outer-card height floor for this open panel session: once the chatbox
  // grows, follow-up turns never shrink it back down only to grow again.
  const highWaterRef = React.useRef(0);

  const readDockedH = () => (dockedRef.current ? (dockedElRefLatest.current?.current?.offsetHeight ?? 84) : 0);

  /** How tall the panel wants to be, and the parts that size it. */
  const measure = React.useCallback(() => {
    const chrome = (headRef.current?.offsetHeight ?? 0) + (dockedRef.current ? 0 : (footRef.current?.offsetHeight ?? 0));
    const content = contentRef.current?.offsetHeight ?? 0;
    const maxTotal = Math.max(160, Math.min(PANEL_MAX, window.innerHeight - PANEL_GAP));
    const dockedH = readDockedH();
    const naturalTotal = Math.min(chrome + content + dockedH, maxTotal);
    highWaterRef.current = Math.min(Math.max(highWaterRef.current, naturalTotal), maxTotal);
    const h = Math.max(chrome, highWaterRef.current - dockedH);
    return { h, chrome, content, dockedH };
  }, []);

  // One frame loop drives the panel: its size, the timeline's scroll, the handoff.
  // Nothing here waits on the window, so text and size move together.
  const tick = React.useCallback(
    (now: number) => {
      const m = motion.current;
      const el = panelRef.current;
      if (!el) {
        m.raf = 0;
        return;
      }
      const dt = (now - m.last) / 1000;
      m.last = now;
      const t = measure();
    prevDockedHRef.current = t.dockedH;
      m.h = stepSpring(m.h, t.h, dt, m.morph ? MORPH : CALM);
      m.w = stepSpring(m.w, PANEL_W, dt, MORPH);
      el.style.height = `${m.h.x}px`;
      el.style.width = `${m.w.x}px`;
      el.style.borderRadius = dockedRef.current
        ? "0px"
        : `${m.w0 < PANEL_W - 1 ? lerp(12, 16, smoothstep(m.w0, PANEL_W, m.w.x)) : 16}px`;

      // Follow the timeline as it grows, unless the user scrolled up to read.
      const sc = scrollRef.current;
      let scrollTarget = 0;
      if (sc && stickRef.current) {
        scrollTarget = Math.max(0, t.content - (t.h - t.chrome));
        if (m.syncScroll) {
          m.s = { x: sc.scrollTop, v: 0 };
          m.syncScroll = false;
        }
        m.s = stepSpring(m.s, scrollTarget, dt, CALM);
        sc.scrollTop = m.s.x;
        m.written = sc.scrollTop;
      }

      // The spoken text glides from above the capsule into its bubble.
      const ghost = ghostRef.current;
      const bubble = bubbleRef.current;
      if (m.ghost && ghost && bubble) {
        // In percent: the spring's rest threshold is sized for pixels.
        m.g = stepSpring(m.g, 100, dt, GLIDE);
        const from = m.ghost;
        const to = bubble.getBoundingClientRect();
        const p = Math.min(1, m.g.x / 100);
        const k = lerp(1, to.width / from.width, p);
        ghost.style.transform = `translate(${lerp(from.left, to.left, p)}px, ${lerp(from.top, to.top, p)}px) scale(${k})`;
        ghost.style.opacity = String(1 - smoothstep(0.6, 1, p));
        bubble.style.opacity = String(smoothstep(0.55, 0.95, p));
        if (settle(m.g, 100)) {
          m.ghost = null;
          ghost.style.display = "none";
          ghost.replaceChildren();
          bubble.style.opacity = "";
        }
      }

      const r = el.getBoundingClientRect();
      const cx = (r.left + r.right) / 2;
      const room: Reserve = {
        l: cx - PANEL_W / 2,
        r: cx + PANEL_W / 2,
        t: r.bottom - Math.max(t.h, m.h.x),
        b: r.bottom,
      };
      if (m.ghost) {
        room.t = Math.min(room.t, m.ghost.top);
        room.l = Math.min(room.l, m.ghost.left);
        room.r = Math.max(room.r, m.ghost.right);
      }
      const key = [room.l, room.t, room.r, room.b].map((v) => Math.round(v / 4)).join();
      if (key !== m.reserve) {
        m.reserve = key;
        onReserveRef.current?.(room);
      }

      const rest =
        settle(m.h, t.h) && settle(m.w, PANEL_W) && !m.ghost && (!sc || !stickRef.current || settle(m.s, scrollTarget));
      if (rest) {
        m.morph = false;
        m.raf = 0;
      } else {
        m.raf = requestAnimationFrame(tick);
      }
    },
    [measure],
  );

  const kick = React.useCallback(() => {
    const m = motion.current;
    if (m.raf) return;
    m.last = performance.now();
    m.raf = requestAnimationFrame(tick);
  }, [tick]);

  // First frame: grow out of the capsule when taking over from it, else rise in.
  React.useLayoutEffect(() => {
    const m = motion.current;
    const el = panelRef.current;
    if (!el) return;
    const t = measure();
    prevDockedHRef.current = t.dockedH;
    // Taken once: the effect may run again (React's dev checks) and must see the same start.
    if (handoffRef.current === undefined) handoffRef.current = takeHandoff?.() ?? null;
    const from = handoffRef.current;
    if (from && from.capsule.width > 0) {
      m.w = { x: Math.min(from.capsule.width, PANEL_W), v: 0 };
      m.w0 = m.w.x;
      m.h = { x: from.capsule.height, v: 0 };
      m.morph = true;
      const ghost = ghostRef.current;
      if (from.caption && from.captionNode && ghost && bubbleRef.current) {
        m.ghost = from.caption;
        m.g = { x: 0, v: 0 };
        const node = from.captionNode;
        node.classList.remove("hidden");
        node.style.transition = "none";
        node.style.background = "transparent";
        node.style.boxShadow = "none";
        node.style.color = "#141517";
        node.style.opacity = "1";
        node.style.transform = "none";
        node.style.width = `${from.caption.width}px`;
        node.style.height = `${from.caption.height}px`;
        node.querySelectorAll(".ns-cap-g").forEach((g) => g.classList.add("snap"));
        ghost.replaceChildren(node);
        ghost.style.display = "block";
        ghost.style.transform = `translate(${from.caption.left}px, ${from.caption.top}px)`;
        bubbleRef.current.style.opacity = "0";
      }
      el.style.height = `${m.h.x}px`;
      el.style.width = `${m.w.x}px`;
      el.style.borderRadius = m.w0 < PANEL_W - 1 ? "12px" : "16px";
      requestAnimationFrame(() => setEntered(true));
    } else {
      m.h = { x: t.h, v: 0 };
      m.w = { x: PANEL_W, v: 0 };
      el.style.height = `${t.h}px`;
      el.style.width = `${PANEL_W}px`;
      el.style.borderRadius = "16px";
      setEntered(true);
      el.animate(
        [
          { opacity: 0, transform: "translateY(10px) scale(.97)" },
          { opacity: 1, transform: "none" },
        ],
        { duration: 420, easing: "cubic-bezier(.16,1,.3,1)" },
      );
    }
    kick();
    const ro = new ResizeObserver(() => {
      const m = motion.current;
      const el = panelRef.current;
      const nextDockedH = readDockedH();
      const delta = nextDockedH - prevDockedHRef.current;
      if (delta !== 0 && el && m.h.x > 0) {
        prevDockedHRef.current = nextDockedH;
        const t = measure();
    prevDockedHRef.current = t.dockedH;
        m.h.x = Math.max(t.chrome, Math.min(t.h, m.h.x - delta));
        el.style.height = `${m.h.x}px`;
      }
      kick();
    });
    for (const r of [headRef, footRef, contentRef, dockedElRefLatest.current]) if (r?.current) ro.observe(r.current);
    const onResize = () => kick();
    window.addEventListener("resize", onResize);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", onResize);
      cancelAnimationFrame(m.raf);
      m.raf = 0;
      onReserveRef.current?.(null);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  React.useLayoutEffect(() => {
    // A new turn always glides smoothly to the bottom, and the real sent message
    // bubble + agent reply enter with physical staggered choreography (no fake clone).
    stickRef.current = true;
    motion.current.syncScroll = true;
    if (didMountRef.current) {
      bubbleRef.current?.parentElement?.animate(
        [
          { opacity: 0, transform: "translateY(16px) scale(0.96)" },
          { opacity: 1, transform: "none" },
        ],
        { duration: 280, easing: "cubic-bezier(0.22, 1, 0.36, 1)", fill: "backwards" },
      );
      replyRef.current?.animate(
        [
          { opacity: 0, transform: "translateY(10px)" },
          { opacity: 1, transform: "none" },
        ],
        { duration: 260, delay: 90, easing: "cubic-bezier(0.22, 1, 0.36, 1)", fill: "backwards" },
      );
    }
    didMountRef.current = true;
    kick();
  }, [turnKey, kick]);

  React.useLayoutEffect(() => {
    // Transfer height 1:1 between the panel and the docked composer before paint so the
    // outer card's top edge never jumps up or drops down when docked toggles.
    const m = motion.current;
    const el = panelRef.current;
    const nextDockedH = readDockedH();
    const delta = nextDockedH - prevDockedHRef.current;
    const turnChanged = prevTurnKeyRef.current !== turnKey;
    prevTurnKeyRef.current = turnKey;
    if (delta !== 0 && el && m.h.x > 0) {
      prevDockedHRef.current = nextDockedH;
      const t = measure();
      m.h.x = Math.max(t.chrome, m.h.x - delta);
      m.h.v = 0;
      el.style.height = `${m.h.x}px`;
      const sc = scrollRef.current;
      // Same turn (opening/closing composer): pin scroll to bottom so lines don't shift.
      // New turn: let the CALM spring glide scrollTop smoothly down to reveal the new turn.
      if (sc && stickRef.current && !turnChanged) {
        const bottom = Math.max(0, t.content - (t.h - t.chrome));
        sc.scrollTop = bottom;
        m.s = { x: bottom, v: 0 };
        m.written = sc.scrollTop;
      }
    }
    if (wasDockedRef.current && !docked && footRef.current) {
      footRef.current.animate(
        [
          { opacity: 0, transform: "translateY(4px)" },
          { opacity: 1, transform: "none" },
        ],
        { duration: 200, easing: "cubic-bezier(.16,1,.3,1)" },
      );
    }
    wasDockedRef.current = docked;
    kick();
  }, [view, docked, turnKey, measure, kick]);

  const onScroll = () => {
    const el = scrollRef.current;
    if (!el) return;
    const m = motion.current;
    if (el.scrollHeight - el.scrollTop - el.clientHeight < 8) {
      if (!stickRef.current) {
        stickRef.current = true;
        m.syncScroll = true;
        kick();
      }
    } else if (el.scrollTop < m.written - 2) {
      // Scrolled up by the user (the loop only ever moves it toward the end).
      stickRef.current = false;
    }
  };

  const copy = async () => {
    await copyText(view.text.trim());
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1200);
  };

  const last = items[items.length - 1];
  const lastIsLiveTools = running && last?.kind === "tools" && last.tools.some(active);
  const lastIsLiveThought = running && view.phase === "thinking" && last?.kind === "thought";
  const showPulse = running && !ask && !lastIsLiveTools && !lastIsLiveThought;
  const lampColor = view.phase === "failed" ? ERR : view.phase === "waiting" ? ACC : running ? INK : FAINT;

  return (
    <>
      <div
        ref={panelRef}
        data-ns-panel
        className="ns-alu relative flex shrink-0 justify-center overflow-hidden text-[12.5px]"
        style={{
          background: BG,
          color: INK,
          boxShadow: docked ? "none" : "var(--ap-shadow)",
          borderRadius: docked ? 0 : undefined,
          opacity: visible ? 1 : 0,
          transform: visible ? "translateY(0) scale(1)" : "translateY(10px) scale(.97)",
          transformOrigin: "50% 100%",
          transition: visible
            ? "opacity .16s ease-out, transform .42s cubic-bezier(.16,1,.3,1)"
            : "opacity .2s ease-in, transform .22s cubic-bezier(.4,0,1,1)",
          pointerEvents: visible ? undefined : "none",
        }}
      >
        <div
          className="flex h-full shrink-0 flex-col"
          style={{
            width: PANEL_W,
            opacity: entered ? 1 : 0,
            transition: "opacity .26s cubic-bezier(.16,1,.3,1) .06s",
          }}
        >
          <div ref={headRef} className="flex h-11 shrink-0 items-center gap-2.5 pr-2.5 pl-4" style={{ borderBottom: `1px solid ${LINE}` }}>
            <span
              className="block h-2 w-2 shrink-0 rounded-[2px]"
              style={{
                background: lampColor,
                animation: running && view.phase !== "waiting" ? "ns-breathe 1.6s ease-in-out infinite" : undefined,
                transition: "background-color .2s",
              }}
            />
            <span className="truncate text-[13px] font-medium">{view.agent_name}</span>
            <span style={{ color: view.phase === "failed" ? ERR : MUTED }} className="shrink-0">
              {phaseLabel(view.phase)}
            </span>
            <span className="shrink-0 tabular-nums" style={{ color: FAINT }}>
              {formatElapsed(elapsed)}
            </span>
            <span className="flex-1" />
            <button
              type="button"
              onClick={() => void agentClose()}
              aria-label="关闭"
              className="inline-flex h-6 w-6 items-center justify-center rounded-md text-(--ap-quiet) transition-colors hover:bg-(--ap-chip-hover) hover:text-(--ap-ink)"
            >
              <X size={13} />
            </button>
          </div>

          <div ref={scrollRef} onScroll={onScroll} className="ns-agent-scroll min-h-0 flex-1 overflow-y-auto px-4">
            <div ref={contentRef}>
              {view.earlier.map((t, i) => (
                <EarlierTurn key={i} turn={t} />
              ))}
              {view.plan.length > 0 ? <Plan plan={view.plan} /> : null}
              <Bubble ref={bubbleRef} text={view.instruction} thumb={view.attention_thumb} />
              {view.dropped > 0 ? (
                <div className="pt-2 text-center text-[11px]" style={{ color: FAINT }}>
                  更早的 {view.dropped} 步已省略
                </div>
              ) : null}
              <div ref={replyRef} className="-mx-1 space-y-2 pt-2 pb-3">
                {items.map((it, idx) => {
                  const isLast = idx === items.length - 1;
                  switch (it.kind) {
                    case "text":
                      return (
                        <div key={it.key} className="px-1 py-0.5">
                          <LiveText text={it.text} />
                        </div>
                      );
                    case "thought":
                      return <Thought key={it.key} text={it.text} live={isLast && lastIsLiveThought} />;
                    case "image":
                      return (
                        <img
                          key={it.key}
                          src={`data:${it.mime};base64,${it.data}`}
                          alt=""
                          onLoad={kick}
                          className="ns-rise mx-1 max-h-56 max-w-[calc(100%-8px)] rounded-lg"
                          style={{ boxShadow: `0 0 0 1px ${LINE}` }}
                        />
                      );
                    default:
                      return <ToolGroup key={it.key} tools={it.tools} live={running && isLast} />;
                  }
                })}
                {showPulse ? (
                  <div className="ns-rise flex h-[26px] items-center gap-2 px-1">
                    <span className="block h-1.5 w-1.5 rounded-full" style={{ background: MUTED, animation: "ns-breathe 1.6s ease-in-out infinite" }} />
                    <span className="ns-shimmer text-[12px]">{view.phase === "starting" ? "正在连接" : phaseLabel(view.phase)}</span>
                  </div>
                ) : null}
                {view.error ? (
                  <div
                    className="ns-rise mx-1 rounded-lg px-3 py-2 text-[12px] leading-[18px]"
                    style={{ color: "var(--ap-err-ink)", background: "var(--ap-err-bg)", boxShadow: "inset 0 0 0 1px var(--ap-err-ring)" }}
                  >
                    {view.error}
                  </div>
                ) : null}
              </div>
            </div>
          </div>

          <div ref={footRef} className={docked ? "hidden" : "shrink-0"}>
            {ask ? (
              <div key="ask" className="ns-rise px-3 pt-1 pb-3" style={{ borderTop: `1px solid ${LINE}` }}>
                <pre
                  className="ns-agent-scroll mt-2 max-h-[104px] overflow-auto rounded-lg px-3 py-2 font-mono text-[11.5px] leading-[17px] whitespace-pre-wrap text-(--ap-btn-ink) select-text"
                  style={{ background: RAISED, boxShadow: `inset 0 0 0 1px ${LINE}`, overflowWrap: "anywhere" }}
                >
                  {ask.title}
                </pre>
                <div className="mt-2.5 flex items-center gap-1.5">
                  <button type="button" onClick={() => void agentCancel()} className={`${BTN} text-(--ap-muted) hover:text-(--ap-ink)`}>
                    取消任务
                  </button>
                  <span className="flex-1" />
                  {[...ask.options]
                    .sort((a, b) => Number(a.kind.startsWith("allow")) - Number(b.kind.startsWith("allow")))
                    .map((o) => (
                      <button
                        key={o.id}
                        type="button"
                        onClick={() => void agentAnswerPermission(ask.request_id, o.id)}
                        className={o.kind === "allow_once" ? BTN_ACCENT : BTN_QUIET}
                      >
                        {o.label}
                      </button>
                    ))}
                </div>
              </div>
            ) : (
              <div className="flex h-11 items-center justify-end gap-1.5 px-3" style={{ borderTop: `1px solid ${LINE}` }}>
                {running ? (
                  <button type="button" onClick={() => void agentCancel()} className={BTN_QUIET}>
                    取消
                  </button>
                ) : (
                  <>
                    {view.text.trim() ? (
                      <button type="button" onClick={() => void copy()} className={`${BTN_QUIET} ns-rise`}>
                        {copied ? "已复制" : "复制"}
                      </button>
                    ) : null}
                    <button type="button" onClick={() => void agentClose()} className={BTN_QUIET}>
                      关闭
                    </button>
                  </>
                )}
              </div>
            )}
          </div>
        </div>
      </div>
      <div
        ref={ghostRef}
        aria-hidden
        className="pointer-events-none fixed top-0 left-0 z-20"
        style={{ display: "none", transformOrigin: "0 0", willChange: "transform, opacity" }}
      />
    </>
  );
}
