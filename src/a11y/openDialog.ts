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

let owed: (() => void) | null = null;

/** A dialog closed under another one, which has the focus: `giveBack` is for when that closes. */
export function oweFocus(giveBack: (() => void) | null): void {
  owed = giveBack;
}

/** Gives back what a dialog that closed under this one could not. False where there is none. */
export function payFocus(): boolean {
  const giveBack = owed;
  owed = null;
  giveBack?.();
  return giveBack !== null;
}
