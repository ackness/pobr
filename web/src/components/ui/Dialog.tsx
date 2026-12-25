import type { ComponentProps } from "react";
import {
  Dialog as SdkDialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription as SdkDialogDescription,
  DialogTitle as SdkDialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import { XIcon } from "lucide-react";
import { cn } from "./cn";

export const Dialog = SdkDialog;
export { DialogBackdrop, DialogClose, DialogContent, DialogTrigger };

export function DialogTitle({
  className,
  ...props
}: ComponentProps<typeof SdkDialogTitle>) {
  return (
    <SdkDialogTitle
      className={cn(
        "text-base font-semibold text-fg m-0 tracking-[-0.01em]",
        typeof className === "string" ? className : undefined,
      )}
      {...props}
    />
  );
}

export function DialogDescription({
  className,
  ...props
}: ComponentProps<typeof SdkDialogDescription>) {
  return (
    <SdkDialogDescription
      className={cn(
        "text-xs text-muted m-0 mt-1 leading-relaxed",
        typeof className === "string" ? className : undefined,
      )}
      {...props}
    />
  );
}

export function DialogCloseIconButton({ label }: { label: string }) {
  return (
    <DialogClose
      aria-label={label}
      className="inline-flex items-center justify-center size-7 rounded-app-sm border border-transparent text-muted hover:text-fg hover:bg-surface-raised cursor-pointer transition-colors"
    >
      <XIcon className="size-4" aria-hidden="true" />
    </DialogClose>
  );
}
