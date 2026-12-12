import * as React from "react";
import { X } from "@phosphor-icons/react";
import {
  agentAnswerPermission,
  agentCancel,
  agentClose,
  copyText,
  openUrl,
  revealFile,
  setAgentPanelHeight,
} from "@/lib/tauri";
import { isFinished, phaseLabel, toolGlyph } from "@/lib/agentPanel";
import { parseBlocks, parseInline, type Block } from "@/lib/agentMarkdown";
import type { AgentView } from "@/lib/types";
import { ACC, ERR, INK } from "./capsuleParts";

const MUTED = "#8A8A90";
const FAINT = "#5E5E64";
const LINE = "rgba(255,255,255,.06)";
const BTN = "inline-flex h-7 items-center rounded-md px-2.5 text-[11.5px] font-medium transition-colors";
const BTN_QUIET = `${BTN} bg-[#1F1F23] text-[#E8E8E6] hover:bg-[#2A2A2F]`;
const BTN_ACCENT = `${BTN} bg-[#FF6A2B] text-[#111113] hover:bg-[#FF7D45]`;
/** Tallest the panel grows (CSS px); past it the reply scrolls. Matches the window limit. */
const PANEL_MAX = 504;

function Inline({ src }: { src: string }) {
  return (
    <>
      {parseInline(src).map((s, i) => {
        if (s.t === "text") return <React.Fragment key={i}>{s.v}</React.Fragment>;
        if (s.t === "bold") return <strong key={i} className="font-semibold">{s.v}</strong>;
        if (s.t === "code")
          return (
            <code key={i} className="rounded-[4px] bg-[#1F1F23] px-1 py-px font-mono text-[11.5px] text-[#E8E8E6]">
              {s.v}
            </code>
          );
        const file = s.href.startsWith("file:");
        const web = /^https?:/.test(s.href);
        return (
          <a
            key={i}
            href={s.href}
            title={file ? decodeURI(s.href.replace(/^file:\/\/\//, "")) : s.href}
            onClick={(e) => {
              e.preventDefault();
              if (file) void revealFile(s.href);
              else if (web) void openUrl(s.href);
            }}
            className="text-[#F2F2F0] underline decoration-[#5E5E64] underline-offset-[3px] transition-colors hover:decoration-[#FF6A2B]"
            style={{ overflowWrap: "anywhere" }}
          >
            {s.v}
          </a>
        );
      })}
    </>
  );
}

function Reply({ blocks }: { blocks: Block[] }) {
  return (
    <div className="space-y-2 py-2.5 text-[13px] leading-[20px] select-text" style={{ overflowWrap: "anywhere" }}>
      {blocks.map((b, i) => {
        switch (b.t) {
          case "h":
            return (
              <div key={i} className="pt-0.5 font-semibold">
                <Inline src={b.v} />
              </div>
            );
          case "ul":
          case "ol":
            return (
              <ul key={i} className="space-y-1">
                {b.items.map((it, j) => (
                  <li key={j} className="flex gap-2">
                    <span className="shrink-0 tabular-nums" style={{ color: MUTED, minWidth: b.t === "ol" ? 14 : 8 }}>
                      {b.t === "ol" ? `${j + 1}.` : "·"}
                    </span>
                    <span className="min-w-0">
                      <Inline src={it} />
                    </span>
                  </li>
                ))}
              </ul>
            );
          case "code":
            return (
              <pre
                key={i}
                className="ns-agent-scroll max-h-40 overflow-auto rounded-md bg-[#18181B] px-2.5 py-2 font-mono text-[11.5px] leading-[17px] text-[#D6D6D3]"
                style={{ boxShadow: `inset 0 0 0 1px ${LINE}` }}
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

/** The capsule while an agent works on a spoken task. */
export function AgentPanel({ view, visible }: { view: AgentView; visible: boolean }) {
  const finished = isFinished(view.phase);
  const running = !finished;
  const [copied, setCopied] = React.useState(false);
  const panelRef = React.useRef<HTMLDivElement>(null);
  const scrollRef = React.useRef<HTMLDivElement>(null);
  const stickRef = React.useRef(true);
  const blocks = React.useMemo(() => parseBlocks(view.text.trim()), [view.text]);
  const ask = view.permission;

  // The window fits the panel: report its height whenever it changes.
  React.useLayoutEffect(() => {
    const el = panelRef.current;
    if (!el) return;
    let last = 0;
    const report = () => {
      const h = Math.ceil(el.offsetHeight);
      if (h !== last) {
        last = h;
        void setAgentPanelHeight(h);
      }
    };
    report();
    const ro = new ResizeObserver(report);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Follow the reply as it streams, unless the user scrolled up to read.
  React.useLayoutEffect(() => {
    const el = scrollRef.current;
    if (el && stickRef.current) el.scrollTop = el.scrollHeight;
  }, [view.text, view.tools.length, view.plan, view.error, ask]);
  const onScroll = () => {
    const el = scrollRef.current;
    if (el) stickRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
  };

  const copy = async () => {
    await copyText(view.text.trim());
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1200);
  };

  const lampColor = view.phase === "failed" ? ERR : view.phase === "waiting" ? ACC : running ? INK : FAINT;
  const hasBody = view.plan.length > 0 || view.tools.length > 0 || blocks.length > 0 || !!view.error;

  return (
    <div
      ref={panelRef}
      className="flex w-[440px] max-w-[calc(100vw-24px)] min-h-0 flex-col overflow-hidden rounded-[14px] text-[12.5px]"
      style={{
        maxHeight: PANEL_MAX,
        background: "#111113",
        color: INK,
        boxShadow: "0 0 0 1px rgba(255,255,255,.07), 0 10px 22px -10px rgba(0,0,0,.55)",
        opacity: visible ? 1 : 0,
        transform: visible ? "translateY(0) scale(1)" : "translateY(10px) scale(.97)",
        transformOrigin: "50% 100%",
        transition: visible
          ? "opacity .16s ease-out, transform .42s cubic-bezier(.16,1,.3,1)"
          : "opacity .2s ease-in, transform .22s cubic-bezier(.4,0,1,1)",
        pointerEvents: visible ? undefined : "none",
      }}
    >
      <div className="flex h-10 shrink-0 items-center gap-2.5 pr-2 pl-4">
        <span
          className="block h-2 w-2 shrink-0 rounded-[2px]"
          style={{
            background: lampColor,
            animation: running && view.phase !== "waiting" ? "ns-breathe 1.6s ease-in-out infinite" : undefined,
            transition: "background-color .2s",
          }}
        />
        <span className="truncate font-medium">{view.agent_name}</span>
        <span style={{ color: view.phase === "failed" ? ERR : MUTED }} className="shrink-0">
          {phaseLabel(view.phase)}
        </span>
        <span className="flex-1" />
        <button
          type="button"
          onClick={() => void agentClose()}
          aria-label="关闭"
          className="inline-flex h-6 w-6 items-center justify-center rounded-md text-[#6E6E74] transition-colors hover:bg-[#222226] hover:text-[#F2F2F0]"
        >
          <X size={13} />
        </button>
      </div>

      <div className="line-clamp-2 shrink-0 px-4 pb-2.5 text-[12px] leading-[18px]" style={{ color: MUTED }} title={view.instruction}>
        {view.instruction}
      </div>

      {hasBody ? (
        <div
          ref={scrollRef}
          onScroll={onScroll}
          className="ns-agent-scroll min-h-0 flex-1 overflow-y-auto px-4"
          style={{ borderTop: `1px solid ${LINE}` }}
        >
          {view.plan.length > 0 ? (
            <ul className="space-y-0.5 pt-2.5">
              {view.plan.slice(0, 6).map((p, i) => (
                <li
                  key={i}
                  className="flex gap-2 text-[11.5px] leading-[18px]"
                  style={{ color: p.status === "completed" ? FAINT : MUTED }}
                >
                  <span className="w-3 shrink-0 text-center">{toolGlyph(p.status)}</span>
                  <span className={p.status === "completed" ? "truncate line-through decoration-[#3A3A3F]" : "truncate"}>
                    {p.content}
                  </span>
                </li>
              ))}
            </ul>
          ) : null}
          {view.tools.length > 0 ? (
            <ul className="space-y-0.5 pt-2.5">
              {view.tools.map((t) => (
                <li
                  key={t.id}
                  className="flex gap-2 text-[11.5px] leading-[19px]"
                  style={{ color: t.status === "failed" ? ERR : MUTED }}
                  title={t.title}
                >
                  <span
                    className="w-3 shrink-0 text-center"
                    style={{
                      color: t.status === "completed" ? INK : undefined,
                      animation: t.status === "in_progress" ? "ns-breathe 1.6s ease-in-out infinite" : undefined,
                    }}
                  >
                    {toolGlyph(t.status)}
                  </span>
                  <span className="truncate">{t.title}</span>
                </li>
              ))}
            </ul>
          ) : null}
          {blocks.length > 0 ? <Reply blocks={blocks} /> : <div className="h-2.5" />}
          {view.error ? (
            <div className="pb-2.5 text-[12px] leading-[18px]" style={{ color: ERR }}>
              {view.error}
            </div>
          ) : null}
        </div>
      ) : null}

      {ask ? (
        <div className="shrink-0 px-3 pt-1 pb-3" style={{ borderTop: `1px solid ${LINE}` }}>
          <pre
            className="ns-agent-scroll mt-2 max-h-[104px] overflow-auto rounded-lg bg-[#18181B] px-3 py-2 font-mono text-[11.5px] leading-[17px] whitespace-pre-wrap text-[#E8E8E6] select-text"
            style={{ boxShadow: `inset 0 0 0 1px ${LINE}`, overflowWrap: "anywhere" }}
          >
            {ask.title}
          </pre>
          <div className="mt-2.5 flex items-center gap-1.5">
            <button type="button" onClick={() => void agentCancel()} className={`${BTN} text-[#8A8A90] hover:text-[#F2F2F0]`}>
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
        <div className="flex h-11 shrink-0 items-center justify-end gap-1.5 px-3" style={{ borderTop: hasBody ? `1px solid ${LINE}` : undefined }}>
          {running ? (
            <button type="button" onClick={() => void agentCancel()} className={BTN_QUIET}>
              取消
            </button>
          ) : (
            <>
              {view.text.trim() ? (
                <button type="button" onClick={() => void copy()} className={BTN_QUIET}>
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
  );
}
