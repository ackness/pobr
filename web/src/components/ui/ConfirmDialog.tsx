import { Button } from "./Button";
import {
  Dialog,
  DialogBackdrop,
  DialogCloseIconButton,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "./Dialog";
import { useI18n } from "../../i18n";

export interface ConfirmDialogProps {
  open: boolean;
  title?: string;
  description: string;
  confirmLabel?: string;
  cancelLabel?: string;
  destructive?: boolean;
  busy?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export function ConfirmDialog({
  open,
  title,
  description,
  confirmLabel,
  cancelLabel,
  destructive = false,
  busy = false,
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  const { t } = useI18n();
  const heading = title ?? t("library.confirmTitle");
  const cancelText = cancelLabel ?? t("library.confirmCancel");
  const confirmText = confirmLabel ?? t("library.confirmAction");

  return (
    <Dialog open={open} onOpenChange={(next) => !next && !busy && onCancel()}>
      <DialogBackdrop />
      <DialogContent className="space-y-4 max-w-md">
        <div className="flex items-start justify-between gap-3">
          <div className="min-w-0">
            <DialogTitle>{heading}</DialogTitle>
            <DialogDescription className="wrap-anywhere">{description}</DialogDescription>
          </div>
          <DialogCloseIconButton label={cancelText} />
        </div>
        <div className="flex items-center justify-end gap-2 pt-1">
          <Button size="sm" variant="outline" disabled={busy} onClick={onCancel}>
            {cancelText}
          </Button>
          <Button
            size="sm"
            variant={destructive ? "danger" : "primary"}
            disabled={busy}
            onClick={onConfirm}
          >
            {confirmText}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
