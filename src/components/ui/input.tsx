import * as React from "react";
import { cn } from "@/lib/utils";

export type InputProps = React.InputHTMLAttributes<HTMLInputElement>;

export const Input = React.forwardRef<HTMLInputElement, InputProps>(
  ({ className, type = "text", ...props }, ref) => (
    <input
      ref={ref}
      type={type}
      className={cn(
        "flex h-9 w-full rounded-lg border border-line-2/85 bg-bg/75 px-3 py-1.5 text-[13px] text-ink shadow-[inset_0_1px_2px_rgba(0,0,0,0.04)] transition-[border-color,box-shadow,background-color] placeholder:text-ink-4 focus-visible:border-acc/70 focus-visible:bg-mod focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-acc/20 disabled:cursor-not-allowed disabled:opacity-45",
        className
      )}
      {...props}
    />
  )
);
Input.displayName = "Input";
