import * as React from "react";
import { Menu as BaseMenu } from "@base-ui/react/menu";
import { cn } from "@/lib/utils";

export const MenuRoot = BaseMenu.Root;
export const MenuTrigger = BaseMenu.Trigger;

export function MenuContent({
  children,
  className,
  align = "end",
}: {
  children: React.ReactNode;
  className?: string;
  align?: "start" | "center" | "end";
}) {
  return (
    <BaseMenu.Portal>
      <BaseMenu.Positioner sideOffset={6} align={align} collisionPadding={12} className="z-50">
        <BaseMenu.Popup
          className={cn(
            "ns-popup min-w-44 max-w-[var(--available-width)] max-h-[min(16rem,var(--available-height))] overflow-y-auto rounded-xl border border-line/90 bg-mod/95 p-1 text-ink backdrop-blur-xl outline-none",
            "shadow-[0_10px_28px_-6px_rgba(20,21,23,0.14),0_2px_6px_-1px_rgba(20,21,23,0.06),inset_0_1px_0_rgba(255,255,255,0.85)]",
            "dark:border-line-2/75 dark:bg-[#1C1C20]/95 dark:shadow-[0_18px_40px_-10px_rgba(0,0,0,0.72),0_2px_8px_rgba(0,0,0,0.45),inset_0_1px_0_rgba(255,255,255,0.08)]",
            className
          )}
        >
          {children}
        </BaseMenu.Popup>
      </BaseMenu.Positioner>
    </BaseMenu.Portal>
  );
}

export function MenuItem({
  children,
  className,
  onClick,
  destructive,
}: {
  children: React.ReactNode;
  className?: string;
  onClick?: () => void;
  destructive?: boolean;
}) {
  return (
    <BaseMenu.Item
      onClick={onClick}
      className={cn(
        "flex cursor-default items-center gap-2 rounded-lg px-2.5 py-1.5 text-xs font-medium outline-none select-none transition-[background-color,color,scale] duration-100 active:scale-[0.985] motion-reduce:active:scale-100 data-[highlighted]:bg-mod-2 data-[highlighted]:shadow-[inset_0_0_0_1px_rgba(20,21,23,0.05)] dark:data-[highlighted]:bg-[#27272B] dark:data-[highlighted]:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.07)]",
        destructive
          ? "text-err"
          : "text-foreground",
        className
      )}
    >
      {children}
    </BaseMenu.Item>
  );
}
