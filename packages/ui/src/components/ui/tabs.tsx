import {
  TabsList as UiTabsList,
  TabsTab as UiTabsTab,
} from "@ui-sdk/react/tabs";
import * as React from "react";
import { cn } from "../../lib/utils";

export { Tabs, TabsPanel } from "@ui-sdk/react/tabs";

export function TabsList({
  className,
  ...props
}: React.ComponentProps<typeof UiTabsList>) {
  return (
    <UiTabsList
      className={cn(
        "grid w-full grid-cols-2 gap-1 rounded-lg border border-white/10 bg-[#141619] p-1",
        className,
      )}
      {...props}
    />
  );
}

export function TabsTrigger({
  className,
  ...props
}: React.ComponentProps<typeof UiTabsTab>) {
  return (
    <UiTabsTab
      className={cn(
        "inline-flex items-center justify-center rounded-md px-3 py-1.5 text-xs font-medium text-zinc-400 transition-colors hover:text-zinc-200 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/20 data-[selected]:bg-[#2c2f36] data-[selected]:text-white cursor-pointer",
        className,
      )}
      {...props}
    />
  );
}
