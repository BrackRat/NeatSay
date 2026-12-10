import {
  BookBookmark,
  ChartBar,
  ClockCounterClockwise,
  GearSix,
} from "@phosphor-icons/react";
import { BrandMark } from "@/components/BrandMark";
import { ProviderIcon } from "@/components/ProviderIcon";
import { type HeroThemeChoice } from "@/lib/themeSplit";
import { cn } from "@/lib/utils";

const WEEK_DATA = [
  { short: "一", chars: 1120 },
  { short: "二", chars: 1640 },
  { short: "三", chars: 980 },
  { short: "四", chars: 2380 },
  { short: "五", chars: 1920 },
  { short: "六", chars: 2640 },
  { short: "今", chars: 2160 },
];

const HABIT_DATA = [
  1, 0, 0, 0, 0, 0, 1, 3, 6, 11, 15, 13, 8, 12, 17, 19, 14, 10, 7, 9, 13, 8, 4, 2,
];

const HEATMAP_LEVELS = (() => {
  const cols = 22;
  const rows = 7;
  const cells: { c: number; r: number; level: number; today: boolean }[] = [];
  for (let c = 0; c < cols; c++) {
    for (let r = 0; r < rows; r++) {
      if (c === cols - 1 && r > 4) continue;
      const hash = Math.abs(Math.sin((c * 7 + r + 1) * 19.37) * 43758.5453) % 1;
      const weekend = r >= 5;
      const active = (c === cols - 1 && r === 4) || hash > (weekend ? 0.68 : 0.3);
      const level = !active ? 0 : hash > 0.82 ? 4 : hash > 0.62 ? 3 : hash > 0.44 ? 2 : 1;
      cells.push({
        c,
        r,
        level: c === cols - 1 && r === 4 ? 4 : level,
        today: c === cols - 1 && r === 4,
      });
    }
  }
  return cells;
})();

const LEVEL_FILL = [
  "var(--mod-2)",
  "var(--l1)",
  "var(--l2)",
  "var(--l3)",
  "var(--l4)",
] as const;

/**
 * Pure, deterministic visual replica of NeatSay's Main Interface (Rail + Dashboard Bento Grid).
 * Strictly uses scoped CSS variables (no Tailwind `dark:` variants) so light/dark never bleed.
 */
export function MainUiPreview({ surface }: { surface: HeroThemeChoice }) {
  const isDark = surface === "dark";
  const tileShadow = isDark
    ? "shadow-[0_1px_3px_rgba(0,0,0,0.28),inset_0_1px_0_rgba(255,255,255,0.03)]"
    : "shadow-[0_1px_2px_rgba(0,0,0,0.04),inset_0_1px_0_rgba(255,255,255,0.45)]";
  const navActiveShadow = isDark
    ? "shadow-[0_1px_2px_rgba(0,0,0,0.35),inset_0_1px_0_rgba(255,255,255,0.04)]"
    : "shadow-[0_1px_2px_rgba(0,0,0,0.05),inset_0_1px_0_rgba(255,255,255,0.5)]";
  const keycapShadow = isDark
    ? "bg-mod-2 shadow-[0_1.5px_0_rgba(0,0,0,0.45),inset_0_1px_0_rgba(255,255,255,0.06)]"
    : "bg-bg shadow-[0_1.5px_0_var(--line-2),inset_0_1px_0_rgba(255,255,255,0.55)]";

  const navItems = [
    { label: "统计", icon: ChartBar, active: true },
    { label: "记录", icon: ClockCounterClockwise, active: false },
    { label: "词典", icon: BookBookmark, active: false },
    { label: "设置", icon: GearSix, active: false },
  ];

  const maxWeek = Math.max(...WEEK_DATA.map((d) => d.chars));
  const maxHabit = Math.max(...HABIT_DATA);

  return (
    <div className="flex h-full w-full overflow-hidden bg-bg text-ink">
      {/* Rail */}
      <aside className="flex w-[200px] shrink-0 flex-col border-r border-line bg-bg px-2.5 pb-2.5 pt-2.5">
        <div className="flex items-center gap-2.5 px-2 pb-5 pt-1">
          <BrandMark size={26} />
          <span className="text-sm font-semibold tracking-[-0.02em] text-ink">NeatSay</span>
        </div>

        <nav className="space-y-0.5">
          {navItems.map((item) => {
            const Icon = item.icon;
            return (
              <div
                key={item.label}
                className={cn(
                  "relative flex h-[38px] w-full items-center gap-2.5 rounded-lg pl-[9px] pr-2.5 text-[13px]",
                  item.active
                    ? cn("border border-line/90 bg-mod font-medium text-ink", navActiveShadow)
                    : "text-ink-2"
                )}
              >
                <Icon
                  size={16}
                  weight={item.active ? "fill" : "regular"}
                  className={item.active ? "text-acc" : "text-ink-3"}
                />
                <span>{item.label}</span>
              </div>
            );
          })}
        </nav>

        <div className={cn("mt-auto rounded-xl border border-line/90 bg-mod p-3", tileShadow)}>
          <div className="flex items-center gap-1.5 font-mono text-[10.5px] text-ink-2">
            <ProviderIcon provider="gemini" size={12} framed={false} />
            <span>Gemini</span>
          </div>
          <div className="mt-2.5 flex items-center gap-2 text-xs text-ink-2">
            <span
              className={cn(
                "inline-flex h-6 items-center rounded-[5px] border border-line-2 px-2 font-mono text-[11px] font-semibold tracking-[0.03em] text-ink",
                keycapShadow
              )}
            >
              右 Alt
            </span>
            <span>按住说话</span>
          </div>
        </div>
      </aside>

      {/* Main Content Canvas */}
      <div className="flex min-w-0 flex-1 flex-col overflow-hidden px-5 pb-5 pt-9">
        <div className="flex h-8 items-center">
          <span className="text-xl font-semibold tracking-[-0.01em] text-ink">使用统计</span>
        </div>

        <div className="mt-3.5 grid flex-1 grid-cols-4 gap-2 [grid-template-rows:repeat(3,minmax(120px,1fr))]">
          {/* Last seven days (2x2) */}
          <section
            className={cn(
              "col-span-2 row-span-2 flex flex-col overflow-hidden rounded-xl border border-line/90 bg-mod p-4",
              tileShadow
            )}
          >
            <header className="text-xs font-medium text-ink-2">最近七天</header>
            <div className="rd rd-xl mt-4 text-ink">
              12,840<span className="u">字</span>
            </div>
            <div className="mt-2 flex items-center gap-3.5 text-[11.5px]">
              <span className="inline-flex items-baseline gap-1">
                <span className="font-mono text-ink-3">Δ今日</span>
                <span className="font-mono font-medium text-ink">+2,160</span>
                <span className="text-ink-3">字</span>
              </span>
              <span className="inline-flex items-baseline gap-1">
                <span className="font-mono text-ink-3">Δ周</span>
                <span className="font-mono text-ink-2">+18%</span>
              </span>
            </div>
            <div className="mt-auto pt-4">
              <div className="flex h-[94px] items-end gap-3 px-1">
                {WEEK_DATA.map((d, i) => {
                  const pct = Math.round((d.chars / maxWeek) * 100);
                  const hot = i === 6;
                  return (
                    <div key={d.short} className="flex h-full flex-1 flex-col items-center justify-end gap-1">
                      <span
                        className={cn(
                          "font-mono text-[9.5px] font-medium",
                          hot ? "text-acc" : "text-ink-3"
                        )}
                      >
                        {d.chars.toLocaleString("en-US")}
                      </span>
                      <div
                        className="w-full rounded-[1px]"
                        style={{
                          height: `${Math.max(14, Math.round(pct * 0.72))}%`,
                          backgroundColor: hot ? "var(--acc)" : "var(--ink)",
                        }}
                      />
                    </div>
                  );
                })}
              </div>
              <div className="mt-1.5 grid grid-cols-7 text-center">
                {WEEK_DATA.map((d, i) => (
                  <span
                    key={d.short}
                    className={cn("text-[11px]", i === 6 ? "font-medium text-acc" : "text-ink-3")}
                  >
                    {d.short}
                  </span>
                ))}
              </div>
            </div>
          </section>

          {/* Dictation Count */}
          <section
            className={cn(
              "flex flex-col overflow-hidden rounded-xl border border-line/90 bg-mod p-4",
              tileShadow
            )}
          >
            <header className="text-xs font-medium text-ink-2">听写次数</header>
            <div className="rd mt-auto text-ink">
              386<span className="u">次</span>
            </div>
            <div className="mt-2 flex items-baseline gap-1.5 text-[11.5px] text-ink-3">
              <span>单次均</span>
              <span className="font-mono font-medium text-ink">33</span>
              <span>字</span>
            </div>
          </section>

          {/* Total Duration (Signal-Orange Accent Tile) */}
          <section
            data-accent=""
            className="flex flex-col overflow-hidden rounded-xl border border-black/10 bg-acc p-4 text-on-acc shadow-[0_2px_10px_-3px_color-mix(in_srgb,var(--acc)_38%,transparent),inset_0_1px_0_rgba(255,255,255,0.22)]"
          >
            <header className="text-xs font-medium text-on-acc">总使用时长</header>
            <div className="rd mt-auto text-on-acc">
              4.2<span className="u">小时</span>
            </div>
            <div className="mt-2 text-[11.5px] opacity-80">
              累计 <span className="font-mono font-medium">28</span> 天 · 均{" "}
              <span className="font-mono font-medium">12</span> 秒/次
            </div>
          </section>

          {/* Time Saved */}
          <section
            className={cn(
              "flex flex-col overflow-hidden rounded-xl border border-line/90 bg-mod p-4",
              tileShadow
            )}
          >
            <header className="text-xs font-medium text-ink-2">估算省时</header>
            <div className="rd mt-auto text-ink">
              248<span className="u">分钟</span>
            </div>
            <div className="mt-1.5 font-mono text-[10.5px] text-ink-3">
              12,840 ÷ 50 − 9
            </div>
          </section>

          {/* Speed */}
          <section
            className={cn(
              "flex flex-col overflow-hidden rounded-xl border border-line/90 bg-mod p-4",
              tileShadow
            )}
          >
            <header className="flex items-center justify-between gap-1 text-xs font-medium text-ink-2">
              <span className="shrink-0 whitespace-nowrap">平均语速</span>
              <span className="shrink-0 whitespace-nowrap font-mono text-[10.5px] font-medium text-acc">
                2.8× 打字
              </span>
            </header>
            <div className="rd mt-auto text-ink">
              148<span className="u">字/分</span>
            </div>
            <div className="mt-2 space-y-1 text-[10.5px]">
              <div className="flex items-center gap-2 text-ink-3">
                <span className="w-6 shrink-0">打字</span>
                <div className="h-1 flex-1 overflow-hidden rounded-full bg-mod-2">
                  <div className="h-full w-[36%] rounded-full bg-ink-3" />
                </div>
                <span className="w-6 text-right font-mono">52</span>
              </div>
              <div className="flex items-center gap-2 text-ink-2">
                <span className="w-6 shrink-0">语音</span>
                <div className="h-1 flex-1 overflow-hidden rounded-full bg-mod-2">
                  <div className="h-full w-full rounded-full bg-acc" />
                </div>
                <span className="w-6 text-right font-mono font-medium text-ink">148</span>
              </div>
            </div>
          </section>

          {/* Speaking Habits (col-span-2) */}
          <section
            className={cn(
              "col-span-2 flex flex-col overflow-hidden rounded-xl border border-line/90 bg-mod p-4",
              tileShadow
            )}
          >
            <header className="flex items-center justify-between text-xs font-medium text-ink-2">
              <span>说话习惯</span>
              <span className="font-mono text-[11px] text-ink-3">峰值 15:00–16:00</span>
            </header>
            <div className="mt-auto">
              <div className="flex h-[52px] items-end gap-[3px]">
                {HABIT_DATA.map((v, idx) => (
                  <div
                    key={idx}
                    className="flex-1 rounded-[1px]"
                    style={{
                      height: v > 0 ? `${Math.max(8, Math.round((v / maxHabit) * 100))}%` : "2px",
                      backgroundColor:
                        v === 0 ? "var(--line-2)" : idx === 15 ? "var(--acc)" : "var(--ink)",
                    }}
                  />
                ))}
              </div>
              <div className="meta mt-1.5 flex justify-between">
                <span>00</span>
                <span>06</span>
                <span>12</span>
                <span>18</span>
                <span>24</span>
              </div>
            </div>
          </section>

          {/* Activity Calendar (col-span-2) */}
          <section
            className={cn(
              "col-span-2 flex flex-col overflow-hidden rounded-xl border border-line/90 bg-mod p-4",
              tileShadow
            )}
          >
            <header className="flex items-center justify-between text-xs font-medium text-ink-2">
              <span>活跃日历</span>
              <span className="meta flex items-center gap-1">
                <span className="font-sans normal-case tracking-normal">少</span>
                {LEVEL_FILL.map((fill, idx) => (
                  <i key={idx} className="block h-2 w-2 rounded-[2px]" style={{ backgroundColor: fill }} />
                ))}
                <span className="font-sans normal-case tracking-normal">多</span>
              </span>
            </header>
            <div className="mt-auto grid grid-cols-22 gap-[3px] pt-2">
              {Array.from({ length: 22 }, (_, c) => (
                <div key={c} className="grid grid-rows-7 gap-[3px]">
                  {Array.from({ length: 7 }, (_, r) => {
                    const cell = HEATMAP_LEVELS.find((x) => x.c === c && x.r === r);
                    if (!cell) return <span key={r} className="aspect-square w-full" />;
                    return (
                      <span
                        key={r}
                        className="aspect-square w-full rounded-[2px]"
                        style={{
                          backgroundColor: LEVEL_FILL[cell.level],
                          boxShadow: cell.today ? "inset 0 0 0 1.5px var(--acc)" : undefined,
                        }}
                      />
                    );
                  })}
                </div>
              ))}
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
