import { Button as UiButton } from "@ui-sdk/react/button";
import { type VariantProps, cva } from "class-variance-authority";
import * as React from "react";
import { cn } from "../../lib/utils";

export const buttonVariants = cva(
  "inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-md text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/25 disabled:pointer-events-none disabled:opacity-45 cursor-pointer select-none",
  {
    variants: {
      variant: {
        default:
          "bg-[#007a5a] text-white shadow-xs hover:bg-[#148567] border border-transparent",
        primary:
          "bg-zinc-100 text-zinc-950 shadow-xs hover:bg-white border border-transparent",
        secondary:
          "bg-zinc-800 text-zinc-100 hover:bg-zinc-700/80 border border-white/10",
        outline:
          "border border-white/12 bg-zinc-900/70 text-zinc-200 hover:bg-zinc-800 hover:text-white",
        ghost:
          "bg-transparent text-zinc-400 hover:bg-white/[0.07] hover:text-zinc-100 border border-transparent",
        destructive:
          "bg-[#e01e5a] text-white shadow-xs hover:bg-[#c8184f] border border-transparent",
      },
      size: {
        default: "h-8 px-3 py-1.5 text-[13px]",
        sm: "h-7 px-2.5 text-xs",
        xs: "h-6 px-2 text-[11.5px]",
        icon: "h-7 w-7 p-0",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "default",
    },
  },
);

export type ShadcnButtonProps = React.ComponentProps<typeof UiButton> &
  VariantProps<typeof buttonVariants>;

export function Button({
  className,
  variant,
  size,
  ...props
}: ShadcnButtonProps) {
  return (
    <UiButton
      className={cn(buttonVariants({ variant, size }), className)}
      {...props}
    />
  );
}
