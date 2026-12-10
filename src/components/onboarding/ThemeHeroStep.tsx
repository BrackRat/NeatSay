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
import { ArrowRight, SplitHorizontal } from "@phosphor-icons/react";
import { Button } from "@/components/ui/button";
import { SimpleTooltip } from "@/components/ui/tooltip";
import {
  computeDiagonalGeometry,
  targetSplitPosition,
  type HeroThemeChoice,
} from "@/lib/themeSplit";
import { cn } from "@/lib/utils";
import { ThemeChoiceCard } from "./ThemeChoiceCard";
import { MainUiPreview } from "./MainUiPreview";

interface ThemeHeroStepProps {
  selectedTheme: HeroThemeChoice | null;
  onSelectTheme: (theme: HeroThemeChoice) => void;
  onResetSplit: () => void;
  onContinue: () => void;
  stepCount: number;
}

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

