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
  const [agents, setAgents] = React.useState<AgentInfo[] | null>(null);
  const [preparing, setPreparing] = React.useState<string | null>(null);
  const [log, setLog] = React.useState("");
  const [errors, setErrors] = React.useState<Record<string, string>>({});
  const [size, setSize] = React.useState(0);
  const [adding, setAdding] = React.useState(false);

  const refreshSize = React.useCallback(() => {
    agentAdaptersSize().then(setSize).catch(() => {});
  }, []);

  React.useEffect(() => {
    listAgents().then(setAgents).catch(() => setAgents([]));
    refreshSize();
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
    try {
      setAgents(await removeAgentAdapter(id));
    } catch (e) {
      setError(id, String(e));
    }
    refreshSize();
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
      {visible.filter((a) => !compact || !a.disabled).map((a) => {
        const id = a.entry.id;
        const isReady = !a.disabled && a.status.state === "ready";
        const isDefault = isReady && config.default_agent === id;
        return (
          <div key={id} className="py-3">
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
                  <div className="mt-0.5 flex items-center gap-1.5 text-[11px] text-ink-3">
                    <span className={cn(isReady && "text-ink-2")}>{STATUS_TEXT[a.status.state]}</span>
                    {a.version ? <span className="truncate">· {a.version}</span> : null}
                  </div>
                ) : null}
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                {a.disabled ? (
                  <Button size="sm" variant="ghost" onClick={() => enable(id)}>
                    启用
                  </Button>
                ) : (
                  <>
                    {a.status.state === "adapter_missing" ? (
                      <Button size="sm" variant="outline" disabled={preparing !== null} onClick={() => void prepare(id)}>
                        {preparing === id ? "准备中…" : "准备"}
                      </Button>
                    ) : null}
                    {!compact && a.adapter_source === "neatsay" ? (
                      <Button size="sm" variant="ghost" disabled={preparing !== null} onClick={() => void removeAdapter(id)}>
                        删除适配器
                      </Button>
                    ) : null}
                    {!compact ? (
                      <Button size="sm" variant="ghost" disabled={preparing === id} onClick={() => disable(a)}>
                        {a.entry.builtin ? "停用" : "删除"}
                      </Button>
                    ) : null}
                  </>
                )}
              </div>
            </div>
            {preparing === id && log ? (
              <div className="mt-1.5 truncate pl-7 font-mono text-[10.5px] text-ink-4">{log}</div>
            ) : null}
            {errors[id] ? <div className="mt-1.5 pl-7 text-[11px] text-err">{errors[id]}</div> : null}
          </div>
        );
      })}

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
