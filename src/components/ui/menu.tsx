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
            "min-w-44 max-w-[var(--available-width)] max-h-[min(16rem,var(--available-height))] overflow-y-auto rounded-xl border border-line-2/80 bg-mod p-1 text-ink shadow-[0_12px_32px_-8px_rgba(0,0,0,0.2),0_2px_6px_rgba(0,0,0,0.08)] dark:shadow-[0_16px_40px_-10px_rgba(0,0,0,0.65)] outline-none transition-[opacity,transform] duration-150 ease-out data-[starting-style]:scale-95 data-[starting-style]:opacity-0 data-[ending-style]:scale-95 data-[ending-style]:opacity-0",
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
        "flex cursor-default items-center gap-2 rounded-lg px-2.5 py-1.5 text-xs font-medium outline-none transition-colors data-[highlighted]:bg-mod-2",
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
