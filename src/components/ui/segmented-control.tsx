import * as React from "react";
import { motion, useReducedMotion } from "motion/react";
import { cn } from "@/lib/utils";

export interface SegmentedOption<T extends string | number> {
  value: T;
  label: React.ReactNode | ((active: boolean) => React.ReactNode);
  disabled?: boolean;
}

export interface SegmentedControlProps<T extends string | number> {
  value: T;
  onChange: (value: T) => void;
  options: readonly SegmentedOption<T>[];
  "aria-label"?: string;
  size?: "sm" | "default";
  className?: string;
  itemClassName?: string;
}

const THUMB_SPRING = {
  type: "spring" as const,
  stiffness: 520,
  damping: 38,
  mass: 0.8,
};

/**
 * Machined segmented switch matching NeatSay's "印版 · 仪表" aesthetic:
 * recessed trough, elevated tactile thumb with spring slide, and hairline
 * dividers between inactive neighbors.
 */
export function SegmentedControl<T extends string | number>({
  value,
  onChange,
  options,
  "aria-label": ariaLabel,
  size = "default",
  className,
  itemClassName,
}: SegmentedControlProps<T>) {
  const thumbId = React.useId();
  const reducedMotion = useReducedMotion();
  const buttonRefs = React.useRef<(HTMLButtonElement | null)[]>([]);
  const activeIndex = options.findIndex((o) => o.value === value);

  const handleKeyDown = (e: React.KeyboardEvent, index: number) => {
    const step =
      e.key === "ArrowRight" || e.key === "ArrowDown"
        ? 1
        : e.key === "ArrowLeft" || e.key === "ArrowUp"
          ? -1
          : 0;
    if (step === 0 && e.key !== "Home" && e.key !== "End") return;

    e.preventDefault();
    const len = options.length;
    let next =
      e.key === "Home"
        ? 0
        : e.key === "End"
          ? len - 1
          : (index + step + len) % len;

    for (let tries = 0; tries < len; tries++) {
      const opt = options[next];
      if (opt && !opt.disabled) {
        if (opt.value !== value) onChange(opt.value);
        buttonRefs.current[next]?.focus();
        return;
      }
      next = (next + (step || 1) + len) % len;
    }
  };

  return (
    <div
      role="radiogroup"
      aria-label={ariaLabel}
      className={cn(
        "relative inline-flex items-center rounded-[8px] border border-line/85 bg-mod-2 p-[3px] select-none",
        "shadow-[inset_0_1px_2px_rgba(20,21,23,0.06)]",
        "dark:border-line/80 dark:bg-bg/85 dark:shadow-[inset_0_1px_2.5px_rgba(0,0,0,0.55)]",
        className
      )}
    >
      {options.map((opt, index) => {
        const active = opt.value === value;
        const showDivider =
          index > 0 && activeIndex !== index && activeIndex !== index - 1;
        const content =
          typeof opt.label === "function" ? opt.label(active) : opt.label;

        return (
          <React.Fragment key={String(opt.value)}>
            {index > 0 ? (
              <span
                aria-hidden="true"
                className={cn(
                  "pointer-events-none h-3 w-px shrink-0 bg-line-2/75 transition-opacity duration-150 dark:bg-line/90",
                  showDivider ? "opacity-100" : "opacity-0"
                )}
              />
            ) : null}
            <button
              ref={(el) => {
                buttonRefs.current[index] = el;
              }}
              type="button"
              role="radio"
              aria-checked={active}
              disabled={opt.disabled}
              tabIndex={active || (activeIndex === -1 && index === 0) ? 0 : -1}
              onClick={() => {
                if (!active && !opt.disabled) onChange(opt.value);
              }}
              onKeyDown={(e) => handleKeyDown(e, index)}
              className={cn(
                "group relative inline-flex cursor-default items-center justify-center rounded-[5px] font-medium whitespace-nowrap",
                "transition-colors duration-150",
                "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-acc/35",
                "disabled:pointer-events-none disabled:opacity-45",
                size === "sm"
                  ? "h-6 px-2.5 text-[11.5px]"
                  : "px-2.5 py-1 text-xs",
                active ? "text-ink" : "text-ink-3 hover:text-ink-2",
                itemClassName
              )}
            >
              {active ? (
                <motion.span
                  layoutId={`ns-seg-${thumbId}`}
                  transition={reducedMotion ? { duration: 0 } : THUMB_SPRING}
                  style={{ borderRadius: 5 }}
                  className={cn(
                    "pointer-events-none absolute inset-0 bg-mod",
                    "shadow-[0_1px_2px_rgba(20,21,23,0.08),0_0.5px_0.5px_rgba(20,21,23,0.04),inset_0_0_0_1px_rgba(20,21,23,0.08),inset_0_1px_0_rgba(255,255,255,0.9)]",
                    "dark:bg-[#27272B] dark:shadow-[0_1px_3px_rgba(0,0,0,0.5),0_0.5px_0.5px_rgba(0,0,0,0.4),inset_0_0_0_1px_rgba(255,255,255,0.09),inset_0_1px_0_rgba(255,255,255,0.12)]"
                  )}
                />
              ) : null}
              <span
                className={cn(
                  "relative z-10 inline-flex items-center gap-1.5 transition-transform duration-150",
                  "group-active:scale-[0.97] motion-reduce:group-active:scale-100"
                )}
              >
                {content}
              </span>
            </button>
          </React.Fragment>
        );
      })}
    </div>
  );
}
