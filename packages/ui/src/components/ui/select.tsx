import {
  Select as UiSelect,
  SelectContent as UiSelectContent,
  SelectItem as UiSelectItem,
  SelectItemIndicator as UiSelectItemIndicator,
  SelectItemText as UiSelectItemText,
  SelectTrigger as UiSelectTrigger,
  SelectValue as UiSelectValue,
} from "@ui-sdk/react/select";
import { CheckIcon, ChevronsUpDownIcon } from "lucide-react";
import * as React from "react";
import { cn } from "../../lib/utils";

export const Select = UiSelect;
export const SelectValue = UiSelectValue;

export function SelectTrigger({
  className,
  children,
  ...props
}: Omit<React.ComponentProps<typeof UiSelectTrigger>, "children"> & {
  children?: React.ReactNode;
}) {
  return (
    <UiSelectTrigger
      className={cn(
        "flex h-9 w-full items-center justify-between gap-2 rounded-md border border-white/12 bg-[#141619] px-3 py-1.5 text-[13px] text-zinc-100 transition-colors hover:border-white/20 focus:border-white/30 focus:outline-none focus:ring-2 focus:ring-white/10 disabled:cursor-not-allowed disabled:opacity-50 cursor-pointer",
        className,
      )}
      {...props}
    >
      <span className="truncate">{children}</span>
      <ChevronsUpDownIcon
        size={14}
        className="shrink-0 text-zinc-400"
        aria-hidden="true"
      />
    </UiSelectTrigger>
  );
}

export function SelectContent({
  className,
  children,
  ...props
}: React.ComponentProps<typeof UiSelectContent>) {
  return (
    <UiSelectContent
      sideOffset={6}
      className={cn(
        "z-[70] min-w-[var(--ui-anchor-width,240px)] max-h-60 overflow-y-auto rounded-lg border border-white/12 bg-[#22252a] p-1 text-zinc-100 shadow-xl shadow-black/60 focus:outline-none",
        className,
      )}
      {...props}
    >
      {children}
    </UiSelectContent>
  );
}

export function SelectItem<T = string>({
  className,
  children,
  ...props
}: Omit<React.ComponentProps<typeof UiSelectItem<T>>, "children"> & {
  children?: React.ReactNode;
}) {
  return (
    <UiSelectItem
      className={cn(
        "relative flex w-full cursor-pointer select-none items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-[13px] text-zinc-200 outline-none data-[highlighted]:bg-white/10 data-[highlighted]:text-white data-[selected]:font-medium",
        className,
      )}
      {...props}
    >
      <UiSelectItemText className="truncate">{children}</UiSelectItemText>
      <UiSelectItemIndicator className="shrink-0 text-emerald-400">
        <CheckIcon size={13} aria-hidden="true" />
      </UiSelectItemIndicator>
    </UiSelectItem>
  );
}
