import { Select as BaseSelect } from "@base-ui/react/select";
import { CaretUpDown, Check } from "@phosphor-icons/react";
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

export function Select({
  value,
  onValueChange,
  options,
  placeholder = "请选择",
  className,
}: SelectProps) {
  const current = options.find((o) => o.value === value);

  return (
    <BaseSelect.Root
      value={value}
      onValueChange={(next) => {
        if (typeof next === "string") onValueChange(next);
      }}
    >
      <BaseSelect.Trigger
        className={cn(
          "inline-flex h-9 w-full items-center justify-between gap-2 rounded-lg border border-line-2/85 bg-mod px-3 text-[13px] text-ink shadow-[0_1px_2px_rgba(0,0,0,0.04),inset_0_1px_0_rgba(255,255,255,0.4)] dark:shadow-[0_1px_2px_rgba(0,0,0,0.25),inset_0_1px_0_rgba(255,255,255,0.03)] transition-colors hover:bg-mod-2 focus-visible:border-acc/70 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-acc/20 cursor-default",
          className
        )}
      >
        <BaseSelect.Value className="truncate text-left">
          {current ? current.label : placeholder}
        </BaseSelect.Value>
        <BaseSelect.Icon className="text-muted-foreground shrink-0">
          <CaretUpDown size={14} />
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
          <BaseSelect.Popup className="min-w-[var(--anchor-width)] max-w-[var(--available-width)] max-h-[min(16rem,var(--available-height))] overflow-y-auto rounded-xl border border-line-2/80 bg-mod p-1 text-ink shadow-[0_12px_32px_-8px_rgba(0,0,0,0.2),0_2px_6px_rgba(0,0,0,0.08)] dark:shadow-[0_16px_40px_-10px_rgba(0,0,0,0.65)] outline-none transition-[opacity,transform] duration-150 ease-out data-[starting-style]:scale-95 data-[starting-style]:opacity-0 data-[ending-style]:scale-95 data-[ending-style]:opacity-0">
            <BaseSelect.List>
              {options.map((opt) => (
                <BaseSelect.Item
                  key={opt.value}
                  value={opt.value}
                  className="flex cursor-default items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-[13px] outline-none transition-colors data-[highlighted]:bg-mod-2 data-[selected]:font-medium"
                >
                  <BaseSelect.ItemText className="min-w-0 truncate">
                    {opt.label}
                  </BaseSelect.ItemText>
                  <BaseSelect.ItemIndicator className="text-acc shrink-0">
                    <Check size={14} />
                  </BaseSelect.ItemIndicator>
                </BaseSelect.Item>
              ))}
            </BaseSelect.List>
          </BaseSelect.Popup>
        </BaseSelect.Positioner>
      </BaseSelect.Portal>
    </BaseSelect.Root>
  );
}
