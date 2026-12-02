import {
  Radio as UiRadio,
  RadioGroup as UiRadioGroup,
  RadioIndicator as UiRadioIndicator,
} from "@ui-sdk/react/radio";
import * as React from "react";
import { cn } from "../../lib/utils";

export function RadioGroup({
  className,
  ...props
}: React.ComponentProps<typeof UiRadioGroup>) {
  return (
    <UiRadioGroup className={cn("flex flex-col gap-2.5", className)} {...props} />
  );
}

export function Radio({
  className,
  ...props
}: React.ComponentProps<typeof UiRadio>) {
  return (
    <UiRadio
      className={cn(
        "mt-0.5 inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded-full border border-zinc-500 bg-transparent transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/25 data-[checked]:border-[#1d9bd1]",
        className,
      )}
      {...props}
    >
      <UiRadioIndicator className="h-2 w-2 rounded-full bg-[#1d9bd1]" />
    </UiRadio>
  );
}
