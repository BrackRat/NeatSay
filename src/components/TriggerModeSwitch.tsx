import { HandGrabbing, HandTap, type Icon } from "@phosphor-icons/react";
import type { TriggerMode } from "@/lib/types";
import { cn } from "@/lib/utils";

const MODES: { id: TriggerMode; label: string; icon: Icon }[] = [
  { id: "toggle", label: "按下切换", icon: HandTap },
  { id: "hold", label: "按住说话", icon: HandGrabbing },
];

/** Segmented switch between tap-to-toggle and hold-to-talk dictation. */
export function TriggerModeSwitch({
  value,
  onChange,
  className,
}: {
  value: TriggerMode;
  onChange: (mode: TriggerMode) => void;
  className?: string;
}) {
  return (
    <div
      role="radiogroup"
      aria-label="说话模式"
      className={cn("inline-flex gap-0.5 rounded-md bg-mod-2 p-0.5", className)}
    >
      {MODES.map(({ id, label, icon: ModeIcon }) => {
        const active = value === id;
        return (
          <button
            key={id}
            type="button"
            role="radio"
            aria-checked={active}
            onClick={() => {
              if (!active) onChange(id);
            }}
            className={cn(
              "inline-flex cursor-default items-center gap-1.5 rounded-md px-3 py-1 text-xs font-medium transition-colors",
              active
                ? "bg-mod text-ink shadow-[inset_0_0_0_1px_var(--line-2)]"
                : "text-muted-foreground hover:text-foreground"
            )}
          >
            <ModeIcon size={14} weight={active ? "fill" : "regular"} />
            {label}
          </button>
        );
      })}
    </div>
  );
}
