import {
  DialogBackdrop as UiDialogBackdrop,
  DialogClose as UiDialogClose,
  DialogContent as UiDialogContent,
  DialogDescription as UiDialogDescription,
  DialogTitle as UiDialogTitle,
} from "@ui-sdk/react/dialog";
import { XIcon } from "lucide-react";
import * as React from "react";
import { cn } from "../../lib/utils";

export { Dialog, DialogClose } from "@ui-sdk/react/dialog";

export function DialogBackdrop({
  className,
  ...props
}: React.ComponentProps<typeof UiDialogBackdrop>) {
  return (
    <UiDialogBackdrop
      className={cn(
        "fixed inset-0 z-50 bg-black/70 backdrop-blur-[2px]",
        className,
      )}
      {...props}
    />
  );
}

export function DialogContent({
  className,
  children,
  showClose = true,
  closeLabel = "Close dialog",
  ...props
}: Omit<React.ComponentProps<typeof UiDialogContent>, "children"> & {
  children?: React.ReactNode;
  showClose?: boolean;
  closeLabel?: string;
}) {
  return (
    <>
      <DialogBackdrop />
      <UiDialogContent
        className={cn(
          "fixed left-1/2 top-1/2 z-50 w-[min(520px,calc(100vw-32px))] max-h-[calc(100vh-48px)] -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-xl border border-white/12 bg-[#1c1e22] p-6 text-zinc-100 shadow-2xl shadow-black/70 focus:outline-none",
          className,
        )}
        {...props}
      >
        {children}
        {showClose && (
          <UiDialogClose
            aria-label={closeLabel}
            className="absolute right-4 top-4 inline-flex h-7 w-7 items-center justify-center rounded-md text-zinc-400 transition-colors hover:bg-white/10 hover:text-zinc-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/25 cursor-pointer"
          >
            <XIcon size={15} aria-hidden="true" />
          </UiDialogClose>
        )}
      </UiDialogContent>
    </>
  );
}

export function DialogHeader({
  className,
  ...props
}: React.HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn("flex flex-col gap-1 pr-7 mb-4 text-left", className)}
      {...props}
    />
  );
}

export function DialogFooter({
  className,
  ...props
}: React.HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn(
        "mt-5 flex items-center justify-end gap-2 pt-3 border-t border-white/[0.07]",
        className,
      )}
      {...props}
    />
  );
}

export function DialogTitle({
  className,
  ...props
}: React.ComponentProps<typeof UiDialogTitle>) {
  return (
    <UiDialogTitle
      className={cn(
        "text-[15.5px] font-semibold tracking-tight text-zinc-100",
        className,
      )}
      {...props}
    />
  );
}

export function DialogDescription({
  className,
  ...props
}: React.ComponentProps<typeof UiDialogDescription>) {
  return (
    <UiDialogDescription
      className={cn("text-[12.5px] leading-relaxed text-zinc-400", className)}
      {...props}
    />
  );
}
