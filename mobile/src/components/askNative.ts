import { Alert } from 'react-native';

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
