import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "@/lib/utils";

const badgeVariants = cva(
  "inline-flex h-5 items-center gap-1 rounded-full px-2 text-[11px] font-medium leading-none tracking-tight select-none",
  {
    variants: {
      variant: {
        neutral: "border border-line/90 bg-mod-2/80 text-ink-2",
        brand: "border border-acc/25 bg-acc text-on-acc",
        success: "border border-line/90 bg-mod-2 text-ink",
        warning: "border border-acc/25 bg-acc-soft text-acc",
      },
    },
    defaultVariants: {
      variant: "neutral",
    },
  }
);

export interface BadgeProps
  extends React.HTMLAttributes<HTMLSpanElement>,
    VariantProps<typeof badgeVariants> {}

export function Badge({ className, variant, ...props }: BadgeProps) {
  return (
    <span className={cn(badgeVariants({ variant, className }))} {...props} />
  );
}
