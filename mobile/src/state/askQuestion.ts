import { oneRunAtATime, say, type Asker, type Question } from '@aperio/shared';

import { showEventScopeDialog, showNativeChoice } from './eventScopeDialog';
import { whenAlertCanShow } from './whenAlertCanShow';

const takeTurn = oneRunAtATime();

/**
 * Shows what the core asks (`cal_core::question`) as a native alert. On Android one has
 * room for no more than three buttons, so a question with more answers is the app's own
 * dialog there. Mirrors the desktop's `useQuestions`.
 *
 * It is the way to ask for one run of questions, and `null` while another is on: until its
 * first alert is up, a second tap reaches the row again.
 */
export function beginQuestions(
  t: (key: string, vars?: Record<string, unknown>) => string,
  language: string,
): Asker | null {
  const words = (message: Question['text']) => say(message, t, language);
  // Long ones stand sentence by sentence, as in the desktop's dialog: a fingerprint ends
  // where its line does.
  const lines = (message: Question['text']) =>
    message.length > 3 ? message.map((one) => words([one])).join('\n\n') : words(message);
  return takeTurn({
    ask: async ({ title, text, choices, leave }) => {
      // It comes some time after the tap: the app may have gone to the background, where
      // iOS loses an alert.
      await whenAlertCanShow();
      return new Promise((resolve) => {
        const show = choices.length > 2 ? showEventScopeDialog : showNativeChoice;
        show({
          title: words(title),
          message: lines(text),
          cancelLabel: leave ? words(leave) : t('dialogs.confirm.cancel'),
          onCancel: () => resolve(null),
          options: choices.map(({ id, label, destructive }) => ({
            key: id,
            label: words(label),
            destructive,
            run: () => resolve(id),
          })),
        });
      });
    },
    // An alert closes by itself with its answer.
    done: () => {},
  });
}
