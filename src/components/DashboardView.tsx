import * as React from "react";
import { Bars, LEVEL_FILL, Readout, RollingNumber, Tile, fmt, texNum } from "@/components/instrument";
import { MathTex } from "@/components/MathTex";
import { TypingGameDialog } from "@/components/TypingGameDialog";
import { SimpleTooltip } from "@/components/ui/tooltip";
import { hourlyTotals } from "@/lib/statsHours";
import { monthlyTotals } from "@/lib/statsMonths";
import { resolveTypingCpm } from "@/lib/typingGame";
import { useSettledStats } from "@/lib/useSettledStats";
import type { DailyStat } from "@/lib/types";
import { cn } from "@/lib/utils";

/**
 * 使用统计 — the instrument panel from the art bible (09 · specimen).
 * Exact values use UI fonts; KaTeX is reserved strictly for math formulas/symbols.
 */

interface DashboardViewProps {
  dailyStats: Record<string, DailyStat>;
  typingCpm?: number | null;
  onUpdateTypingCpm?: (cpm: number | null) => Promise<void> | void;
  onOpenHistory?: () => void;
}

const WEEKDAY = ["日", "一", "二", "三", "四", "五", "六"];
const EMPTY: DailyStat = { count: 0, chars: 0, duration_ms: 0 };

function dateKey(date: Date): string {
  const m = String(date.getMonth() + 1).padStart(2, "0");
  const d = String(date.getDate()).padStart(2, "0");
  return `${date.getFullYear()}-${m}-${d}`;
}

function dayOffset(n: number): Date {
  const d = new Date();
  d.setHours(0, 0, 0, 0);
  d.setDate(d.getDate() + n);
  return d;
}

function formatHourRange(h: number): string {
  const p = (n: number) => `${String(n).padStart(2, "0")}:00`;
  return `${p(h)}–${p(h + 1)}`;
}

function durationReadout(ms: number): { value: number; decimals: number; unit: string } {
  if (ms < 60_000) {
    return { value: Math.round(ms / 1000), decimals: 0, unit: "秒" };
  }
  if (ms < 3_600_000) {
    return { value: Math.round(ms / 60_000), decimals: 0, unit: "分钟" };
  }
  return { value: Math.round(ms / 360_000) / 10, decimals: 1, unit: "小时" };
}

/** A readout number that counts up to its new value on rolling wheels. */
function Roll({ value, decimals }: { value: number; decimals?: number }) {
  return <RollingNumber value={value} decimals={decimals} className="odo-em" />;
}

/** Total duration readout; a unit change (秒 → 分钟 → 小时) starts the count fresh. */
function DurationReadout({ ms }: { ms: number }) {
  const d = durationReadout(ms);
  return <Readout value={<Roll key={d.unit} value={d.value} decimals={d.decimals} />} unit={d.unit} className="mt-auto" />;
}

/** Characters in the last seven days (today included). */
function weekChars(stats: Record<string, DailyStat>): number {
  let n = 0;
  for (let i = 0; i < 7; i++) n += stats[dateKey(dayOffset(-i))]?.chars ?? 0;
  return n;
}

function allChars(stats: Record<string, DailyStat>): number {
  let n = 0;
  for (const s of Object.values(stats)) n += s.chars;
  return n;
}

/**
 * The characters about to land on a readout, shown beside it: appears with the
 * full amount, then drains to 0 on the same count that adds it to the readout.
 */
function IncomingChars({ amount, active }: { amount: number; active: boolean }) {
  const [phase, setPhase] = React.useState<"off" | "in" | "out">("off");
  const hasAmount = amount > 0;
  React.useEffect(() => {
    if (active && hasAmount) {
      setPhase("in");
      return;
    }
    if (active) return;
    setPhase((p) => (p === "in" ? "out" : p));
    const t = window.setTimeout(() => setPhase((p) => (p === "out" ? "off" : p)), 320);
    return () => window.clearTimeout(t);
  }, [active, hasAmount]);

  if (phase === "off") return null;
  return (
    <span className={cn("ns-incoming ml-auto font-mono text-[17px] font-medium text-acc", phase === "out" && "is-out")}>
      +<Roll value={amount} />
    </span>
  );
}

export function DashboardView({
  dailyStats: latestStats,
  typingCpm,
  onUpdateTypingCpm,
}: DashboardViewProps) {
  const { stats: dailyStats, incoming, fresh } = useSettledStats(latestStats);
  const landing = incoming !== null || fresh;
  const stat = React.useCallback((d: Date) => dailyStats[dateKey(d)] ?? EMPTY, [dailyStats]);
  const effectiveTypingCpm = resolveTypingCpm(typingCpm);

  const totals = React.useMemo(() => {
    let chars = 0;
    let count = 0;
    let durationMs = 0;
    let activeDays = 0;
    for (const s of Object.values(dailyStats)) {
      chars += s.chars;
      count += s.count;
      durationMs += s.duration_ms;
      if (s.count > 0) activeDays += 1;
    }
    const speakingMin = Math.round(durationMs / 60_000);
    const savedMin = Math.max(0, Math.round(chars / effectiveTypingCpm - durationMs / 60_000));
    const avgSec = count > 0 ? Math.round(durationMs / 1000 / count) : 0;
    const wpm = durationMs >= 5000 ? Math.round(chars / (durationMs / 60_000)) : 0;
    const speedup = wpm > 0 ? (wpm / effectiveTypingCpm).toFixed(1) : null;

    return {
      chars,
      count,
      durationMs,
      speakingMin,
      savedMin,
      activeDays,
      avgSec,
      wpm,
      speedup,
    };
  }, [dailyStats, effectiveTypingCpm]);

  const week = React.useMemo(() => {
    const days = Array.from({ length: 7 }, (_, i) => {
      const d = dayOffset(i - 6);
      const s = stat(d);
      return {
        label: i === 6 ? "今天" : `周${WEEKDAY[d.getDay()]}`,
        short: i === 6 ? "今" : WEEKDAY[d.getDay()],
        date: `${d.getMonth() + 1}/${d.getDate()}`,
        ...s,
      };
    });
    const total = days.reduce((a, d) => a + d.chars, 0);
    let last = 0;
    for (let i = 7; i < 14; i++) last += stat(dayOffset(-i)).chars;
    const change = last > 0 ? Math.round(((total - last) / last) * 100) : null;
    return { days, total, today: days[6].chars, change };
  }, [stat]);

  // From daily stats only, so clearing or pruning history doesn't change them.
  const habits = React.useMemo(
    () => ({
      ...hourlyTotals(dailyStats),
      avg: totals.count > 0 ? Math.round(totals.chars / totals.count) : 0,
    }),
    [dailyStats, totals]
  );

  const months = React.useMemo(() => {
    const list = monthlyTotals(dailyStats, new Date());
    const now = list[list.length - 1];
    return { list, thisMonth: now.chars };
  }, [dailyStats]);
  const dailyAvg = totals.activeDays > 0 ? Math.round(totals.chars / totals.activeDays) : 0;

  const [range, setRange] = React.useState<"week" | "all">("week");
  const [weekHover, setWeekHover] = React.useState<number | null>(null);
  const [monthHover, setMonthHover] = React.useState<number | null>(null);
  const [hourHover, setHourHover] = React.useState<number | null>(null);
  const [gameOpen, setGameOpen] = React.useState(false);
  const hovered = weekHover !== null ? week.days[weekHover] : null;
  const hoveredMonth = monthHover !== null ? months.list[monthHover] : null;
  const pickRange = (next: "week" | "all") => {
    setRange(next);
    setWeekHover(null);
    setMonthHover(null);
  };
  const maxRate = Math.max(effectiveTypingCpm, totals.wpm, 1);

  return (
    <div className="flex min-h-full flex-col">
      <div className="flex h-8 items-center">
        <h1 className="text-xl font-semibold tracking-[-0.01em]">使用统计</h1>
      </div>

      <div className="mt-3.5 grid flex-1 grid-cols-4 gap-2 [grid-template-rows:repeat(3,minmax(150px,1fr))]">
        {/* Last seven days */}
        <Tile
          className="col-span-2 row-span-2"
          label={
            <span className="inline-flex items-center gap-2.5">
              {(["week", "all"] as const).map((r) => (
                <button
                  key={r}
                  type="button"
                  onClick={() => pickRange(r)}
                  aria-pressed={range === r}
                  className={cn(
                    "cursor-default transition-colors",
                    range === r ? "text-ink" : "text-ink-3 hover:text-ink-2"
                  )}
                >
                  {r === "week" ? "最近七天" : "全部"}
                </button>
              ))}
            </span>
          }
          aside={
            range === "all" ? (
              hoveredMonth ? (
                <span className="inline-flex items-baseline gap-1.5 text-[11px] font-normal text-ink-2">
                  <span>
                    {hoveredMonth.year}年{hoveredMonth.month}月
                  </span>
                  <span className="text-ink-4">·</span>
                  <span>
                    <span className="font-mono font-medium text-ink">{fmt(hoveredMonth.chars)}</span> 字
                  </span>
                  <span>
                    <span className="font-mono font-medium text-ink">{fmt(hoveredMonth.count)}</span> 次
                  </span>
                </span>
              ) : null
            ) : hovered ? (
              <span className="inline-flex items-baseline gap-1.5 text-[11px] font-normal text-ink-2">
                <span>{hovered.label}</span>
                <span className="font-mono text-ink-3">{hovered.date}</span>
                <span className="text-ink-4">·</span>
                <span>
                  <span className="font-mono font-medium text-ink">{fmt(hovered.chars)}</span> 字
                </span>
                <span>
                  <span className="font-mono font-medium text-ink">{hovered.count}</span> 次
                </span>
              </span>
            ) : null
          }
        >
          {range === "all" ? (
            <>
              <div className="mt-4 flex items-baseline gap-3">
                <Readout size="xl" value={<Roll value={totals.chars} />} unit="字" />
                <IncomingChars amount={incoming ? allChars(incoming) - totals.chars : 0} active={landing} />
              </div>
              <div className="mt-2 flex flex-wrap items-center gap-x-3.5 gap-y-1 text-[11.5px]">
                <span className="inline-flex items-baseline gap-1">
                  <MathTex tex="\Delta_{\text{本月}}" className="text-ink-3" />
                  <span className={cn("ns-delta font-mono font-medium", fresh ? "text-acc" : "text-ink")}>
                    +<Roll value={months.thisMonth} />
                  </span>
                  <span className="text-ink-3">字</span>
                </span>
                <span className="inline-flex items-baseline gap-1">
                  <MathTex tex="\bar{x}_{\text{日}}" className="text-ink-3" />
                  <span className="font-mono text-ink-2">{fmt(dailyAvg)}</span>
                  <span className="text-ink-3">字</span>
                </span>
              </div>
              <div className="mt-auto pt-4">
                <Bars
                  key="all"
                  data={months.list.map((m) => m.chars)}
                  highlight={months.list.length - 1}
                  height={110}
                  labels
                  gapRatio={0.45}
                  hovered={monthHover}
                  onHover={setMonthHover}
                />
                <div
                  className="mt-1.5 grid text-center"
                  style={{ gridTemplateColumns: `repeat(${months.list.length}, minmax(0, 1fr))` }}
                >
                  {months.list.map((m, i) => (
                    <span
                      key={m.key}
                      className={cn(
                        "text-[11px]",
                        i === months.list.length - 1 ? "font-medium text-acc" : "text-ink-3"
                      )}
                    >
                      {m.month}月
                    </span>
                  ))}
                </div>
              </div>
            </>
          ) : (
            <>
              <div className="mt-4 flex items-baseline gap-3">
                <Readout size="xl" value={<Roll value={week.total} />} unit="字" />
                <IncomingChars amount={incoming ? weekChars(incoming) - week.total : 0} active={landing} />
              </div>
              <div className="mt-2 flex flex-wrap items-center gap-x-3.5 gap-y-1 text-[11.5px]">
                <span className="inline-flex items-baseline gap-1">
                  <MathTex tex="\Delta_{\text{今日}}" className="text-ink-3" />
                  <span className={cn("ns-delta font-mono font-medium", fresh ? "text-acc" : "text-ink")}>
                    +<Roll value={week.today} />
                  </span>
                  <span className="text-ink-3">字</span>
                </span>
                {week.change !== null ? (
                  <span className="inline-flex items-baseline gap-1">
                    <MathTex tex="\Delta_{\text{周}}" className="text-ink-3" />
                    <span className="font-mono text-ink-2">
                      {week.change >= 0 ? "+" : "−"}
                      {Math.abs(week.change)}%
                    </span>
                  </span>
                ) : null}
              </div>
              <div className="mt-auto pt-4">
                <Bars
                  key="week"
                  data={week.days.map((d) => d.chars)}
                  highlight={6}
                  height={110}
                  labels
                  gapRatio={0.45}
                  hovered={weekHover}
                  onHover={setWeekHover}
                />
                <div className="mt-1.5 grid grid-cols-7 text-center">
                  {week.days.map((d, i) => (
                    <span key={d.date} className={cn("text-[11px]", i === 6 ? "font-medium text-acc" : "text-ink-3")}>
                      {d.short}
                    </span>
                  ))}
                </div>
              </div>
            </>
          )}
        </Tile>

        <Tile label="听写次数">
          <Readout value={<Roll value={totals.count} />} unit="次" className="mt-auto" />
          <div className="mt-2 inline-flex items-baseline gap-1.5 text-[11.5px] text-ink-3">
            <MathTex tex="\bar{x}_{\text{单次}}" />
            <span className="font-mono font-medium text-ink">{fmt(habits.avg)}</span>
            <span>字</span>
          </div>
        </Tile>

        <Tile label="总使用时长" accent={totals.durationMs > 0}>
          <DurationReadout ms={totals.durationMs} />
          <div className="mt-2 text-[11.5px] opacity-80">
            累计 <span className="font-mono font-medium">{fmt(totals.activeDays)}</span> 天 · 均{" "}
            <span className="font-mono font-medium">{fmt(totals.avgSec)}</span> 秒/次
          </div>
        </Tile>

        <Tile label="估算省时">
          <Readout value={<Roll value={totals.savedMin} />} unit="分钟" className="mt-auto" />
          <SimpleTooltip
            side="bottom"
            content={`总字数 ÷ ${effectiveTypingCpm} 字/分 − 说话 ${fmt(totals.speakingMin)} 分钟`}
          >
            <span className="mt-1.5 inline-flex w-fit items-center text-ink-2">
              <MathTex tex={`\\frac{${texNum(totals.chars)}}{${effectiveTypingCpm}} - ${texNum(totals.speakingMin)}`} />
            </span>
          </SimpleTooltip>
        </Tile>

        <Tile
          label="平均语速"
          aside={
            totals.speedup ? (
              <span className="font-mono text-[11px] font-medium text-acc">{totals.speedup}× 打字</span>
            ) : null
          }
        >
          <Readout
            value={totals.wpm > 0 ? <Roll value={totals.wpm} /> : "—"}
            unit={totals.wpm > 0 ? "字/分" : undefined}
            className="mt-auto"
          />
          <div className="mt-2 space-y-1">
            <button
              type="button"
              onClick={() => setGameOpen(true)}
              className="group -mx-1.5 flex w-[calc(100%+0.75rem)] items-center gap-2 rounded-md px-1.5 py-0.5 text-[10.5px] text-ink-3 transition-colors hover:bg-mod-2/90 hover:text-ink"
            >
              <span className="w-6 shrink-0 text-left">打字</span>
              <div className="h-1 flex-1 overflow-hidden rounded-full bg-mod-2">
                <div
                  className="h-full rounded-full bg-ink-3 transition-colors group-hover:bg-acc"
                  style={{ width: `${Math.max(6, Math.round((effectiveTypingCpm / maxRate) * 100))}%` }}
                />
              </div>
              <span className="w-8 shrink-0 text-right font-mono">{effectiveTypingCpm}</span>
            </button>
            <div className="flex items-center gap-2 text-[10.5px] text-ink-2">
              <span className="w-6 shrink-0">语音</span>
              <div className="h-1 flex-1 overflow-hidden rounded-full bg-mod-2">
                <div
                  className="h-full rounded-full bg-acc"
                  style={{
                    width: totals.wpm > 0 ? `${Math.max(8, Math.round((totals.wpm / maxRate) * 100))}%` : "0%",
                  }}
                />
              </div>
              <span className="w-8 shrink-0 text-right font-mono font-medium text-ink">
                {totals.wpm > 0 ? fmt(totals.wpm) : "—"}
              </span>
            </div>
          </div>
        </Tile>

        {/* Speaking habits */}
        <Tile
          className="col-span-2"
          label="说话习惯"
          aside={
            hourHover !== null ? (
              <span className="inline-flex items-baseline gap-1.5 text-[11px] font-normal text-ink-2">
                <span className="font-mono">{formatHourRange(hourHover)}</span>
                <span className="text-ink-4">·</span>
                <span>
                  <span className="font-mono font-medium text-ink">{habits.hours[hourHover]}</span> 次
                </span>
              </span>
            ) : habits.peak !== null ? (
              <span className="inline-flex items-baseline gap-1.5 text-[11px] font-normal text-ink-3">
                <span>峰值</span>
                <span className="font-mono text-ink-2">{formatHourRange(habits.peak)}</span>
              </span>
            ) : null
          }
        >
          <div className="mt-auto">
            <Bars
              data={habits.hours}
              highlight={habits.peak}
              height={56}
              gapRatio={0.3}
              hovered={hourHover}
              onHover={setHourHover}
            />
            <div className="meta mt-1.5 flex justify-between">
              <span>00</span>
              <span>06</span>
              <span>12</span>
              <span>18</span>
              <span>24</span>
            </div>
          </div>
        </Tile>

        <CalendarTile dailyStats={dailyStats} />
      </div>

      <TypingGameDialog
        open={gameOpen}
        onOpenChange={setGameOpen}
        currentTypingCpm={effectiveTypingCpm}
        voiceWpm={totals.wpm}
        onSaveTypingCpm={async (cpm) => {
          await onUpdateTypingCpm?.(cpm);
        }}
      />
    </div>
  );
}

/* ------------------------------------------------------------------ */
/* Activity calendar: 26 weeks, uniform cells, four tones, today ringed. */
/* ------------------------------------------------------------------ */

const WEEKS = 26;

function CalendarTile({ dailyStats }: { dailyStats: Record<string, DailyStat> }) {
  const ref = React.useRef<HTMLDivElement>(null);
  const [size, setSize] = React.useState({ w: 0, h: 0 });
  const [hover, setHover] = React.useState<{ label: string; stat: DailyStat } | null>(null);

  React.useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    let raf = 0;
    const ro = new ResizeObserver(() => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    });
    ro.observe(el);
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
    };
  }, []);

  const cells = React.useMemo(() => {
    const today = dayOffset(0);
    const dow = (today.getDay() + 6) % 7; // Monday first
    const start = new Date(today);
    start.setDate(today.getDate() - dow - (WEEKS - 1) * 7);
    let max = 200;
    for (const s of Object.values(dailyStats)) max = Math.max(max, s.chars);
    const out: { key: string; c: number; r: number; level: number; today: boolean; label: string; stat: DailyStat }[] = [];
    for (let c = 0; c < WEEKS; c++) {
      for (let r = 0; r < 7; r++) {
        const d = new Date(start);
        d.setDate(start.getDate() + c * 7 + r);
        if (d > today) continue;
        const key = dateKey(d);
        const st = dailyStats[key] ?? EMPTY;
        const ratio = st.chars / max;
        const level = st.chars <= 0 ? 0 : ratio > 0.72 ? 4 : ratio > 0.45 ? 3 : ratio > 0.2 ? 2 : 1;
        out.push({ key, c, r, level, today: key === dateKey(today), label: `${d.getMonth() + 1}月${d.getDate()}日`, stat: st });
      }
    }
    return out;
  }, [dailyStats]);

  const gap = 3;
  const cell = Math.max(2, Math.floor(Math.min((size.w + gap) / WEEKS, (size.h + gap) / 7)) - gap);
  const ox = Math.floor((size.w - (cell + gap) * WEEKS + gap) / 2);

  return (
    <Tile
      className="col-span-2"
      label="活跃日历"
      aside={
        hover ? (
          <span className="inline-flex items-baseline gap-1.5 text-[11px] font-normal text-ink-2">
            <span>{hover.label}</span>
            <span className="text-ink-4">·</span>
            <span>
              <span className="font-mono font-medium text-ink">{fmt(hover.stat.chars)}</span> 字
            </span>
            <span>
              <span className="font-mono font-medium text-ink">{hover.stat.count}</span> 次
            </span>
          </span>
        ) : (
          <span className="meta flex items-center gap-1.5">
            <span className="font-sans normal-case tracking-normal">少</span>
            {LEVEL_FILL.map((f, i) => (
              <i key={i} className="block h-2.5 w-2.5 rounded-[2px]" style={{ background: f }} />
            ))}
            <span className="font-sans normal-case tracking-normal">多</span>
          </span>
        )
      }
    >
      <div ref={ref} className="relative mt-3 min-h-0 flex-1" onMouseLeave={() => setHover(null)}>
        {size.w > 0
          ? cells.map((d) => (
              <span
                key={d.key}
                onMouseEnter={() => setHover({ label: d.label, stat: d.stat })}
                className="absolute rounded-[3px] transition-transform duration-100 hover:scale-125"
                style={{
                  left: ox + d.c * (cell + gap),
                  top: d.r * (cell + gap),
                  width: cell,
                  height: cell,
                  background: LEVEL_FILL[d.level],
                  boxShadow: d.today ? "inset 0 0 0 1.5px var(--acc)" : undefined,
                }}
              />
            ))
          : null}
      </div>
    </Tile>
  );
}
