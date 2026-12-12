import * as React from "react";
import { X } from "@phosphor-icons/react";
import { agentAnswerPermission, agentCancel, agentClose, copyText } from "@/lib/tauri";
import { isFinished, phaseLabel, toolGlyph } from "@/lib/agentPanel";
import type { AgentView } from "@/lib/types";
import { ACC, ERR, INK } from "./capsuleParts";

const MUTED = "#8A8A90";
const FAINT = "#6E6E74";
const BTN = "inline-flex h-7 items-center rounded-md px-2.5 text-[11.5px] font-medium transition-colors";

/** The capsule while an agent works on a spoken task. */
export function AgentPanel({ view, visible }: { view: AgentView; visible: boolean }) {
  const finished = isFinished(view.phase);
  const running = !finished;
  const [copied, setCopied] = React.useState(false);
  const scrollRef = React.useRef<HTMLDivElement>(null);
  const stickRef = React.useRef(true);

  // Follow the reply as it streams, unless the user scrolled up to read.
  React.useLayoutEffect(() => {
    const el = scrollRef.current;
    if (el && stickRef.current) el.scrollTop = el.scrollHeight;
  }, [view.text, view.tools.length, view.permission]);
  const onScroll = () => {
    const el = scrollRef.current;
    if (el) stickRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
  };

  const copy = async () => {
    await copyText(view.text.trim());
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1200);
  };

  const lampColor = view.phase === "failed" ? ERR : view.phase === "waiting" ? ACC : running ? INK : MUTED;

  return (
    <div
      className="flex max-h-[calc(100vh-48px)] w-[416px] max-w-[calc(100vw-24px)] min-h-0 flex-col rounded-xl text-[12.5px]"
      style={{
        background: "#111113",
        color: INK,
        boxShadow: "0 0 0 1px rgba(255,255,255,.08), 0 16px 36px -14px rgba(0,0,0,.75)",
        opacity: visible ? 1 : 0,
        transform: visible ? "translateY(0) scale(1)" : "translateY(14px) scale(.96)",
        transition: visible
          ? "opacity .16s ease-out, transform .42s cubic-bezier(.16,1,.3,1)"
          : "opacity .2s ease-in, transform .22s cubic-bezier(.4,0,1,1)",
        pointerEvents: visible ? undefined : "none",
      }}
    >
      <div className="flex h-10 shrink-0 items-center gap-2.5 pl-3.5 pr-2">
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

      <div className="shrink-0 truncate px-3.5 pb-2 text-[12px]" style={{ color: MUTED }} title={view.instruction}>
        {view.instruction}
      </div>

      <div
        ref={scrollRef}
        onScroll={onScroll}
        className="ns-agent-scroll min-h-0 flex-1 overflow-y-auto px-3.5"
        style={{ borderTop: "1px solid rgba(255,255,255,.06)" }}
      >
        {view.plan.length > 0 ? (
          <ul className="space-y-0.5 pt-2">
            {view.plan.slice(0, 5).map((p, i) => (
              <li key={i} className="flex gap-2 text-[11.5px] leading-[18px]" style={{ color: p.status === "completed" ? FAINT : MUTED }}>
                <span className="w-3 shrink-0 text-center">{toolGlyph(p.status)}</span>
                <span className="truncate">{p.content}</span>
              </li>
            ))}
          </ul>
        ) : null}
        {view.tools.length > 0 ? (
          <ul className="space-y-0.5 pt-2">
            {view.tools.map((t) => (
              <li key={t.id} className="flex gap-2 text-[11.5px] leading-[20px]" style={{ color: t.status === "failed" ? ERR : MUTED }}>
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
        {view.text ? (
          <div className="py-2 text-[13px] leading-[19px] break-words whitespace-pre-wrap select-text">{view.text.trim()}</div>
        ) : null}
        {view.error ? (
          <div className="py-2 text-[12px] leading-[18px]" style={{ color: ERR }}>
            {view.error}
          </div>
        ) : null}
        <div className="h-2" />
      </div>

      {view.permission ? (
        <div className="shrink-0 px-3.5 pt-2 pb-1" style={{ borderTop: "1px solid rgba(255,255,255,.06)" }}>
          <div className="mb-2 truncate text-[12px]" title={view.permission.title}>
            {view.permission.title}
          </div>
          <div className="flex flex-wrap gap-1.5">
            {view.permission.options.map((o) => {
              const allow = o.kind.startsWith("allow");
              return (
                <button
                  key={o.id}
                  type="button"
                  onClick={() => void agentAnswerPermission(view.permission!.request_id, o.id)}
                  className={
                    allow
                      ? `${BTN} border border-[#FF6A2B]/70 text-[#FF6A2B] hover:border-[#FF6A2B] hover:bg-[#FF6A2B] hover:text-[#111113]`
                      : `${BTN} bg-[#222226] text-[#F2F2F0] hover:bg-[#2C2C31]`
                  }
                >
                  {o.label}
                </button>
              );
            })}
          </div>
        </div>
      ) : null}

      <div className="flex h-11 shrink-0 items-center justify-end gap-1.5 px-2.5">
        {running ? (
          <button type="button" onClick={() => void agentCancel()} className={`${BTN} bg-[#222226] text-[#F2F2F0] hover:bg-[#2C2C31]`}>
            取消
          </button>
        ) : (
          <>
            {view.text.trim() ? (
              <button type="button" onClick={() => void copy()} className={`${BTN} bg-[#222226] text-[#F2F2F0] hover:bg-[#2C2C31]`}>
                {copied ? "已复制" : "复制"}
              </button>
            ) : null}
            <button type="button" onClick={() => void agentClose()} className={`${BTN} bg-[#222226] text-[#F2F2F0] hover:bg-[#2C2C31]`}>
              关闭
            </button>
          </>
        )}
      </div>
    </div>
  );
}
