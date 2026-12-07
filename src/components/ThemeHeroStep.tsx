import * as React from "react";
import {
  AnimatePresence,
  animate,
  motion,
  useMotionValue,
  useReducedMotion,
  useSpring,
  useTransform,
  useVelocity,
  type AnimationPlaybackControls,
} from "motion/react";
import {
  ArrowRight,
  BookBookmark,
  ChartBar,
  Check,
  ClockCounterClockwise,
  GearSix,
  Moon,
  SplitHorizontal,
  Sun,
} from "@phosphor-icons/react";
import { BrandMark } from "@/components/BrandMark";
import { ProviderIcon } from "@/components/ProviderIcon";
import { Button } from "@/components/ui/button";
import { SimpleTooltip } from "@/components/ui/tooltip";
import {
  computeDiagonalGeometry,
  targetSplitPosition,
  type HeroThemeChoice,
} from "@/lib/themeSplit";
import { cn } from "@/lib/utils";

interface ThemeHeroStepProps {
  selectedTheme: HeroThemeChoice | null;
  onSelectTheme: (theme: HeroThemeChoice) => void;
  onResetSplit: () => void;
  onContinue: () => void;
  stepCount: number;
}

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
 * Full-bleed diagonal-split theme selector Hero.
 * Renders two full-screen NeatSay Main UI scenes (Light base + diagonally clipped Dark overlay)
 * with a velocity-coupled orange print-head seam and interactive floating controls in z-30.
 */
export function ThemeHeroStep({
  selectedTheme,
  onSelectTheme,
  onResetSplit,
  onContinue,
  stepCount,
}: ThemeHeroStepProps) {
  const reducedMotion = Boolean(useReducedMotion());
  const [hovered, setHovered] = React.useState<HeroThemeChoice | null>(null);
  const darkBtnRef = React.useRef<HTMLButtonElement | null>(null);
  const lightBtnRef = React.useRef<HTMLButtonElement | null>(null);
  const glowFilterId = React.useId();

  const splitMV = useMotionValue(targetSplitPosition(selectedTheme, null));
  const controlsRef = React.useRef<AnimationPlaybackControls | null>(null);
  const prevSelectedRef = React.useRef<HeroThemeChoice | null>(selectedTheme);

  React.useEffect(() => {
    const target = targetSplitPosition(selectedTheme, hovered);
    const selectionChanged = prevSelectedRef.current !== selectedTheme;
    prevSelectedRef.current = selectedTheme;

    controlsRef.current?.stop();

    if (reducedMotion) {
      splitMV.jump(target);
      return;
    }

    if (selectionChanged) {
      controlsRef.current = animate(splitMV, target, {
        duration: 0.68,
        ease: [0.19, 1, 0.22, 1],
      });
    } else {
      controlsRef.current = animate(splitMV, target, {
        type: "spring",
        stiffness: 210,
        damping: 28,
        mass: 0.9,
      });
    }
  }, [selectedTheme, hovered, reducedMotion, splitMV]);

  React.useEffect(() => {
    return () => {
      controlsRef.current?.stop();
    };
  }, []);

  const velocity = useVelocity(splitMV);
  const rawEnergy = useTransform(velocity, (v) => Math.min(1, Math.abs(v) / 1.4));
  const beamEnergy = useSpring(rawEnergy, { stiffness: 160, damping: 24 });

  const clipPath = useTransform(splitMV, (p) => computeDiagonalGeometry(p).clipPath);
  const svgX1 = useTransform(splitMV, (p) => computeDiagonalGeometry(p).svgX1);
  const svgX2 = useTransform(splitMV, (p) => computeDiagonalGeometry(p).svgX2);
  const bladeVisibility = useTransform(splitMV, (p) => computeDiagonalGeometry(p).bladeVisibility);

  const coreOrangeOpacity = useTransform(
    [bladeVisibility, beamEnergy],
    ([vis, energy]) => (vis as number) * (0.32 + (energy as number) * 0.68)
  );
  const glowOrangeOpacity = useTransform(
    [bladeVisibility, beamEnergy],
    ([vis, energy]) => (vis as number) * (0.12 + (energy as number) * 0.62)
  );

  const handleRadioKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "ArrowLeft") {
      e.preventDefault();
      darkBtnRef.current?.focus();
      onSelectTheme("dark");
    } else if (e.key === "ArrowRight") {
      e.preventDefault();
      lightBtnRef.current?.focus();
      onSelectTheme("light");
    }
  };

  const dockClass =
    selectedTheme === "dark"
      ? "border-[#2A2A2F] bg-[#141416]/88 text-[#F2F2F0] shadow-[0_12px_36px_-12px_rgba(0,0,0,0.65),inset_0_1px_0_rgba(255,255,255,0.06)]"
      : selectedTheme === "light"
        ? "border-[#D6D9E0] bg-white/88 text-[#141517] shadow-[0_12px_36px_-14px_rgba(15,23,42,0.16),inset_0_1px_0_rgba(255,255,255,0.9)]"
        : "border-white/25 bg-[#1C1D20]/82 text-[#F2F2F0] shadow-[0_14px_38px_-12px_rgba(0,0,0,0.5),inset_0_1px_0_rgba(255,255,255,0.1)]";

  return (
    <div className="relative h-full w-full overflow-hidden select-none">
      {/* Base Layer (100% Pure Neutral Light) */}
      <div className="ns-surface-light pointer-events-none absolute inset-0 overflow-hidden">
        <MainUiPreview surface="light" />
        <div
          className={cn(
            "absolute inset-0 transition-opacity duration-500",
            selectedTheme === "light" ? "opacity-55" : "opacity-75"
          )}
          style={{
            background:
              "radial-gradient(ellipse 52% 44% at 50% 50%, rgba(243,244,246,0.78) 0%, rgba(243,244,246,0.34) 55%, rgba(243,244,246,0) 100%)",
          }}
        />
      </div>

      {/* Top Clipped Layer (Obsidian Dark, diagonally cut) */}
      <motion.div
        aria-hidden="true"
        style={{ clipPath }}
        className="ns-surface-dark pointer-events-none absolute inset-0 z-10 overflow-hidden will-change-[clip-path]"
      >
        <MainUiPreview surface="dark" />
        <div
          className={cn(
            "absolute inset-0 transition-opacity duration-500",
            selectedTheme === "dark" ? "opacity-55" : "opacity-75"
          )}
          style={{
            background:
              "radial-gradient(ellipse 52% 44% at 50% 50%, rgba(10,10,11,0.78) 0%, rgba(10,10,11,0.36) 55%, rgba(10,10,11,0) 100%)",
          }}
        />
      </motion.div>

      {/* Diagonal Optical Blade + Velocity-Coupled Print-Head Seam */}
      <svg
        viewBox="0 0 1000 1000"
        preserveAspectRatio="none"
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 z-20 h-full w-full"
      >
        <defs>
          <filter
            id={glowFilterId}
            filterUnits="userSpaceOnUse"
            x="-60"
            y="-60"
            width="1120"
            height="1120"
          >
            <feGaussianBlur stdDeviation="5.5" />
          </filter>
        </defs>
        <motion.line
          x1={svgX1}
          y1={0}
          x2={svgX2}
          y2={1000}
          stroke="rgba(0,0,0,0.22)"
          strokeWidth={4}
          vectorEffect="non-scaling-stroke"
          style={{ opacity: bladeVisibility }}
        />
        <motion.line
          x1={svgX1}
          y1={0}
          x2={svgX2}
          y2={1000}
          stroke="rgba(255,255,255,0.45)"
          strokeWidth={1.25}
          vectorEffect="non-scaling-stroke"
          style={{ opacity: bladeVisibility }}
        />
        <motion.line
          x1={svgX1}
          y1={0}
          x2={svgX2}
          y2={1000}
          stroke="#FF6A2B"
          strokeWidth={10}
          filter={`url(#${glowFilterId})`}
          vectorEffect="non-scaling-stroke"
          style={{ opacity: glowOrangeOpacity }}
        />
        <motion.line
          x1={svgX1}
          y1={0}
          x2={svgX2}
          y2={1000}
          stroke="#FF6A2B"
          strokeWidth={2}
          vectorEffect="non-scaling-stroke"
          style={{ opacity: coreOrangeOpacity }}
        />
      </svg>

      {/* Interactive Foreground Controls (Unclipped z-30) */}
      <div className="relative z-30 h-full w-full">
        <HeroLayerFrame>
          <h1 className="sr-only">选择界面外观</h1>

          {/* Theme Choice Cards */}
          <div
            role="radiogroup"
            aria-label="选择界面外观主题"
            onKeyDown={handleRadioKeyDown}
            className="grid h-[126px] w-full grid-cols-2 gap-4"
          >
            <ThemeChoiceCard
              ref={darkBtnRef}
              choice="dark"
              selected={selectedTheme === "dark"}
              reducedMotion={reducedMotion}
              onHoverChange={(isOver) => setHovered(isOver ? "dark" : null)}
              onSelect={() => onSelectTheme("dark")}
            />
            <ThemeChoiceCard
              ref={lightBtnRef}
              choice="light"
              selected={selectedTheme === "light"}
              reducedMotion={reducedMotion}
              onHoverChange={(isOver) => setHovered(isOver ? "light" : null)}
              onSelect={() => onSelectTheme("light")}
            />
          </div>

          {/* Floating Bottom Action Dock */}
          <div className="mt-6 flex h-[46px] w-full items-center justify-center">
            <div
              className={cn(
                "flex h-[46px] items-center gap-3 rounded-full border px-4 backdrop-blur-md transition-[background-color,border-color,color,box-shadow] duration-300",
                dockClass
              )}
            >
              {/* Step progress dots (step 1 of 4 active) */}
              <div className="flex items-center gap-1.5" aria-label={`第 1 步，共 ${stepCount} 步`}>
                {Array.from({ length: stepCount }, (_, idx) => (
                  <span
                    key={idx}
                    className={cn(
                      "h-1.5 rounded-[1px] transition-all duration-300",
                      idx === 0 ? "w-6 bg-[#FF6A2B]" : "w-1.5 bg-current opacity-25"
                    )}
                  />
                ))}
              </div>

              <span className="h-3.5 w-px bg-current opacity-15" aria-hidden="true" />

              <AnimatePresence mode="wait" initial={false}>
                {selectedTheme === null ? (
                  <motion.div
                    key="unselected"
                    initial={reducedMotion ? false : { opacity: 0, y: 4 }}
                    animate={{ opacity: 1, y: 0 }}
                    exit={reducedMotion ? { opacity: 0 } : { opacity: 0, y: -4 }}
                    transition={{ duration: 0.16, ease: [0.2, 0, 0, 1] }}
                    className="flex items-center"
                  >
                    <button
                      type="button"
                      onClick={onContinue}
                      className="inline-flex cursor-default items-center gap-1 rounded-full px-2 py-1 text-xs font-medium opacity-80 transition-opacity hover:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#FF6A2B]"
                    >
                      跳过
                      <ArrowRight size={12} />
                    </button>
                  </motion.div>
                ) : (
                  <motion.div
                    key="selected"
                    initial={reducedMotion ? false : { opacity: 0, y: 4 }}
                    animate={{ opacity: 1, y: 0 }}
                    exit={reducedMotion ? { opacity: 0 } : { opacity: 0, y: -4 }}
                    transition={{ duration: 0.18, ease: [0.2, 0, 0, 1] }}
                    className="flex items-center gap-2"
                  >
                    <SimpleTooltip content="对比分屏" side="top">
                      <button
                        type="button"
                        onClick={onResetSplit}
                        aria-label="对比分屏"
                        className="inline-flex h-8 w-8 cursor-default items-center justify-center rounded-full opacity-75 transition-[opacity,background-color] hover:bg-current/8 hover:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#FF6A2B]"
                      >
                        <SplitHorizontal size={15} />
                      </button>
                    </SimpleTooltip>
                    <Button
                      variant="brand"
                      onClick={onContinue}
                      className="h-8 rounded-full px-4 text-xs font-semibold shadow-[0_2px_10px_-2px_rgba(255,106,43,0.45)]"
                    >
                      继续
                      <ArrowRight size={13} />
                    </Button>
                  </motion.div>
                )}
              </AnimatePresence>
            </div>
          </div>
        </HeroLayerFrame>
      </div>
    </div>
  );
}

function HeroLayerFrame({ children }: { children: React.ReactNode }) {
  return (
    <div className="absolute inset-0 flex h-full w-full flex-col items-center justify-center px-8 pt-10 pb-6">
      <div className="flex w-full max-w-[460px] flex-col items-center">{children}</div>
    </div>
  );
}

interface ThemeChoiceCardProps {
  choice: HeroThemeChoice;
  selected: boolean;
  reducedMotion: boolean;
  onHoverChange: (hovered: boolean) => void;
  onSelect: () => void;
}

const ThemeChoiceCard = React.forwardRef<HTMLButtonElement, ThemeChoiceCardProps>(
  ({ choice, selected, reducedMotion, onHoverChange, onSelect }, ref) => {
    const [isHovered, setIsHovered] = React.useState(false);
    const isDark = choice === "dark";

    const swatches = isDark
      ? ["#0A0A0B", "#161618", "#262629", "#FF6A2B"]
      : ["#F3F4F6", "#FFFFFF", "#E2E4E8", "#FF5A1F"];

    const handleEnter = () => {
      setIsHovered(true);
      onHoverChange(true);
    };

    const handleLeave = () => {
      setIsHovered(false);
      onHoverChange(false);
    };

    return (
      <motion.button
        ref={ref}
        type="button"
        role="radio"
        aria-checked={selected}
        onClick={onSelect}
        onMouseEnter={handleEnter}
        onMouseLeave={handleLeave}
        onFocus={handleEnter}
        onBlur={handleLeave}
        whileHover={reducedMotion ? undefined : { y: -3 }}
        whileTap={reducedMotion ? undefined : { scale: 0.985 }}
        transition={{ type: "spring", stiffness: 420, damping: 30 }}
        className={cn(
          "group relative flex h-full w-full cursor-default flex-col justify-between rounded-2xl border p-4 text-left backdrop-blur-md transition-[border-color,box-shadow,background-color] duration-200 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#FF6A2B]",
          isDark
            ? "bg-[#141416]/92 text-[#F2F2F0]"
            : "bg-white/94 text-[#141517]",
          selected
            ? isDark
              ? "border-[#FF6A2B] shadow-[0_0_0_1px_#FF6A2B,0_16px_36px_-14px_rgba(255,106,43,0.38)]"
              : "border-[#FF5A1F] shadow-[0_0_0_1px_#FF5A1F,0_16px_36px_-14px_rgba(255,90,31,0.28)]"
            : isDark
              ? "border-[#303036] shadow-[0_12px_28px_-14px_rgba(0,0,0,0.65),inset_0_1px_0_rgba(255,255,255,0.05)] hover:border-[#4A4A52]"
              : "border-[#CFD3DA] shadow-[0_12px_28px_-14px_rgba(15,23,42,0.14),inset_0_1px_0_rgba(255,255,255,0.9)] hover:border-[#A8ADB8]"
        )}
      >
        {/* Top Row: Icon Badge + Compact Check Circle */}
        <div className="flex w-full items-center justify-between">
          <div
            className={cn(
              "inline-flex h-8 w-8 items-center justify-center rounded-lg border transition-colors",
              isDark
                ? "border-[#2B2B31] bg-[#1E1E22] text-[#F2F2F0]"
                : "border-[#E2E4E8] bg-[#F3F4F6] text-[#141517]",
              selected &&
                (isDark
                  ? "border-[#FF6A2B]/50 bg-[#FF6A2B]/14 text-[#FF6A2B]"
                  : "border-[#FF5A1F]/40 bg-[#FF5A1F]/10 text-[#FF5A1F]")
            )}
          >
            <motion.span
              animate={
                reducedMotion
                  ? undefined
                  : { rotate: isHovered ? (isDark ? -12 : 22) : 0 }
              }
              transition={{ type: "spring", stiffness: 320, damping: 20 }}
              className="inline-flex items-center justify-center"
            >
              {isDark ? <Moon size={16} weight="fill" /> : <Sun size={16} weight="fill" />}
            </motion.span>
          </div>

          <AnimatePresence initial={false}>
            {selected ? (
              <motion.span
                key="checked"
                initial={reducedMotion ? false : { scale: 0.6, opacity: 0 }}
                animate={{ scale: 1, opacity: 1 }}
                exit={reducedMotion ? { opacity: 0 } : { scale: 0.6, opacity: 0 }}
                transition={{ type: "spring", stiffness: 460, damping: 26 }}
                className={cn(
                  "inline-flex h-5 w-5 items-center justify-center rounded-full",
                  isDark ? "bg-[#FF6A2B] text-[#0A0A0B]" : "bg-[#FF5A1F] text-[#141517]"
                )}
              >
                <Check size={11} weight="bold" />
              </motion.span>
            ) : null}
          </AnimatePresence>
        </div>

        {/* Middle Title + Hex */}
        <div className="flex items-baseline justify-between gap-2">
          <span className="text-[17px] font-semibold tracking-[-0.02em]">
            {isDark ? "Obsidian" : "Aluminium"}
          </span>
          <span
            className={cn(
              "font-mono text-[10.5px]",
              isDark ? "text-[#8A8A90]" : "text-[#6E737D]"
            )}
          >
            {isDark ? "#0A0A0B" : "#F3F4F6"}
          </span>
        </div>

        {/* Bottom Real Swatch Bar */}
        <div className="flex items-center gap-1.5">
          {swatches.map((hex) => (
            <span
              key={hex}
              className={cn(
                "h-2 flex-1 rounded-[2px] border",
                isDark ? "border-white/10" : "border-black/10"
              )}
              style={{ backgroundColor: hex }}
            />
          ))}
        </div>
      </motion.button>
    );
  }
);
ThemeChoiceCard.displayName = "ThemeChoiceCard";

/**
 * Pure, deterministic visual replica of NeatSay's Main Interface (Rail + Dashboard Bento Grid).
 * Strictly uses scoped CSS variables (no Tailwind `dark:` variants) so light/dark never bleed.
 */
function MainUiPreview({ surface }: { surface: HeroThemeChoice }) {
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
        <div className="flex h-8 items-center justify-between">
          <span className="text-xl font-semibold tracking-[-0.01em] text-ink">使用统计</span>
          <span className="meta">2026.12.07 · MON</span>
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
