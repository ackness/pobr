import { useShortcutHint } from "@ui-sdk/react/shortcuts";
import {
  Dialog,
  DialogBackdrop,
  DialogCloseIconButton,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "../../components/ui/Dialog";
import { useI18n } from "../../i18n";

interface ShortcutRow {
  keys: readonly string[];
  label: string;
}

export function ShortcutsDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { t } = useI18n();
  const cmdK = useShortcutHint("mod+k").text;
  const undoKey = useShortcutHint("mod+z").text;
  const redoPrimary = useShortcutHint("mod+y").text;
  const redoAlt = useShortcutHint("mod+shift+z").text;
  const pasteKey = useShortcutHint("mod+v").text;
  const submitKey = useShortcutHint("mod+enter").text;

  const sections: readonly { title: string; rows: readonly ShortcutRow[] }[] = [
    {
      title: t("shortcuts.groupGlobal"),
      rows: [
        { keys: [cmdK], label: t("shortcuts.commandPalette") },
        { keys: [undoKey], label: t("cmd.actionUndo") },
        {
          keys: redoPrimary === redoAlt ? [redoPrimary] : [redoPrimary, redoAlt],
          label: t("cmd.actionRedo"),
        },
        { keys: [pasteKey], label: t("shortcuts.globalPaste") },
        { keys: ["N"], label: t("shortcuts.quickNote") },
        { keys: [t("shortcuts.rightClickKey")], label: t("shortcuts.rightClickNote") },
        { keys: ["?"], label: t("shortcuts.help") },
      ],
    },
    {
      title: t("shortcuts.groupTree"),
      rows: [
        { keys: ["Enter", "Shift+Enter"], label: t("shortcuts.treeSearchNav") },
        { keys: ["Alt+Click"], label: t("shortcuts.treeProtectNode") },
        { keys: ["Esc"], label: t("shortcuts.treeEscape") },
      ],
    },
    {
      title: t("shortcuts.groupForms"),
      rows: [{ keys: [submitKey], label: t("shortcuts.submitImport") }],
    },
  ];

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="space-y-4">
        <div className="flex items-start justify-between gap-3">
          <div>
            <DialogTitle>{t("shortcuts.title")}</DialogTitle>
            <DialogDescription>{t("shortcuts.description")}</DialogDescription>
          </div>
          <DialogCloseIconButton label={t("import.close")} />
        </div>

        <div className="divide-y divide-border">
          {sections.map((section, idx) => (
            <section key={section.title} className={idx > 0 ? "pt-3.5 mt-3.5 space-y-2" : "space-y-2"}>
              <h3 className="text-xs font-semibold text-muted">{section.title}</h3>
              <dl className="space-y-2 text-xs">
                {section.rows.map((row) => (
                  <div key={row.label} className="flex items-center justify-between gap-3">
                    <dt className="text-fg min-w-0">{row.label}</dt>
                    <dd className="flex items-center gap-1 shrink-0">
                      {row.keys.map((key) => (
                        <kbd
                          key={key}
                          className="rounded-app-sm border border-border bg-surface-raised px-1.5 py-0.5 font-mono text-[0.6875rem] text-fg-subtle"
                        >
                          {key}
                        </kbd>
                      ))}
                    </dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
        </div>
      </DialogContent>
    </Dialog>
  );
}
