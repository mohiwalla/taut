import {
  Switch as UiSwitch,
  SwitchThumb as UiSwitchThumb,
} from "@ui-sdk/react/switch";
import * as React from "react";
import { cn } from "../../lib/utils";

export function Switch({
  className,
  ...props
}: React.ComponentProps<typeof UiSwitch>) {
  return (
    <UiSwitch
      className={cn(
        "peer inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full border border-white/15 bg-zinc-800 p-0.5 transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/25 data-[checked]:border-emerald-500 data-[checked]:bg-[#007a5a] disabled:cursor-not-allowed disabled:opacity-50",
        className,
      )}
      {...props}
    >
      <UiSwitchThumb className="pointer-events-none block h-3.5 w-3.5 rounded-full bg-white shadow-xs transition-transform data-[checked]:translate-x-4" />
    </UiSwitch>
  );
}
