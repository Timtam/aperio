import { Alert, Platform, type AlertButton } from 'react-native';

import type { WeekdayQuestionText } from '@aperio/shared';

import { showEventScopeDialog, type EventScopeDialogConfig } from './eventScopeDialog';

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
 * (`keep`). The question at a save (H9) is {@link saveWeekdayChoice}'s.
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

/** What the weekday question at a save was answered with: an answer, or
 *  „Zeitzone nicht ändern“. „Abbrechen“ answers nothing, and saves nothing. */
export type SaveWeekdayAnswer = 'rule' | 'now' | 'keep';

/**
 * The weekday question at a save (H9) as a choice: „Zeitzone nicht ändern“
 * where keeping the series' zone can be saved (`keep`), then the answers the
 * core can carry out, with „Abbrechen“ (`cancel`) the Cancel, which runs
 * nothing, as a tap outside and Android's back. Up to three buttons and the
 * Cancel, more than Android's native alert shows: there the app's own
 * dialog asks it, as the scope question (`showEventScopeDialog`).
 */
export function saveWeekdayChoice(
  question: WeekdayQuestionText & { cancel: string },
  onAnswer: (answer: SaveWeekdayAnswer) => void,
): EventScopeDialogConfig {
  return {
    title: question.title,
    message: question.message,
    options: [
      ...(question.keep === undefined
        ? []
        : [{ key: 'keep', label: question.keep, run: () => onAnswer('keep') }]),
      ...question.answers.map((button) => ({
        key: button.answer,
        label: button.label,
        run: () => onAnswer(button.answer),
      })),
    ],
    cancelLabel: question.cancel,
  };
}

/** The weekday question at a save, asked on this platform: a native alert
 *  on iOS, the app's dialog on Android ({@link saveWeekdayChoice}). */
export function showSaveWeekdayQuestion(
  question: WeekdayQuestionText & { cancel: string },
  onAnswer: (answer: SaveWeekdayAnswer) => void,
): void {
  showEventScopeDialog(saveWeekdayChoice(question, onAnswer));
}
