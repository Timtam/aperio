import { Alert, Platform, type AlertButton } from 'react-native';

import type { WeekdayQuestionText } from '@aperio/shared';

/** What the weekday question was answered with: the rule's weekday, the
 *  start's, or nothing (the Cancel, a tap outside, the back button). */
export type WeekdayAlertAnswer = 'rule' | 'now' | null;

/**
 * The weekday question's buttons in a native alert (138a; Toni, 2026-11-30),
 * and what a dismissal answers. „Zeitzone nicht ändern“ is its Cancel: at the
 * bottom on iOS, chosen by the VoiceOver escape gesture, a tap outside and the
 * back button. At most two answers follow, which fits Android's three
 * buttons. The answers are long, so Android stacks them, positive on top,
 * which reverses the array: they go in reversed there, so both platforms read
 * the rule's answer first.
 *
 * `onAnswer` runs once: Android can report a press and then the dismissal it
 * caused, and only the first counts.
 *
 * The question a pick asks, which always has „Zeitzone nicht ändern“
 * (`keep`). The question at a save (H9), with „Abbrechen“ (`cancel`) and
 * where `keep` may be left out, is not built here.
 */
export function weekdayAlertButtons(
  question: WeekdayQuestionText,
  os: typeof Platform.OS,
  onAnswer: (answer: WeekdayAlertAnswer) => void,
): { buttons: AlertButton[]; onDismiss: () => void } {
  let answered = false;
  const answer = (given: WeekdayAlertAnswer) => {
    if (answered) return;
    answered = true;
    onAnswer(given);
  };
  const answers = os === 'android' ? [...question.answers].reverse() : question.answers;
  return {
    buttons: [
      { text: question.keep, style: 'cancel', onPress: () => answer(null) },
      ...answers.map((button) => ({ text: button.label, onPress: () => answer(button.answer) })),
    ],
    onDismiss: () => answer(null),
  };
}

/** The weekday question as a native alert on this platform; `onAnswer` gets
 *  one answer ({@link weekdayAlertButtons}). */
export function showWeekdayAlert(
  question: WeekdayQuestionText,
  onAnswer: (answer: WeekdayAlertAnswer) => void,
): void {
  const { buttons, onDismiss } = weekdayAlertButtons(question, Platform.OS, onAnswer);
  Alert.alert(question.title, question.message, buttons, { cancelable: true, onDismiss });
}
