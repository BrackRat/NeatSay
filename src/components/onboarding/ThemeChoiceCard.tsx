import * as React from "react";
import { AnimatePresence, motion } from "motion/react";
import { Check, Moon, Sun } from "@phosphor-icons/react";
import { type HeroThemeChoice } from "@/lib/themeSplit";
import { cn } from "@/lib/utils";

interface ThemeChoiceCardProps {
  choice: HeroThemeChoice;
  selected: boolean;
  reducedMotion: boolean;
  onHoverChange: (hovered: boolean) => void;
  onSelect: () => void;
}

export const ThemeChoiceCard = React.forwardRef<HTMLButtonElement, ThemeChoiceCardProps>(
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

