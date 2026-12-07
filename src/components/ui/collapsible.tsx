import * as React from "react";
import { Collapsible as BaseCollapsible } from "@base-ui/react/collapsible";
import { CaretDown } from "@phosphor-icons/react";
import { cn } from "@/lib/utils";

export function CollapsibleSection({
  title,
  subtitle,
  defaultOpen = false,
  children,
  className,
}: {
  title: string;
  subtitle?: string;
  defaultOpen?: boolean;
  children: React.ReactNode;
  className?: string;
}) {
  const [open, setOpen] = React.useState(defaultOpen);

  return (
    <BaseCollapsible.Root
      open={open}
      onOpenChange={setOpen}
      className={cn(
        "rounded-xl border border-line/90 bg-mod shadow-[0_1px_2px_rgba(0,0,0,0.04),inset_0_1px_0_rgba(255,255,255,0.45)] dark:shadow-[0_1px_3px_rgba(0,0,0,0.28),inset_0_1px_0_rgba(255,255,255,0.03)]",
        className
      )}
    >
      <BaseCollapsible.Trigger className="flex w-full cursor-default items-center justify-between gap-3 rounded-xl px-4 py-3 text-left transition-colors hover:bg-mod-2/50 select-none">
        <div>
          <div className="text-xs font-medium text-foreground">{title}</div>
          {subtitle ? (
            <div className="mt-0.5 text-[11px] text-muted-foreground">
              {subtitle}
            </div>
          ) : null}
        </div>
        <CaretDown
          size={14}
          className={cn(
            "shrink-0 text-muted-foreground transition-transform duration-200",
            open && "rotate-180"
          )}
        />
      </BaseCollapsible.Trigger>
      <BaseCollapsible.Panel className="overflow-hidden border-t border-line px-4 py-3.5">
        {children}
      </BaseCollapsible.Panel>
    </BaseCollapsible.Root>
  );
}
