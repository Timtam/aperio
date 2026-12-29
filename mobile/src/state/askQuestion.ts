import { say, type Ask, type Question } from '@aperio/shared';

import { showEventScopeDialog, showNativeChoice } from './eventScopeDialog';

/**
 * Shows what the core asks (`cal_core::question`) as a native alert. On Android one has
 * room for no more than three buttons, so a question with more answers is the app's own
 * dialog there. Mirrors the desktop's `useQuestions`.
 */
export function askQuestions(
  t: (key: string, vars?: Record<string, unknown>) => string,
  language: string,
): Ask {
  const words = (message: Question['text']) => say(message, t, language);
  return ({ title, text, choices }) =>
    new Promise((resolve) => {
      const show = choices.length > 2 ? showEventScopeDialog : showNativeChoice;
      show({
        title: words(title),
        message: words(text),
        cancelLabel: t('dialogs.confirm.cancel'),
        onCancel: () => resolve(null),
        options: choices.map(({ id, label, destructive }) => ({
          key: id,
          label: words(label),
          destructive,
          run: () => resolve(id),
        })),
      });
    });
}
