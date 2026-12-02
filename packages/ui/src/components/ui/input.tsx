import { Input as UiInput } from "@ui-sdk/react/input";
import { Textarea as UiTextarea } from "@ui-sdk/react/textarea";
import * as React from "react";
import { cn } from "../../lib/utils";

export function Input({
  className,
  ...props
}: React.ComponentProps<typeof UiInput>) {
  return (
    <UiInput
      className={cn(
        "flex h-9 w-full rounded-md border border-white/12 bg-[#141619] px-3 py-1.5 text-[13px] text-zinc-100 placeholder:text-zinc-500 transition-colors focus:border-white/30 focus:outline-none focus:ring-2 focus:ring-white/10 disabled:cursor-not-allowed disabled:opacity-50",
        className,
      )}
      {...props}
    />
  );
}

export function Textarea({
  className,
  ...props
}: React.ComponentProps<typeof UiTextarea>) {
  return (
    <UiTextarea
      className={cn(
        "flex w-full rounded-md border border-white/12 bg-[#141619] px-3 py-2 text-[13px] text-zinc-100 placeholder:text-zinc-500 transition-colors focus:border-white/30 focus:outline-none focus:ring-2 focus:ring-white/10 disabled:cursor-not-allowed disabled:opacity-50",
        className,
      )}
      {...props}
    />
  );
}

export function Label({
  className,
  ...props
}: React.LabelHTMLAttributes<HTMLLabelElement>) {
  return (
    <label
      className={cn(
        "text-[12.5px] font-medium leading-none text-zinc-200",
        className,
      )}
      {...props}
    />
  );
}
