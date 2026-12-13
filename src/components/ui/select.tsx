import * as React from "react";
import { Select as BaseSelect } from "@base-ui/react/select";
import { CaretUpDown, Check } from "@phosphor-icons/react";
import { motion, useReducedMotion } from "motion/react";
import { cn } from "@/lib/utils";

export interface SelectOption {
  value: string;
  label: string;
}

interface SelectProps {
  value: string;
  onValueChange: (value: string) => void;
  options: SelectOption[];
  placeholder?: string;
  className?: string;
}

const HIGHLIGHT_SPRING = {
  type: "spring" as const,
  stiffness: 620,
  damping: 42,
  mass: 0.7,
};

export function Select({
  value,
  onValueChange,
  options,
  placeholder = "请选择",
  className,
}: SelectProps) {
  const current = options.find((o) => o.value === value);
  const highlightId = React.useId();
  const reducedMotion = useReducedMotion();
  const [highlighted, setHighlighted] = React.useState<string | null>(null);

  return (
    <BaseSelect.Root
      value={value}
      onValueChange={(next) => {
        if (typeof next === "string") onValueChange(next);
      }}
      onOpenChange={(open) => {
        if (open) setHighlighted(value);
      }}
      onOpenChangeComplete={(open) => {
        if (!open) setHighlighted(null);
      }}
    >
      <BaseSelect.Trigger
        className={cn(
          "group inline-flex h-9 w-full cursor-default items-center justify-between gap-2 rounded-lg border border-line-2/85 bg-mod px-3 text-[12.5px] font-medium text-ink select-none",
          "shadow-[0_1px_2px_rgba(20,21,23,0.04),inset_0_1px_0_rgba(255,255,255,0.65)]",
          "hover:border-line-2 hover:bg-mod-2/55",
          "data-[popup-open]:border-line-2 data-[popup-open]:bg-mod-2/70 data-[popup-open]:shadow-[inset_0_1px_2px_rgba(20,21,23,0.05)]",
          "dark:border-line-2/70 dark:bg-mod-2/60 dark:shadow-[0_1px_2px_rgba(0,0,0,0.28),inset_0_1px_0_rgba(255,255,255,0.04)]",
          "dark:hover:border-line-2 dark:hover:bg-mod-2",
          "dark:data-[popup-open]:border-line-2 dark:data-[popup-open]:bg-bg/80 dark:data-[popup-open]:shadow-[inset_0_1px_2px_rgba(0,0,0,0.45)]",
          "transition-[background-color,border-color,box-shadow,scale] duration-150 active:scale-[0.99] motion-reduce:active:scale-100",
          "focus-visible:border-acc/70 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-acc/25",
          className
        )}
      >
        <BaseSelect.Value className="truncate text-left">
          {current ? current.label : placeholder}
        </BaseSelect.Value>
        <BaseSelect.Icon className="shrink-0 text-ink-3 transition-colors duration-150 group-hover:text-ink-2 group-data-[popup-open]:text-ink">
          <CaretUpDown size={13} />
        </BaseSelect.Icon>
      </BaseSelect.Trigger>
      <BaseSelect.Portal>
        <BaseSelect.Positioner
          sideOffset={6}
          align="end"
          alignItemWithTrigger={false}
          collisionPadding={12}
          className="z-50"
        >
          <BaseSelect.Popup
            className={cn(
              "ns-popup min-w-[var(--anchor-width)] max-w-[var(--available-width)] max-h-[min(16rem,var(--available-height))] overflow-y-auto rounded-xl border border-line/90 bg-mod/95 p-1 text-ink backdrop-blur-xl outline-none",
              "shadow-[0_10px_28px_-6px_rgba(20,21,23,0.14),0_2px_6px_-1px_rgba(20,21,23,0.06),inset_0_1px_0_rgba(255,255,255,0.85)]",
              "dark:border-line-2/75 dark:bg-[#1C1C20]/95 dark:shadow-[0_18px_40px_-10px_rgba(0,0,0,0.72),0_2px_8px_rgba(0,0,0,0.45),inset_0_1px_0_rgba(255,255,255,0.08)]"
            )}
          >
            <BaseSelect.List
              className="space-y-0.5"
              onPointerLeave={() => setHighlighted(null)}
            >
              {options.map((opt) => {
                const isHighlighted = highlighted === opt.value;
                return (
                  <BaseSelect.Item
                    key={opt.value}
                    value={opt.value}
                    onPointerMove={() => {
                      if (highlighted !== opt.value) setHighlighted(opt.value);
                    }}
                    onFocus={() => setHighlighted(opt.value)}
                    className={cn(
                      "group/item relative flex cursor-default items-center justify-between gap-2.5 rounded-lg px-2.5 py-1.5 text-[12.5px] text-ink-2 outline-none select-none",
                      "transition-colors duration-100",
                      "data-[highlighted]:text-ink data-[selected]:font-medium data-[selected]:text-ink"
                    )}
                  >
                    {isHighlighted ? (
                      <motion.span
                        layoutId={`ns-sel-${highlightId}`}
                        transition={reducedMotion ? { duration: 0 } : HIGHLIGHT_SPRING}
                        style={{ borderRadius: 8 }}
                        className="pointer-events-none absolute inset-0 bg-mod-2 shadow-[inset_0_0_0_1px_rgba(20,21,23,0.05)] dark:bg-[#27272B] dark:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.07)]"
                      />
                    ) : null}
                    <BaseSelect.ItemText className="relative z-10 min-w-0 truncate transition-transform duration-100 group-active/item:scale-[0.985] motion-reduce:group-active/item:scale-100">
                      {opt.label}
                    </BaseSelect.ItemText>
                    <BaseSelect.ItemIndicator className="relative z-10 shrink-0 text-acc">
                      <Check size={13} weight="bold" />
                    </BaseSelect.ItemIndicator>
                  </BaseSelect.Item>
                );
              })}
            </BaseSelect.List>
          </BaseSelect.Popup>
        </BaseSelect.Positioner>
      </BaseSelect.Portal>
    </BaseSelect.Root>
  );
}
