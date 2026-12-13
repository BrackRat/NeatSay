import * as React from "react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import {
  agentAdaptersSize,
  clearAgentAdapters,
  listAgents,
  listenEvent,
  prepareAgentAdapter,
  removeAgentAdapter,
} from "@/lib/tauri";
import type { AgentEntry, AgentInfo, AppConfig } from "@/lib/types";
import { cn } from "@/lib/utils";
import { CaretRight, CircleNotch } from "@phosphor-icons/react";

/**
 * The last list seen, kept for the app's lifetime: detecting asks every agent's program
 * for its version, which takes seconds, so the list shows what it knew at once and
 * refreshes quietly.
 */
let lastAgents: AgentInfo[] | null = null;
let inFlight: Promise<AgentInfo[]> | null = null;

/**
 * Detects the agents and remembers the result. `shared` reuses a detection already
 * running (the one started at launch); after a config change it must start afresh.
 */
export function loadAgents(shared = true): Promise<AgentInfo[]> {
  if (shared && inFlight) return inFlight;
  const run = listAgents().then((list) => (lastAgents = list));
  inFlight = run.finally(() => {
    if (inFlight === guarded) inFlight = null;
  });
  const guarded = inFlight;
  return run;
}

/** A part of a row that settles in when it appears after the list did (keyed by what it shows). */
function Settle({ live, className, children }: { live: boolean; className: string; children: React.ReactNode }) {
  const [animate] = React.useState(live);
  return <div className={cn(animate && "ns-settle", className)}>{children}</div>;
}

interface AgentListProps {
  config: AppConfig;
  onSaveConfig: (next: AppConfig) => Promise<unknown>;
  /**
   * First run: only choosing and preparing. Hides disable/delete/adapter removal and
   * the custom-agent row, and choosing an agent also turns agent mode on.
   */
  compact?: boolean;
  /** Whether the default agent is ready, each time the list changes. */
  onDefaultReady?: (ready: boolean) => void;
}

const STATUS_TEXT: Record<AgentInfo["status"]["state"], string> = {
  ready: "可用",
  adapter_missing: "需要准备",
  needs_node: "需要 Node.js",
  missing: "未安装",
};

function formatSize(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024 / 1024).toFixed(1)} GB`;
  return `${Math.max(1, Math.round(bytes / 1024 / 1024))} MB`;
}

/** The detected agents as rows (for a `divide-y` card): status, default choice, 准备. */
export function AgentList({ config, onSaveConfig, compact = false, onDefaultReady }: AgentListProps) {
  const [agents, setAgentsState] = React.useState<AgentInfo[] | null>(lastAgents);
  const firstLoad = React.useRef(true);
  const setAgents = React.useCallback((list: AgentInfo[]) => {
    lastAgents = list;
    setAgentsState(list);
  }, []);
  const [preparing, setPreparing] = React.useState<string | null>(null);
  const [log, setLog] = React.useState("");
  /** Seconds since 准备 was pressed: npm says nothing until it is done. */
  const [elapsed, setElapsed] = React.useState(0);
  React.useEffect(() => {
    if (!preparing) return;
    setElapsed(0);
    const started = Date.now();
    const id = window.setInterval(() => setElapsed(Math.floor((Date.now() - started) / 1000)), 1000);
    return () => window.clearInterval(id);
  }, [preparing]);
  const [errors, setErrors] = React.useState<Record<string, string>>({});
  const [size, setSize] = React.useState(0);
  const [adding, setAdding] = React.useState(false);
  const [showOthers, setShowOthers] = React.useState(false);
  const [removing, setRemoving] = React.useState<string | null>(null);
  const busy = preparing !== null || removing !== null;
  /** Parts animate when they change, not when the list first appears. */
  const [settle, setSettle] = React.useState(false);
  React.useEffect(() => {
    const id = requestAnimationFrame(() => setSettle(true));
    return () => cancelAnimationFrame(id);
  }, []);

  const refreshSize = React.useCallback(() => {
    agentAdaptersSize().then(setSize).catch(() => {});
  }, []);

  React.useEffect(() => {
    // The first load may share the launch detection; a config change needs a new one.
    let current = true;
    loadAgents(firstLoad.current)
      .then((list) => current && setAgents(list))
      .catch(() => current && setAgentsState((cur) => cur ?? []));
    firstLoad.current = false;
    refreshSize();
    // A later config change supersedes this detection's result.
    return () => {
      current = false;
    };
  }, [refreshSize, config.custom_agents, config.disabled_agents]);

  React.useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listenEvent<{ id: string; line: string }>("agent-prepare-log", (p) => {
      if (p.line.trim()) setLog(p.line.trim());
    }).then((u) => (unlisten = u));
    return () => unlisten?.();
  }, []);

  const visible = agents ?? [];
  const ready = visible.filter((a) => !a.disabled && a.status.state === "ready");
  const defaultReady = ready.some((a) => a.entry.id === config.default_agent);

  React.useEffect(() => {
    onDefaultReady?.(defaultReady);
  }, [defaultReady, onDefaultReady]);

  /** Makes `id` the default agent; on first run this also turns agent mode on. */
  const choose = (id: string) =>
    onSaveConfig({ ...config, default_agent: id, ...(compact ? { agent_mode: true } : {}) });

  const setError = (id: string, message: string | null) =>
    setErrors((prev) => {
      const next = { ...prev };
      if (message) next[id] = message;
      else delete next[id];
      return next;
    });

  const prepare = async (id: string) => {
    setPreparing(id);
    setLog("");
    setError(id, null);
    try {
      const list = await prepareAgentAdapter(id);
      setAgents(list);
      if (!config.default_agent || !defaultReady) {
        await choose(id);
      }
    } catch (e) {
      setError(id, String(e));
    } finally {
      setPreparing(null);
      refreshSize();
    }
  };

  const removeAdapter = async (id: string) => {
    setRemoving(id);
    setError(id, null);
    // Held long enough to be seen: deleting a small adapter can take a blink.
    const shown = new Promise((r) => setTimeout(r, 600));
    try {
      const [list] = await Promise.all([removeAgentAdapter(id), shown]);
      setAgents(list);
    } catch (e) {
      setError(id, String(e));
    } finally {
      setRemoving(null);
      refreshSize();
    }
  };

  const disable = (a: AgentInfo) => {
    if (a.entry.builtin) {
      void onSaveConfig({
        ...config,
        disabled_agents: [...config.disabled_agents, a.entry.id],
        default_agent: config.default_agent === a.entry.id ? null : config.default_agent,
      });
    } else {
      void onSaveConfig({
        ...config,
        custom_agents: config.custom_agents.filter((c) => c.id !== a.entry.id),
        default_agent: config.default_agent === a.entry.id ? null : config.default_agent,
      });
    }
  };

  const enable = (id: string) =>
    void onSaveConfig({ ...config, disabled_agents: config.disabled_agents.filter((d) => d !== id) });

  const addCustom = async (entry: AgentEntry) => {
    await onSaveConfig({ ...config, custom_agents: [...config.custom_agents, entry] });
    setAdding(false);
  };

  return (
    <>
      {agents === null
        ? // Detecting asks each agent's program for its version, which can take a few seconds.
          [0.55, 0.4, 0.48].map((w, i) => (
            <div key={i} className="flex items-center gap-3 py-3" aria-hidden>
              <span className="h-4 w-4 shrink-0 animate-pulse rounded-full bg-mod-2" />
              <div className="flex-1 space-y-1.5">
                <div className="h-3 animate-pulse rounded bg-mod-2" style={{ width: `${w * 100}%` }} />
                <div className="h-2.5 w-1/4 animate-pulse rounded bg-mod-2" />
              </div>
            </div>
          ))
        : null}
      {(() => {
      const row = (a: AgentInfo) => {
        const id = a.entry.id;
        const isReady = !a.disabled && a.status.state === "ready";
        const isDefault = isReady && config.default_agent === id;
        return (
          <div key={id} className="py-2.5">
            <div className="flex items-center gap-3">
              <button
                type="button"
                role="radio"
                aria-checked={isDefault}
                aria-label={`默认使用 ${a.entry.name}`}
                disabled={!isReady}
                onClick={() => void choose(id)}
                className={cn(
                  "grid h-4 w-4 shrink-0 place-items-center rounded-full border transition-colors",
                  isDefault ? "border-acc" : "border-line-2",
                  !isReady && "opacity-35"
                )}
              >
                {isDefault ? <span className="block h-2 w-2 rounded-full bg-acc" /> : null}
              </button>
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span className={cn("truncate text-xs font-medium", a.disabled ? "text-ink-4" : "text-foreground")}>
                    {a.entry.name}
                  </span>
                  {a.entry.experimental ? <Badge>实验性</Badge> : null}
                  {!a.entry.builtin ? <Badge>自定义</Badge> : null}
                </div>
                {!a.disabled ? (
                  <Settle
                    key={`${a.status.state}-${preparing === id}-${removing === id}`}
                    live={settle}
                    className="mt-0.5 flex items-center gap-1.5 text-[11px] text-ink-3"
                  >
                    {preparing === id ? (
                      <span className="text-acc tabular-nums">正在安装适配器 · {elapsed} 秒</span>
                    ) : removing === id ? (
                      <span className="text-ink-2">正在删除适配器</span>
                    ) : (
                      <>
                        <span className={cn(isReady && "text-ink-2")}>{STATUS_TEXT[a.status.state]}</span>
                        {a.version ? <span className="truncate">· {a.version}</span> : null}
                      </>
                    )}
                  </Settle>
                ) : null}
              </div>
              <Settle
                key={`${a.disabled}-${a.status.state}-${a.adapter_source}`}
                live={settle}
                className="flex shrink-0 items-center gap-1.5"
              >
                {a.disabled ? (
                  <Button size="sm" variant="ghost" onClick={() => enable(id)}>
                    启用
                  </Button>
                ) : (
                  <>
                    {a.status.state === "adapter_missing" ? (
                      <Button size="sm" variant="outline" disabled={busy} onClick={() => void prepare(id)}>
                        {preparing === id ? (
                          <>
                            <CircleNotch size={12} className="animate-spin" />
                            准备中
                          </>
                        ) : (
                          "准备"
                        )}
                      </Button>
                    ) : null}
                    {!compact && a.adapter_source === "neatsay" ? (
                      <Button size="sm" variant="ghost" disabled={busy} onClick={() => void removeAdapter(id)}>
                        {removing === id ? (
                          <>
                            <CircleNotch size={12} className="animate-spin" />
                            删除中
                          </>
                        ) : (
                          "删除适配器"
                        )}
                      </Button>
                    ) : null}
                    {!compact ? (
                      <Button size="sm" variant="ghost" disabled={preparing === id || removing === id} onClick={() => disable(a)}>
                        {a.entry.builtin ? "停用" : "删除"}
                      </Button>
                    ) : null}
                  </>
                )}
              </Settle>
            </div>
            {preparing === id || removing === id ? (
              <div className="ns-settle mt-2 ml-7 h-[3px] overflow-hidden rounded-full bg-mod-2">
                <div className="h-full w-2/5 rounded-full bg-acc" style={{ animation: "ns-indeterminate 1.4s ease-in-out infinite" }} />
              </div>
            ) : null}
            {preparing === id && log ? (
              <div className="mt-1.5 truncate pl-7 font-mono text-[10.5px] text-ink-4">{log}</div>
            ) : null}
            {errors[id] ? <div className="mt-1.5 pl-7 text-[11px] text-err">{errors[id]}</div> : null}
          </div>
        );
      };
      const listed = visible.filter((a) => !compact || !a.disabled);
      // Agents that can't be used here (not installed, or turned off) fold into one line.
      const usable = listed.filter((a) => !a.disabled && a.status.state !== "missing");
      const others = listed.filter((a) => !usable.includes(a));
      return (
        <>
          {usable.map(row)}
          {others.length ? (
            <div>
              <button
                type="button"
                aria-expanded={showOthers}
                onClick={() => setShowOthers((v) => !v)}
                className="flex w-full items-center gap-3 py-2.5 text-left"
              >
                <CaretRight
                  size={12}
                  className={cn("mx-0.5 shrink-0 text-ink-3 transition-transform", showOthers && "rotate-90")}
                />
                <span className="min-w-0 flex-1 truncate text-[11px] text-ink-3">
                  未安装或已停用 · {others.map((a) => a.entry.name).join("、")}
                </span>
              </button>
              <div
                className="grid transition-[grid-template-rows] duration-300 ease-out"
                style={{ gridTemplateRows: showOthers ? "1fr" : "0fr" }}
                inert={!showOthers}
              >
                <div className="overflow-hidden">
                  <div
                    className="divide-y divide-border/70 border-t border-border/70 transition-opacity duration-300"
                    style={{ opacity: showOthers ? 1 : 0 }}
                  >
                    {others.map(row)}
                  </div>
                </div>
              </div>
            </div>
          ) : null}
        </>
      );
      })()}

      {compact ? null : adding ? (
        <CustomAgentForm existing={visible.map((a) => a.entry.id)} onAdd={addCustom} onCancel={() => setAdding(false)} />
      ) : (
        <div className="flex items-center justify-between gap-4 py-3">
          <Button size="sm" variant="ghost" className="-ml-2.5" onClick={() => setAdding(true)}>
            添加 ACP 命令
          </Button>
          {size > 0 ? (
            <div className="flex items-center gap-2 text-[11px] text-ink-3">
              <span>适配器 {formatSize(size)}</span>
              <Button
                size="sm"
                variant="ghost"
                disabled={preparing !== null}
                onClick={() =>
                  void clearAgentAdapters()
                    .then(setAgents)
                    .finally(refreshSize)
                }
              >
                清除
              </Button>
            </div>
          ) : null}
        </div>
      )}
    </>
  );
}

function CustomAgentForm({
  existing,
  onAdd,
  onCancel,
}: {
  existing: string[];
  onAdd: (entry: AgentEntry) => Promise<void>;
  onCancel: () => void;
}) {
  const [name, setName] = React.useState("");
  const [program, setProgram] = React.useState("");
  const [args, setArgs] = React.useState("");
  const valid = name.trim() !== "" && program.trim() !== "";

  const submit = () => {
    if (!valid) return;
    const base = `custom-${name.trim().toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "agent"}`;
    let id = base;
    for (let n = 2; existing.includes(id); n++) id = `${base}-${n}`;
    void onAdd({
      id,
      name: name.trim(),
      launch: {
        kind: "command",
        program: program.trim(),
        args: args.split("\n").map((s) => s.trim()).filter(Boolean),
      },
    });
  };

  return (
    <div className="space-y-2.5 py-3.5">
      <div className="grid grid-cols-[72px_1fr] items-center gap-x-3 gap-y-2.5">
        <label className="text-xs text-ink-2" htmlFor="agent-name">名称</label>
        <Input id="agent-name" value={name} onChange={(e) => setName(e.target.value)} />
        <label className="text-xs text-ink-2" htmlFor="agent-program">命令</label>
        <Input id="agent-program" value={program} onChange={(e) => setProgram(e.target.value)} placeholder="opencode" />
        <label className="self-start pt-2 text-xs text-ink-2" htmlFor="agent-args">参数</label>
        <Textarea id="agent-args" value={args} onChange={(e) => setArgs(e.target.value)} placeholder="acp" className="min-h-[64px] font-mono text-[12px]" />
      </div>
      <div className="flex justify-end gap-1.5">
        <Button size="sm" variant="ghost" onClick={onCancel}>
          取消
        </Button>
        <Button size="sm" variant="default" disabled={!valid} onClick={submit}>
          添加
        </Button>
      </div>
    </div>
  );
}
