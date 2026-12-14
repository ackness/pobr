/** Only restore focus when it stayed inside the closing dialog or fell back to document.body. */
export function canRestoreDialogFocus(event: Pick<Event, 'target'>): boolean {
  const content = event.target as HTMLElement | null;
  if (!content) return false;
  const { activeElement, body } = content.ownerDocument;
  return activeElement === body || content.contains(activeElement);
}
