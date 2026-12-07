import { Minus, X } from "@phosphor-icons/react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { SimpleTooltip } from "@/components/ui/tooltip";
import { isTauriRuntime } from "@/lib/tauri";

import { cn } from "@/lib/utils";

interface TitleBarProps {
  className?: string;
  tone?: "light" | "dark";
}

export function TitleBar({ className, tone }: TitleBarProps) {
  const handleMinimize = async () => {
    if (!isTauriRuntime()) return;
    await getCurrentWindow().minimize();
  };

  const handleCloseToTray = async () => {
    if (!isTauriRuntime()) return;
    await getCurrentWindow().hide();
  };

  const btnToneClass =
    tone === "light"
      ? "text-[#6E737D] hover:bg-black/[0.06] hover:text-[#141517]"
      : tone === "dark"
        ? "text-[#8A8A90] hover:bg-white/[0.1] hover:text-[#F2F2F0]"
        : "text-ink-3 hover:bg-mod-2 hover:text-ink";

  return (
    <header
      data-tauri-drag-region
      className={cn(
        "flex h-9 w-full shrink-0 items-center justify-end px-2 select-none",
        className
      )}
    >
      <div className="flex items-center gap-0.5">
        <SimpleTooltip content="最小化" side="bottom">
          <button
            type="button"
            onClick={handleMinimize}
            aria-label="最小化"
            className={cn(
              "inline-flex h-7 w-7 cursor-default items-center justify-center rounded-md transition-colors",
              btnToneClass
            )}
          >
            <Minus size={14} />
          </button>
        </SimpleTooltip>
        <SimpleTooltip content="收起到托盘" side="bottom">
          <button
            type="button"
            onClick={handleCloseToTray}
            aria-label="收起到托盘"
            className={cn(
              "inline-flex h-7 w-7 cursor-default items-center justify-center rounded-md transition-colors",
              btnToneClass
            )}
          >
            <X size={14} />
          </button>
        </SimpleTooltip>
      </div>
    </header>
  );
}
