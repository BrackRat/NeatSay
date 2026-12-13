import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "@/lib/utils";

const buttonVariants = cva(
  "inline-flex items-center justify-center gap-2 whitespace-nowrap rounded-lg text-[12.5px] font-medium transition-[background-color,border-color,color,box-shadow,scale] duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-acc/35 disabled:pointer-events-none disabled:opacity-45 active:scale-[0.985] motion-reduce:active:scale-100 cursor-default select-none",
  {
    variants: {
      variant: {
        default:
          "bg-ink text-bg shadow-[0_1px_2px_rgba(0,0,0,0.14)] hover:bg-ink/90",
        brand:
          "bg-acc text-on-acc shadow-[0_1px_2px_rgba(0,0,0,0.14),inset_0_1px_0_rgba(255,255,255,0.18)] hover:bg-acc/92",
        outline:
          "border border-line-2/85 bg-mod text-ink shadow-[0_1px_2px_rgba(0,0,0,0.04),inset_0_1px_0_rgba(255,255,255,0.4)] dark:shadow-[0_1px_2px_rgba(0,0,0,0.25),inset_0_1px_0_rgba(255,255,255,0.03)] hover:bg-mod-2",
        secondary:
          "border border-line/70 bg-mod-2 text-ink hover:bg-line/70",
        ghost:
          "text-ink-2 hover:bg-mod-2 hover:text-ink",
        destructive:
          "bg-err text-bg shadow-[0_1px_2px_rgba(0,0,0,0.14)] hover:bg-err/90",
      },
      size: {
        default: "h-8.5 px-3.5",
        sm: "h-7.5 rounded-md px-2.5 text-xs",
        lg: "h-9.5 rounded-lg px-4 text-[13px]",
        icon: "h-8 w-8 rounded-lg text-ink-2 hover:bg-mod-2 hover:text-ink",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "default",
    },
  }
);

export interface ButtonProps
  extends React.ButtonHTMLAttributes<HTMLButtonElement>,
    VariantProps<typeof buttonVariants> {}

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  ({ className, variant, size, type = "button", ...props }, ref) => (
    <button
      ref={ref}
      type={type}
      className={cn(buttonVariants({ variant, size, className }))}
      {...props}
    />
  )
);
Button.displayName = "Button";
