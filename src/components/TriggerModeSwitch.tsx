import { HandGrabbing, HandTap, Sparkle, type Icon } from "@phosphor-icons/react";
import { SegmentedControl } from "@/components/ui/segmented-control";
import type { TriggerMode } from "@/lib/types";
import { cn } from "@/lib/utils";

const MODES: { id: TriggerMode; label: string; icon: Icon }[] = [
  { id: "auto", label: "自动识别长短按", icon: Sparkle },
  { id: "toggle", label: "按下切换", icon: HandTap },
  { id: "hold", label: "按住说话", icon: HandGrabbing },
];

const OPTIONS = MODES.map(({ id, label, icon: ModeIcon }) => ({
  value: id,
  label: (active: boolean) => (
    <>
      <ModeIcon
        size={14}
        weight={active ? "fill" : "bold"}
        className={cn(
          "transition-colors duration-150",
          active ? "text-ink" : "text-ink-3 group-hover:text-ink-2"
        )}
      />
      {label}
    </>
  ),
}));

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
    <SegmentedControl
      aria-label="说话模式"
      value={value}
      onChange={onChange}
      options={OPTIONS}
      className={className}
      itemClassName="px-3"
    />
  );
}
