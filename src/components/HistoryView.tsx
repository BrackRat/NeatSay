import * as React from "react";
import { AppIcon, useAppIcons } from "@/components/AppIcon";
import {
  ArrowClockwise,
  ChatCircleDots,
  Copy,
  MagnifyingGlass,
  Microphone,
  PencilSimpleLine,
  Sparkle,
  Trash,
  WarningCircle,
  X,
} from "@phosphor-icons/react";
import { toast } from "sonner";
import { ProviderIcon } from "@/components/ProviderIcon";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { MenuContent, MenuItem, MenuRoot, MenuTrigger } from "@/components/ui/menu";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { SimpleTooltip } from "@/components/ui/tooltip";
import {
  filterIndexedHistory,
  indexHistoryItems,
  parseSearchTokens,
  splitHighlightSegments,
  type HistoryFilterMode,
  type IndexedHistoryItem,
} from "@/lib/historyFilter";
import { ALL_PROVIDER_LABELS } from "@/lib/providers";
import { styleName } from "@/lib/styleLibrary";
import { retryAndCopy } from "@/lib/historyRetry";
import { copyText } from "@/lib/tauri";
import type { AppConfig, HistoryItem, PolishStyle, StyleDef } from "@/lib/types";
import { cn } from "@/lib/utils";

const PAGE_SIZE = 40;
const FOLD_ROW_THRESHOLD = 8;

interface HistoryViewProps {
  active?: boolean;
  config: AppConfig;
  history: HistoryItem[];
  onDeleteItem: (id: string) => Promise<void>;
  onRepolishItem: (id: string, style: PolishStyle) => Promise<void>;
  onRetryItem: (id: string) => Promise<string>;
}

function HighlightText({
  text,
  tokens,
}: {
  text: string;
  tokens: readonly string[];
}) {
  if (tokens.length === 0) return <>{text}</>;
  const segments = splitHighlightSegments(text, tokens);
  return (
    <>
      {segments.map((seg, i) =>
        seg.hit ? (
          <mark
            key={i}
            className="rounded-[2px] bg-acc/20 px-[1px] text-ink"
          >
            {seg.text}
          </mark>
        ) : (
          <React.Fragment key={i}>{seg.text}</React.Fragment>
        )
      )}
    </>
  );
}

interface HistoryRowProps {
  entry: IndexedHistoryItem;
  isFirstInDay: boolean;
  isTodayGroup: boolean;
  deferRender: boolean;
  tokens: readonly string[];
  expanded: boolean;
  isRepolishing: boolean;
  isRetrying: boolean;
  retryBusy: boolean;
  onToggleDiff: (id: string) => void;
  onCopy: (text: string) => void;
  onRepolish: (id: string, style: PolishStyle) => void;
  styles: StyleDef[];
  /** App icons by exe. */
  appIcons: Record<string, string>;
  onRetry: (id: string) => void;
  onDelete: (id: string) => void;
}

const HistoryRow = React.memo(function HistoryRow({
  entry,
  isFirstInDay,
  isTodayGroup,
  deferRender,
  tokens,
  expanded,
  isRepolishing,
  isRetrying,
  retryBusy,
  onToggleDiff,
  onCopy,
  onRepolish,
  styles,
  appIcons,
  onRetry,
  onDelete,
}: HistoryRowProps) {
  const { item, timeText, durationText, charCount, hasDiff, rawSearchText } = entry;
  const isFailed = item.status === "failed";
  const isRewrite = item.rewrite_source != null;
  // An agent task: nothing to retry or restyle (no audio, the reply is the agent's).
  const isAgent = item.agent != null;
  const before = item.rewrite_source ?? item.raw_text;
  const rawMatched =
    tokens.length > 0 && tokens.some((t) => rawSearchText.includes(t));
  const showDiff = expanded || rawMatched;

  return (
    <article
      className={cn(
        "group grid grid-cols-[52px_minmax(0,1fr)_auto] gap-3 py-3.5",
        !isFirstInDay && "border-t border-line",
        deferRender && "ns-history-deferred"
      )}
    >
      <div className="pt-px font-mono text-[11px] leading-5">
        <div
          className={
            isFailed
              ? "text-err"
              : isFirstInDay && isTodayGroup
                ? "text-acc"
                : "text-ink-3"
          }
        >
          {timeText}
        </div>
        <div className="text-ink-4">{durationText}</div>
      </div>

      <div className="min-w-0">
        {isFailed ? (
          <>
            <p className="flex items-center gap-1.5 text-[13px] leading-5 text-ink">
              <WarningCircle size={16} className="shrink-0 text-err" />
              {item.error_message || "处理过程中遇到网络或接口异常"}
            </p>
            {isAgent ? null : (
              <p className="mt-1 text-xs text-ink-3">
                {item.audio_file ? "录音已保留在本机，可以重新整理。" : "可以重新整理。"}
              </p>
            )}
            {item.raw_text?.trim() ? (
              <p className="mt-2 text-[13px] leading-relaxed text-ink-2">
                <span className="mr-1.5 text-xs text-ink-3">已识别：</span>
                <span className="cursor-text select-text">
                  <HighlightText text={item.raw_text} tokens={tokens} />
                </span>
              </p>
            ) : null}
          </>
        ) : isAgent ? (
          <>
            <p className="cursor-text select-text whitespace-pre-wrap text-[13px] leading-5 text-ink">
              <HighlightText text={item.raw_text} tokens={tokens} />
            </p>
            {item.polished_text.trim() ? (
              <button
                type="button"
                aria-label={expanded ? "收起回复" : "展开回复"}
                onClick={() => onToggleDiff(item.id)}
                className={cn(
                  "mt-1 flex w-full cursor-default items-start gap-1.5 text-left text-xs leading-relaxed text-ink-2",
                )}
              >
                <ChatCircleDots size={12} className="mt-[3px] shrink-0 text-ink-3" />
                <span className={cn("min-w-0 whitespace-pre-wrap select-text", !showDiff && "line-clamp-2")}>
                  <HighlightText text={item.polished_text} tokens={tokens} />
                </span>
              </button>
            ) : null}
          </>
        ) : (
          <>
            <p className="cursor-text select-text whitespace-pre-wrap text-[13px] leading-5 text-ink">
              <HighlightText text={item.polished_text} tokens={tokens} />
            </p>
            {isRewrite && item.raw_text.trim() ? (
              <p className="mt-1 flex items-start gap-1 text-xs leading-relaxed text-ink-2">
                <PencilSimpleLine size={12} className="mt-[3px] shrink-0 text-ink-3" />
                <span className="min-w-0 cursor-text select-text">
                  <HighlightText text={item.raw_text} tokens={tokens} />
                </span>
              </p>
            ) : null}
            {hasDiff ? (
              <button
                type="button"
                aria-label={showDiff ? "收起原文" : "展开原文"}
                onClick={() => onToggleDiff(item.id)}
                className={cn(
                  "mt-1 block w-full cursor-default text-left text-xs leading-relaxed text-ink-3 line-through decoration-ink-4",
                  !showDiff && "line-clamp-1"
                )}
              >
                <HighlightText text={before} tokens={tokens} />
              </button>
            ) : null}
          </>
        )}

        <div className="mt-2.5 flex flex-wrap items-center gap-1">
          <Badge variant="neutral">
            <ProviderIcon provider={item.provider} size={11} framed={false} />
            {ALL_PROVIDER_LABELS[item.provider]}
          </Badge>
          {item.agent ? (
            <>
              <Badge variant="neutral">
                <ChatCircleDots size={11} />
                {item.agent.agent_name}
              </Badge>
              {item.agent.outcome === "cancelled" ? <Badge variant="neutral">已取消</Badge> : null}
            </>
          ) : isRewrite ? (
            <Badge variant="neutral">修改</Badge>
          ) : isFailed ? null : (
            <Badge variant="neutral">{item.style_name ?? styleName(styles, item.style)}</Badge>
          )}
          {item.app_name ? (
            item.app_exe && appIcons[item.app_exe] ? (
              <SimpleTooltip content={item.app_name}>
                <span className="ml-0.5 inline-flex items-center">
                  <AppIcon src={appIcons[item.app_exe]} name={item.app_name} size={13} className="rounded-[3px]" />
                </span>
              </SimpleTooltip>
            ) : (
              <span className="ml-0.5 text-[11px] text-muted-foreground">{item.app_name}</span>
            )
          ) : null}

          <div className="ml-auto flex items-center gap-0.5 opacity-0 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
            {isFailed ? (
              <>
                {item.raw_text?.trim() ? (
                  <Button variant="ghost" size="sm" onClick={() => onCopy(item.raw_text)}>
                    <Copy size={14} />
                    复制原文
                  </Button>
                ) : null}
                {isAgent ? null : (
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={retryBusy}
                    onClick={() => onRetry(item.id)}
                  >
                    <ArrowClockwise
                      size={14}
                      className={isRetrying ? "animate-spin" : undefined}
                    />
                    {isRetrying ? "重试中" : "重新整理"}
                  </Button>
                )}
              </>
            ) : (
              <>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => onCopy(item.polished_text)}
                >
                  <Copy size={14} />
                  复制
                </Button>
                {isRewrite || isAgent ? null : (
                  <MenuRoot>
                    <MenuTrigger
                      disabled={isRepolishing}
                      className="inline-flex h-7 cursor-default items-center gap-1.5 rounded-[5px] px-2.5 text-xs font-medium text-ink-2 transition-colors hover:bg-mod-2 hover:text-ink disabled:opacity-45"
                    >
                      <Sparkle size={14} />
                      {isRepolishing ? "整理中" : "换风格"}
                    </MenuTrigger>
                    <MenuContent>
                      {styles.map(({ id: style }) => (
                        <MenuItem
                          key={style}
                          onClick={() => onRepolish(item.id, style)}
                        >
                          {styleName(styles, style)}
                        </MenuItem>
                      ))}
                    </MenuContent>
                  </MenuRoot>
                )}
              </>
            )}
            <Button
              variant="ghost"
              size="sm"
              aria-label="删除此条记录"
              onClick={() => onDelete(item.id)}
              className="w-7 px-0 hover:text-err"
            >
              <Trash size={14} />
            </Button>
          </div>
        </div>
      </div>

      <div className="pt-px font-mono text-[10.5px] leading-5 text-ink-3">
        {charCount}
        <span className="ml-1 font-sans text-[11px]">字</span>
      </div>
    </article>
  );
});

export function HistoryView({
  active = true,
  config,
  history,
  onDeleteItem,
  onRepolishItem,
  onRetryItem,
}: HistoryViewProps) {
  const searchRef = React.useRef<HTMLInputElement>(null);
  const appIcons = useAppIcons(history.map((i) => i.app_exe));
  const sentinelRef = React.useRef<HTMLDivElement>(null);

  const [query, setQuery] = React.useState("");
  const [filter, setFilter] = React.useState<HistoryFilterMode>("all");
  const [visibleCount, setVisibleCount] = React.useState(PAGE_SIZE);
  const [expandedDiff, setExpandedDiff] = React.useState<Record<string, boolean>>({});
  const [repolishingId, setRepolishingId] = React.useState<string | null>(null);
  const [retryingId, setRetryingId] = React.useState<string | null>(null);

  const deferredQuery = React.useDeferredValue(query);
  const tokens = React.useMemo(() => parseSearchTokens(deferredQuery), [deferredQuery]);

  const indexed = React.useMemo(() => indexHistoryItems(history), [history]);
  const failedCount = React.useMemo(
    () => indexed.reduce((acc, e) => acc + (e.item.status === "failed" ? 1 : 0), 0),
    [indexed]
  );

  // If the last failed item was deleted/retried while filtering failed, return to "all".
  React.useEffect(() => {
    if (filter === "failed" && failedCount === 0) {
      setFilter("all");
    }
  }, [filter, failedCount]);

  // Reset pagination when search or filter changes.
  React.useEffect(() => {
    setVisibleCount(PAGE_SIZE);
  }, [deferredQuery, filter]);

  // Ctrl+F focuses the search input inside HistoryView.
  React.useEffect(() => {
    if (!active) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active]);

  const filtered = React.useMemo(
    () => filterIndexedHistory(indexed, tokens, filter),
    [indexed, tokens, filter]
  );

  const hasMore = visibleCount < filtered.length;

  React.useEffect(() => {
    const el = sentinelRef.current;
    if (!el || !hasMore) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          setVisibleCount((c) => Math.min(filtered.length, c + PAGE_SIZE));
        }
      },
      { rootMargin: "240px 0px" }
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, [hasMore, filtered.length]);

  const { grouped, dayTotals } = React.useMemo(() => {
    const totals = new Map<string, number>();
    for (const entry of filtered) {
      totals.set(entry.dayKey, (totals.get(entry.dayKey) ?? 0) + 1);
    }
    const slice = filtered.slice(0, visibleCount);
    const groups: { dayKey: string; dayLabel: string; entries: { entry: IndexedHistoryItem; globalIdx: number }[] }[] = [];
    const byKey = new Map<string, number>();

    for (let i = 0; i < slice.length; i++) {
      const entry = slice[i];
      let groupIdx = byKey.get(entry.dayKey);
      if (groupIdx === undefined) {
        groupIdx = groups.length;
        byKey.set(entry.dayKey, groupIdx);
        groups.push({ dayKey: entry.dayKey, dayLabel: entry.dayLabel, entries: [] });
      }
      groups[groupIdx].entries.push({ entry, globalIdx: i });
    }
    return { grouped: groups, dayTotals: totals };
  }, [filtered, visibleCount]);

  const handleToggleDiff = React.useCallback((id: string) => {
    setExpandedDiff((prev) => ({ ...prev, [id]: !prev[id] }));
  }, []);

  const handleCopy = React.useCallback(async (text: string) => {
    try {
      await copyText(text);
      toast.success("已复制到剪贴板");
    } catch {
      toast.error("复制失败");
    }
  }, []);

  const handleRepolish = React.useCallback(
    async (id: string, style: PolishStyle) => {
      setRepolishingId(id);
      try {
        await onRepolishItem(id, style);
        toast.success(`已按「${styleName(config.styles, style)}」重新整理`);
      } catch (err) {
        toast.error(err instanceof Error ? err.message : String(err));
      } finally {
        setRepolishingId(null);
      }
    },
    [onRepolishItem, config.styles]
  );

  const handleRetry = React.useCallback(
    async (id: string) => {
      setRetryingId(id);
      try {
        const copied = await retryAndCopy(id, onRetryItem, copyText);
        if (copied) {
          toast.success("重试成功，文字已复制到剪贴板");
        } else {
          toast.warning("重试成功，但复制失败，请手动复制");
        }
      } catch (err) {
        toast.error(err instanceof Error ? err.message : String(err));
      } finally {
        setRetryingId(null);
      }
    },
    [onRetryItem]
  );

  const handleDelete = React.useCallback(
    (id: string) => {
      void onDeleteItem(id);
    },
    [onDeleteItem]
  );

  const isFiltered = tokens.length > 0 || filter !== "all";
  const filterTabs: { id: HistoryFilterMode; label: string }[] = [
    { id: "all", label: "全部" },
    { id: "today", label: "今天" },
    { id: "7d", label: "近7天" },
    ...(failedCount > 0 ? [{ id: "failed" as const, label: `失败 ${failedCount}` }] : []),
  ];

  return (
    <div className="mx-auto flex w-full max-w-3xl flex-col gap-3 pb-10">
      {/* Sticky header + search/filter bar */}
      <div className="sticky top-0 z-10 -mx-5 bg-bg/92 px-5 pb-2 pt-0.5 backdrop-blur-sm">
        <div className="flex h-8 flex-wrap items-center justify-between gap-3">
          <h1 className="text-xl font-semibold tracking-[-0.01em]">语音记录</h1>

          <div className="flex items-center gap-2">
            <div className="relative w-56">
              <MagnifyingGlass
                size={14}
                className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-ink-3"
              />
              <Input
                ref={searchRef}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Escape" && query) {
                    e.stopPropagation();
                    setQuery("");
                  }
                }}
                placeholder="搜索记录… (Ctrl+F)"
                className="h-8 pl-8 pr-7 text-xs"
              />
              {query ? (
                <button
                  type="button"
                  aria-label="清除搜索"
                  onClick={() => {
                    setQuery("");
                    searchRef.current?.focus();
                  }}
                  className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-ink-3 transition-colors hover:text-ink"
                >
                  <X size={12} />
                </button>
              ) : null}
            </div>
          </div>
        </div>

        {history.length > 0 ? (
          <div className="mt-2.5 flex items-center justify-between gap-2">
            <SegmentedControl
              aria-label="历史筛选"
              size="sm"
              value={filter}
              onChange={setFilter}
              options={filterTabs.map((tab) => ({
                value: tab.id,
                label: tab.label,
              }))}
            />
            <span className="font-mono text-[11px] text-ink-3">
              {isFiltered ? `${filtered.length} / ${history.length}` : `${history.length} 条`}
            </span>
          </div>
        ) : null}
      </div>

      {/* Timeline: one module per day, rows separated by 1px lines. */}
      {grouped.length === 0 ? (
        <section className="flex flex-col items-center justify-center rounded-xl border border-line/90 bg-mod py-14 text-center shadow-[0_1px_2px_rgba(0,0,0,0.04),inset_0_1px_0_rgba(255,255,255,0.45)] dark:shadow-[0_1px_3px_rgba(0,0,0,0.28),inset_0_1px_0_rgba(255,255,255,0.03)]">
          <Microphone size={20} className="text-ink-3" />
          <p className="mt-3 text-sm font-medium text-ink">
            {isFiltered ? "没有找到匹配的记录" : "还没有语音记录"}
          </p>
          {isFiltered ? (
            <Button
              size="sm"
              variant="ghost"
              className="mt-2"
              onClick={() => {
                setQuery("");
                setFilter("all");
              }}
            >
              重置筛选
            </Button>
          ) : (
            <p className="mt-2 flex items-center gap-2 text-xs text-ink-3">
              {config.trigger_mode === "toggle"
                ? "按一下"
                : config.trigger_mode === "auto"
                  ? "按一下或按住"
                  : "按住"}
              <span className="keycap">{config.hotkey.label}</span>
              开始说话
            </p>
          )}
        </section>
      ) : (
        <div className="space-y-5">
          {grouped.map((group) => (
            <section key={group.dayKey}>
              <div className="mb-2 flex items-center justify-between px-0.5">
                <span className="text-xs font-medium text-ink-2">
                  {group.dayLabel}
                </span>
                <span className="text-[11.5px] text-ink-3">
                  共{" "}
                  <span className="font-mono text-ink-2">
                    {dayTotals.get(group.dayKey) ?? group.entries.length}
                  </span>{" "}
                  条
                </span>
              </div>

              <div className="rounded-xl border border-line/90 bg-mod px-4 shadow-[0_1px_2px_rgba(0,0,0,0.04),inset_0_1px_0_rgba(255,255,255,0.45)] dark:shadow-[0_1px_3px_rgba(0,0,0,0.28),inset_0_1px_0_rgba(255,255,255,0.03)]">
                {group.entries.map(({ entry, globalIdx }, idx) => (
                  <HistoryRow
                    key={entry.item.id}
                    entry={entry}
                    isFirstInDay={idx === 0}
                    isTodayGroup={group.dayLabel === "今天"}
                    deferRender={globalIdx >= FOLD_ROW_THRESHOLD}
                    tokens={tokens}
                    expanded={Boolean(expandedDiff[entry.item.id])}
                    isRepolishing={repolishingId === entry.item.id}
                    retryBusy={retryingId !== null}
                    isRetrying={retryingId === entry.item.id}
                    onToggleDiff={handleToggleDiff}
                    appIcons={appIcons}
                    onCopy={handleCopy}
                    onRepolish={handleRepolish}
                    styles={config.styles}
                    onRetry={handleRetry}
                    onDelete={handleDelete}
                  />
                ))}
              </div>
            </section>
          ))}

          {hasMore ? (
            <div
              ref={sentinelRef}
              className="flex items-center justify-center py-2"
            >
              <Button
                size="sm"
                variant="ghost"
                onClick={() =>
                  setVisibleCount((c) => Math.min(filtered.length, c + PAGE_SIZE))
                }
              >
                加载更多（剩余 {filtered.length - visibleCount} 条）
              </Button>
            </div>
          ) : null}
        </div>
      )}
    </div>
  );
}
