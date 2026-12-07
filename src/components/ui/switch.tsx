import * as React from "react";
import { Switch as BaseSwitch } from "@base-ui/react/switch";
import { cn } from "@/lib/utils";

export interface SwitchProps {
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  disabled?: boolean;
  id?: string;
  "aria-label"?: string;
  className?: string;
}

export const Switch = React.forwardRef<HTMLButtonElement, SwitchProps>(
  ({ checked, onCheckedChange, disabled, id, className, ...props }, ref) => (
    <BaseSwitch.Root
      ref={ref}
      id={id}
      checked={checked}
      onCheckedChange={onCheckedChange}
      disabled={disabled}
      aria-label={props["aria-label"]}
      className={cn(
        "relative inline-flex h-[22px] w-[38px] shrink-0 cursor-default items-center rounded-full p-[3px] transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-acc/35 disabled:cursor-not-allowed disabled:opacity-45",
        checked ? "bg-acc" : "bg-line-2/90",
        className
      )}
    >
      <BaseSwitch.Thumb
        className={cn(
          "pointer-events-none block h-4 w-4 rounded-full bg-white shadow-[0_1px_2px_rgba(0,0,0,0.2)] transition-transform duration-150 ease-out-quint",
          checked ? "translate-x-4" : "translate-x-0"
        )}
      />
    </BaseSwitch.Root>
  )
);
Switch.displayName = "Switch";
