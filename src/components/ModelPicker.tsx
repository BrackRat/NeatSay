import * as React from "react";
import { Popover as BasePopover } from "@base-ui/react/popover";
import {
  ArrowsClockwise,
  CaretUpDown,
  Check,
  MagnifyingGlass,
} from "@phosphor-icons/react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { fetchProviderModels } from "@/lib/tauri";
import type { AppConfig, ProviderId } from "@/lib/types";
import { cn } from "@/lib/utils";

interface ModelPickerProps {
  label: string;
  config: AppConfig;
  provider: ProviderId;
  role: "asr" | "llm";
  value: string | null | undefined;
  defaultModel: string;
  models: string[];
  onModelsFetched: (models: string[]) => void;
  onChange: (nextModel: string | null) => void;
}

export function ModelPicker({
  label,
  config,
  provider,
  role,
  value,
  defaultModel,
  models,
  onModelsFetched,
  onChange,
}: ModelPickerProps) {
  const [open, setOpen] = React.useState(false);
  const [query, setQuery] = React.useState("");
  const [loading, setLoading] = React.useState(false);

  const hasKey = Boolean(config.credentials[provider]?.api_key?.trim());

  const handleFetch = async (silent = false) => {
    if (!hasKey) {
      if (!silent) toast.info("请先填写 API Key 再拉取模型列表");
      return;
    }
    setLoading(true);
    try {
      const list = await fetchProviderModels(config, provider, role);
      onModelsFetched(list);
      if (!silent) toast.success(`已拉取 ${list.length} 个可用模型`);
    } catch (err) {
      if (!silent) {
        toast.error(err instanceof Error ? err.message : String(err));
      }
    } finally {
      setLoading(false);
    }
  };

  React.useEffect(() => {
    if (open && models.length === 0 && hasKey && !loading) {
      handleFetch(true);
    }
  }, [open, models.length, hasKey]);

  const filtered = React.useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return models;
    return models.filter((m) => m.toLowerCase().includes(q));
  }, [models, query]);

  const exactInList =
    query.trim() !== "" &&
    models.some((m) => m.toLowerCase() === query.trim().toLowerCase());

  const displayLabel = value?.trim()
    ? value.trim()
    : defaultModel
      ? `默认推荐 · ${defaultModel}`
      : "选择或输入模型名";

  return (
    <div className="space-y-1.5">
      <div className="flex items-center justify-between gap-2">
        <span className="text-[11px] font-medium text-muted-foreground">
          {label}
        </span>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => handleFetch(false)}
          disabled={loading}
          className="h-6 px-2 text-[11px]"
        >
          <ArrowsClockwise
            size={12}
            className={cn(loading && "animate-spin")}
          />
          {loading ? "拉取中" : "拉取列表"}
        </Button>
      </div>

      <BasePopover.Root
        open={open}
        onOpenChange={setOpen}
        onOpenChangeComplete={(isOpen) => {
          if (!isOpen) setQuery("");
        }}
      >
        <BasePopover.Trigger className="group flex h-9 w-full cursor-default items-center justify-between gap-2 rounded-lg border border-line-2/85 bg-mod px-3 text-left text-xs text-ink select-none shadow-[0_1px_2px_rgba(20,21,23,0.04),inset_0_1px_0_rgba(255,255,255,0.65)] hover:border-line-2 hover:bg-mod-2/55 data-[popup-open]:border-line-2 data-[popup-open]:bg-mod-2/70 data-[popup-open]:shadow-[inset_0_1px_2px_rgba(20,21,23,0.05)] dark:border-line-2/70 dark:bg-mod-2/60 dark:shadow-[0_1px_2px_rgba(0,0,0,0.28),inset_0_1px_0_rgba(255,255,255,0.04)] dark:hover:border-line-2 dark:hover:bg-mod-2 dark:data-[popup-open]:border-line-2 dark:data-[popup-open]:bg-bg/80 dark:data-[popup-open]:shadow-[inset_0_1px_2px_rgba(0,0,0,0.45)] transition-[background-color,border-color,box-shadow,scale] duration-150 active:scale-[0.99] motion-reduce:active:scale-100 focus-visible:border-acc/70 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-acc/25">
          <span
            className={cn(
              "truncate font-mono",
              !value?.trim() && "text-muted-foreground"
            )}
          >
            {displayLabel}
          </span>
          <CaretUpDown size={13} className="shrink-0 text-muted-foreground" />
        </BasePopover.Trigger>

        <BasePopover.Portal>
          <BasePopover.Positioner sideOffset={6} align="start" className="z-50">
            <BasePopover.Popup className="ns-popup w-[var(--anchor-width)] min-w-[270px] rounded-xl border border-line/90 bg-mod/95 p-2 text-ink backdrop-blur-xl shadow-[0_10px_28px_-6px_rgba(20,21,23,0.14),0_2px_6px_-1px_rgba(20,21,23,0.06),inset_0_1px_0_rgba(255,255,255,0.85)] dark:border-line-2/75 dark:bg-[#1C1C20]/95 dark:shadow-[0_18px_40px_-10px_rgba(0,0,0,0.72),0_2px_8px_rgba(0,0,0,0.45),inset_0_1px_0_rgba(255,255,255,0.08)] outline-none">
              <div className="relative">
                <MagnifyingGlass
                  size={13}
                  className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-muted-foreground"
                />
                <Input
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder="搜索模型或直接输入模型 ID…"
                  className="h-8 pl-8 font-mono text-xs"
                  autoFocus
                />
              </div>

              <div className="mt-1.5 max-h-56 overflow-y-auto space-y-0.5 pr-0.5">
                {defaultModel ? (
                  <button
                    type="button"
                    onClick={() => {
                      onChange(null);
                      setOpen(false);
                    }}
                    className="flex w-full cursor-default items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs transition-colors hover:bg-accent"
                  >
                    <span className="truncate">
                      <span className="font-medium text-foreground">
                        恢复默认推荐
                      </span>
                      <span className="ml-1.5 font-mono text-[11px] text-muted-foreground">
                        {defaultModel}
                      </span>
                    </span>
                    {!value?.trim() ? (
                      <Check size={13} className="shrink-0 text-brand" />
                    ) : null}
                  </button>
                ) : null}

                {query.trim() && !exactInList ? (
                  <button
                    type="button"
                    onClick={() => {
                      onChange(query.trim());
                      setOpen(false);
                    }}
                    className="flex w-full cursor-default items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs text-acc transition-colors hover:bg-line"
                  >
                    <span className="truncate font-mono">
                      使用自定义：{query.trim()}
                    </span>
                  </button>
                ) : null}

                {filtered.map((id) => {
                  const selected = value?.trim() === id;
                  return (
                    <button
                      key={id}
                      type="button"
                      onClick={() => {
                        onChange(id);
                        setOpen(false);
                      }}
                      className={cn(
                        "flex w-full cursor-default items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left font-mono text-[11.5px] transition-colors hover:bg-accent",
                        selected && "bg-accent/70 font-medium text-foreground"
                      )}
                    >
                      <span className="truncate">{id}</span>
                      {selected ? (
                        <Check size={13} className="shrink-0 text-brand" />
                      ) : null}
                    </button>
                  );
                })}

                {filtered.length === 0 && !loading && !query.trim() ? (
                  <div className="px-2.5 py-3 text-center text-[11px] text-muted-foreground">
                    {hasKey
                      ? "点击右上角「拉取列表」获取服务端模型，或在上方输入模型名"
                      : "填写 API Key 后即可自动拉取模型列表"}
                  </div>
                ) : null}
              </div>
            </BasePopover.Popup>
          </BasePopover.Positioner>
        </BasePopover.Portal>
      </BasePopover.Root>
    </div>
  );
}
