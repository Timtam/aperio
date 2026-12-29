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
 *  `useDuplicateEvent.phone.test.tsx`). */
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
  saveWeekdayChoice: (
    question: Question & { cancel: string },
    onAnswer: (answer: SaveAnswer) => void,
  ) => ScopeConfig;
  showSaveWeekdayQuestion: (
    question: Question & { cancel: string },
    onAnswer: (answer: SaveAnswer) => void,
  ) => void;
};
type SaveAnswer = 'rule' | 'now' | 'keep';
type ScopeConfig = {
  title: string;
  message?: string;
  options: { key: string; label: string; run: () => void }[];
  cancelLabel: string;
};
/** The phone's bridge to the app's own dialog on Android. */
const SCOPE = '../../mobile/src/state/eventScopeDialog';
type ScopeModule = {
  registerEventScopeDialog: (fn: (cfg: ScopeConfig) => void) => () => void;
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

/** The question at a save (H9): „Abbrechen“ besides „Zeitzone nicht ändern“
 *  and two answers, four buttons. */
const AT_SAVE: Question & { cancel: string } = { ...QUESTION, cancel: 'Abbrechen' };

describe('the weekday question at a save', () => {
  it('offers „Zeitzone nicht ändern“, then the answers, with „Abbrechen“ the Cancel', async () => {
    const { saveWeekdayChoice } = (await import(/* @vite-ignore */ ALERT)) as AlertModule;
    const onAnswer = vi.fn();
    const choice = saveWeekdayChoice(AT_SAVE, onAnswer);
    expect([choice.title, choice.message, choice.cancelLabel]).toEqual([
      QUESTION.title,
      QUESTION.message,
      'Abbrechen',
    ]);
    expect(choice.options.map((option) => option.label)).toEqual([
      'Zeitzone nicht ändern',
      'Montag behalten',
      'Dienstag nehmen',
    ]);
    for (const option of choice.options) option.run();
    expect(onAnswer.mock.calls).toEqual([['keep'], ['rule'], ['now']]);
  });

  it('leaves „Zeitzone nicht ändern“ out where the series’ zone cannot be kept', async () => {
    const { saveWeekdayChoice } = (await import(/* @vite-ignore */ ALERT)) as AlertModule;
    const { keep: _keep, ...withoutKeep } = AT_SAVE;
    const choice = saveWeekdayChoice(withoutKeep, vi.fn());
    expect(choice.options.map((option) => option.key)).toEqual(['rule', 'now']);
  });

  it('is a native alert on iOS whose Cancel runs nothing', async () => {
    const { showSaveWeekdayQuestion } = (await import(/* @vite-ignore */ ALERT)) as AlertModule;
    const onAnswer = vi.fn();
    showSaveWeekdayQuestion(AT_SAVE, onAnswer);
    expect(native.calls).toHaveLength(1);
    const [title, , buttons, options] = native.calls[0] as [
      string,
      string,
      Button[],
      { cancelable?: boolean },
    ];
    expect(title).toBe(QUESTION.title);
    expect(buttons.map((button) => [button.text, button.style])).toEqual([
      ['Abbrechen', 'cancel'],
      ['Zeitzone nicht ändern', 'default'],
      ['Montag behalten', 'default'],
      ['Dienstag nehmen', 'default'],
    ]);
    expect(buttons[0]?.onPress).toBeUndefined();
    expect(options.cancelable).toBe(true);
    buttons[3]?.onPress?.();
    expect(onAnswer.mock.calls).toEqual([['now']]);
  });

  it('is the app’s own dialog on Android, whose native alert shows only three buttons', async () => {
    const { showSaveWeekdayQuestion } = (await import(/* @vite-ignore */ ALERT)) as AlertModule;
    const { registerEventScopeDialog } = (await import(/* @vite-ignore */ SCOPE)) as ScopeModule;
    native.platform.OS = 'android';
    const shown: ScopeConfig[] = [];
    const unregister = registerEventScopeDialog((cfg) => shown.push(cfg));
    try {
      showSaveWeekdayQuestion(AT_SAVE, vi.fn());
    } finally {
      unregister();
    }
    expect(native.calls).toHaveLength(0);
    expect(shown.map((cfg) => [cfg.options.length, cfg.cancelLabel])).toEqual([[3, 'Abbrechen']]);
  });
});
