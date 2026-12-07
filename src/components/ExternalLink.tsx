import * as React from "react";
import { openUrl } from "@/lib/tauri";
import { cn } from "@/lib/utils";

/** A link that opens in the system browser. */
export function ExternalLink({
  href,
  className,
  children,
}: {
  href: string;
  className?: string;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={() => openUrl(href)}
      className={cn(
        "cursor-default text-[11px] font-medium text-brand hover:underline",
        className
      )}
    >
      {children}
    </button>
  );
}
