import { Alert, Platform } from 'react-native';

/**
 * A yes/no question in a native system alert, answered as a promise: `true`
 * for the confirming button, `false` for the cancelling one and for a
 * dismissal (Android's back button, a tap outside). Toni prefers native
 * alerts for decisions on the phone; VoiceOver and TalkBack read them whole
 * before anything else happens. `destructive` marks the confirming button
 * red on iOS.
 */
export function askNative(
  question: { title: string; message: string; confirm: string },
  cancel: string,
  destructive = false,
): Promise<boolean> {
  return new Promise((resolve) => {
    let answered = false;
    const answer = (yes: boolean) => {
      if (answered) return;
      answered = true;
      resolve(yes);
    };
    Alert.alert(
      question.title,
      question.message,
      [
        { text: cancel, style: 'cancel', onPress: () => answer(false) },
        {
          text: question.confirm,
          style: destructive ? 'destructive' : 'default',
          onPress: () => answer(true),
        },
      ],
      { cancelable: true, onDismiss: () => answer(false) },
    );
  });
}

/** How long an alert raised from inside a closing app dialog waits on iOS:
 *  until the dialog's modal has dismissed. A UIAlertController presented
 *  from a modal that is being dismissed is dismissed with it. */
export const AFTER_MODAL_MS = 500;

/**
 * Run `ask` once a dialog that is closing in the same press has gone — a
 * picker's option that both answers and closes its sheet (`SelectFieldButton`)
 * raising a question. Android presents over a closing dialog without harm.
 * Check on the device; the delay is the modal's dismissal, not a measurement.
 */
export function afterModalClosed(ask: () => void): void {
  setTimeout(ask, Platform.OS === 'ios' ? AFTER_MODAL_MS : 0);
}
