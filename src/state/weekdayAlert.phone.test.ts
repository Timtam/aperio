import { afterEach, describe, expect, it, vi } from 'vitest';

/** What the module hands React Native's alert, and the platform it runs on. */
const native = vi.hoisted(() => ({
  calls: [] as unknown[][],
  platform: { OS: 'ios' as 'ios' | 'android' },
}));
vi.mock('react-native', () => ({
  Alert: {
    alert: (...args: unknown[]) => {
      native.calls.push(args);
    },
  },
  Platform: native.platform,
}));

afterEach(() => {
  native.calls.length = 0;
  native.platform.OS = 'ios';
});

/**
 * The weekday question on the phone is one native alert (138a; Toni,
 * 2026-11-30). Android stacks long answers with the positive on top, which
 * reverses them, so they go in reversed there and both platforms read the
 * rule's answer first; an answer counts once, and a dismissal answers
 * nothing. The phone has no test runner of its own, so its module runs here.
 */

/** The phone's module, through a path the type checker does not follow (see
 *  `moveActions.parity.test.ts`). */
const ALERT = '../../mobile/src/state/weekdayAlert';

type Answer = 'rule' | 'now' | null;
type Button = { text?: string; style?: string; onPress?: () => void };
type Question = {
  title: string;
  message: string;
  keep?: string;
  answers: { answer: 'rule' | 'now'; label: string }[];
};
type AlertModule = {
  weekdayAlertButtons: (
    question: Question,
    os: 'ios' | 'android',
    onAnswer: (answer: Answer) => void,
  ) => { buttons: Button[]; onDismiss: () => void };
  showWeekdayAlert: (question: Question, onAnswer: (answer: Answer) => void) => void;
};

const QUESTION: Question = {
  title: 'Welcher Wochentag soll gelten?',
  message: 'Der Beginn fällt in Tokyo auf Dienstag.',
  keep: 'Zeitzone nicht ändern',
  answers: [
    { answer: 'rule', label: 'Montag behalten' },
    { answer: 'now', label: 'Dienstag nehmen' },
  ],
};

async function buttonsOn(os: 'ios' | 'android') {
  const { weekdayAlertButtons } = (await import(/* @vite-ignore */ ALERT)) as AlertModule;
  const onAnswer = vi.fn();
  return { ...weekdayAlertButtons(QUESTION, os, onAnswer), onAnswer };
}

describe('the weekday question as a native alert', () => {
  it('puts „Zeitzone nicht ändern“ first as the Cancel, then the rule’s answer first on iOS', async () => {
    const { buttons } = await buttonsOn('ios');
    expect(buttons.map((button) => [button.text, button.style])).toEqual([
      ['Zeitzone nicht ändern', 'cancel'],
      ['Montag behalten', undefined],
      ['Dienstag nehmen', undefined],
    ]);
  });

  it('reverses the answers on Android, which stacks them reversed', async () => {
    const { buttons, onAnswer } = await buttonsOn('android');
    expect(buttons.map((button) => button.text)).toEqual([
      'Zeitzone nicht ändern',
      'Dienstag nehmen',
      'Montag behalten',
    ]);
    buttons[2]?.onPress?.();
    expect(onAnswer).toHaveBeenCalledWith('rule');
  });

  it('answers once: the dismissal a press causes is ignored', async () => {
    const { buttons, onDismiss, onAnswer } = await buttonsOn('android');
    buttons[1]?.onPress?.();
    onDismiss();
    buttons[2]?.onPress?.();
    expect(onAnswer.mock.calls).toEqual([['now']]);
  });

  it('a dismissal or the Cancel answers nothing', async () => {
    const dismissed = await buttonsOn('ios');
    dismissed.onDismiss();
    expect(dismissed.onAnswer.mock.calls).toEqual([[null]]);
    const cancelled = await buttonsOn('ios');
    cancelled.buttons[0]?.onPress?.();
    expect(cancelled.onAnswer.mock.calls).toEqual([[null]]);
  });

  it('shows one alert that a tap outside or the back button dismisses, answering nothing', async () => {
    const { showWeekdayAlert } = (await import(/* @vite-ignore */ ALERT)) as AlertModule;
    native.platform.OS = 'android';
    const onAnswer = vi.fn();
    showWeekdayAlert(QUESTION, onAnswer);
    expect(native.calls).toHaveLength(1);
    const [title, message, buttons, options] = native.calls[0] as [
      string,
      string,
      Button[],
      { cancelable?: boolean; onDismiss?: () => void },
    ];
    expect([title, message]).toEqual([QUESTION.title, QUESTION.message]);
    expect(buttons.map((button) => button.text)).toEqual([
      'Zeitzone nicht ändern',
      'Dienstag nehmen',
      'Montag behalten',
    ]);
    expect(options.cancelable).toBe(true);
    options.onDismiss?.();
    expect(onAnswer.mock.calls).toEqual([[null]]);
  });
});
