import { cn } from "@/lib/utils";

/**
 * NeatSay brand mark — renders the Blender 5.3 Porcelain Obsidian Matrix app icon directly.
 */
export function BrandMark({
  size = 26,
  className,
}: {
  size?: number;
  className?: string;
}) {
  return (
    <span
      style={{ width: size, height: size }}
      aria-hidden="true"
      className={cn(
        "relative inline-flex shrink-0 select-none items-center justify-center",
        className
      )}
    >
      <img
        src="/app-icon.png"
        alt=""
        width={size}
        height={size}
        draggable={false}
        className="h-full w-full object-contain drop-shadow-[0_1px_2.5px_rgba(15,23,42,0.14)] dark:drop-shadow-[0_2px_4px_rgba(0,0,0,0.45)]"
      />
    </span>
  );
}
