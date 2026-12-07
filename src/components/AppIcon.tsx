import * as React from "react";
import { getAppIcons } from "@/lib/tauri";
import { cn } from "@/lib/utils";

/** Icons (PNG data URLs) for these exes; exes with no cached icon are absent. */
export function useAppIcons(exes: (string | null | undefined)[]): Record<string, string> {
  const key = Array.from(new Set(exes.filter((e): e is string => !!e))).sort().join("|");
  const [icons, setIcons] = React.useState<Record<string, string>>({});
  React.useEffect(() => {
    if (!key) return;
    let cancelled = false;
    getAppIcons(key.split("|"))
      .then((found) => {
        if (!cancelled) setIcons(found);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [key]);
  return icons;
}

export function AppIcon({
  src,
  name,
  size = 16,
  className,
}: {
  src: string | null | undefined;
  name: string;
  size?: number;
  className?: string;
}) {
  if (!src) return null;
  return (
    <img
      src={src}
      alt={name}
      title={name}
      width={size}
      height={size}
      draggable={false}
      className={cn("inline-block shrink-0 select-none", className)}
      style={{ width: size, height: size }}
    />
  );
}
