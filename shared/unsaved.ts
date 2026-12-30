// Closing an editor in which something was typed.

import { coreRule } from './core';
import type { Asker } from './steps';

/**
 * Closes an editor by `close`, at once where nothing `isChanged`. Else only after you have
 * said that it may be lost.
 */
export function closeEditor(
  isChanged: boolean,
  begin: () => Asker | null,
  close: () => void,
): void {
  if (!isChanged) {
    close();
    return;
  }
  const asker = begin();
  if (asker === null) return;
  void asker.ask(coreRule('discard_question')).then((choice) => {
    asker.done();
    if (choice !== null) close();
  });
}
