const OPEN_DIALOG = '[role="dialog"][aria-modal="true"]';

/** The open dialog an element stands in. */
export function dialogOf(at: Element | null | undefined): HTMLElement | null {
  return at?.closest<HTMLElement>(OPEN_DIALOG) ?? null;
}

/** The dialog on top. */
export function topDialog(): HTMLElement | null {
  return [...document.querySelectorAll<HTMLElement>(OPEN_DIALOG)].pop() ?? null;
}

/**
 * Whether the focus is in a dialog that `target` does not stand in: one that opened over it
 * and keeps the focus, such as the question on quitting, which comes at any time.
 */
export function isUnderADialog(target: Element | null): boolean {
  const at = dialogOf(document.activeElement);
  return at !== null && !at.contains(target);
}

/** What dialogs that closed under another one could not give back, by the one over them. */
const owed = new WeakMap<Element, () => void>();

/** A dialog closed under the one that has the focus: `giveBack` is for when that closes. */
export function oweFocus(giveBack: () => void): void {
  const over = dialogOf(document.activeElement);
  if (over) owed.set(over, giveBack);
}

/** What the closed `dialog` still owes. */
export function owedBy(dialog: Element | null): (() => void) | undefined {
  return dialog ? owed.get(dialog) : undefined;
}
