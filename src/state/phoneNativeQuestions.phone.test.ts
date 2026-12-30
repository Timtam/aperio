import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import type { Asker } from '@aperio/shared';
import i18n from '../i18n';
import { asks, words } from '@aperio/shared/testing/removals';

/**
 * Decisions on the phone as native alerts (Toni, 2026-11-30): a question is a native alert
 * on iOS, and on Android the app's own dialog where it has more answers than the three
 * buttons an alert shows there. The phone has no test runner of its own, so its modules
 * run here, with React Native's Alert and Platform replaced (`react-native` is a stub
 * under test, see vitest.config.ts).
 */

const { alert, canShow, platform } = vi.hoisted(() => ({
  alert: vi.fn(),
  canShow: vi.fn(() => Promise.resolve(false)),
  platform: { OS: 'ios' as 'ios' | 'android' },
}));
vi.mock('react-native', () => ({ Alert: { alert }, Platform: platform }));
vi.mock('../../mobile/src/state/whenAlertCanShow', () => ({
  whenAlertCanShow: () => canShow(),
}));

/** The phone's modules, through paths the type checker does not follow (see
 *  `useDuplicateEvent.phone.test.tsx`). */
const SCOPE = '../../mobile/src/state/eventScopeDialog';
const ASK = '../../mobile/src/state/askQuestion';

type Button = { text: string; style?: string; onPress?: () => void };
type Config = {
  title: string;
  message?: string;
  options: { key: string; label: string; destructive?: boolean; run: () => void }[];
  cancelLabel: string;
  onCancel?: () => void;
};
type ScopeModule = {
  showEventScopeDialog: (cfg: Config) => void;
  registerEventScopeDialog: (fn: (cfg: Config) => void) => () => void;
};
type AskModule = { beginQuestions: (t: typeof de, language: string) => Asker | null };

const de = i18n.getFixedT('de') as unknown as (key: string, values?: Record<string, unknown>) => string;

/** The buttons of the n-th native alert, by their text. */
const buttons = (n = 0): Button[] => alert.mock.calls[n][2] as Button[];
const press = (n: number, text: string) => {
  const button = buttons(n).find((b) => b.text === text);
  if (!button) throw new Error(`no button "${text}" in ${buttons(n).map((b) => b.text).join(', ')}`);
  button.onPress?.();
};

beforeEach(() => {
  alert.mockReset();
  canShow.mockClear();
  platform.OS = 'ios';
});

describe('the scope question', () => {
  it('is a native alert on iOS, Cancel first, each option its own run', async () => {
    const { showEventScopeDialog } = (await import(/* @vite-ignore */ SCOPE)) as ScopeModule;
    const occurrence = vi.fn();
    const series = vi.fn();
    showEventScopeDialog({
      title: 'Serie',
      message: 'Welcher Teil?',
      cancelLabel: 'Abbrechen',
      options: [
        { key: 'occurrence', label: 'Nur diesen Termin', run: occurrence },
        { key: 'series', label: 'Ganze Serie', destructive: true, run: series },
      ],
    });
    expect(alert).toHaveBeenCalledTimes(1);
    expect(buttons().map((b) => [b.text, b.style])).toEqual([
      ['Abbrechen', 'cancel'],
      ['Nur diesen Termin', 'default'],
      ['Ganze Serie', 'destructive'],
    ]);
    // Cancel runs nothing.
    press(0, 'Abbrechen');
    expect(occurrence).not.toHaveBeenCalled();
    expect(series).not.toHaveBeenCalled();
    press(0, 'Nur diesen Termin');
    expect(occurrence).toHaveBeenCalledTimes(1);
    expect(series).not.toHaveBeenCalled();
  });

  it("stays the app's own dialog on Android", async () => {
    platform.OS = 'android';
    const { showEventScopeDialog, registerEventScopeDialog } = (await import(
      /* @vite-ignore */ SCOPE
    )) as ScopeModule;
    const host = vi.fn();
    const off = registerEventScopeDialog(host);
    showEventScopeDialog({ title: 'Serie', cancelLabel: 'Abbrechen', options: [] });
    off();
    expect(alert).not.toHaveBeenCalled();
    expect(host).toHaveBeenCalledTimes(1);
  });
});

describe('a question of the core', () => {
  let begin: () => Asker | null;
  beforeAll(async () => {
    const { beginQuestions } = (await import(/* @vite-ignore */ ASK)) as AskModule;
    begin = () => beginQuestions(de, 'de');
  });
  const ask = async (choices: Record<string, string>, leave: string | null = null) => {
    const asker = begin();
    const question = asks('reach', 'Wie viel davon?', choices);
    const taken = await asker!.ask({ ...question, ...(leave && { leave: words(leave) }) });
    asker!.done();
    return taken;
  };
  const TWO = { keep: 'Behalten', delete: '!Löschen' };
  const THREE = { one: '!Nur diesen', rest: '!Alle folgenden', all: '!Ganze Serie' };

  it.each(['ios', 'android'] as const)('is a native alert (%s)', async (os) => {
    platform.OS = os;
    const taken = ask(TWO);
    await vi.waitFor(() => expect(alert).toHaveBeenCalledTimes(1));
    expect(alert.mock.calls[0].slice(0, 2)).toEqual(['Wie viel davon? (Titel)', 'Wie viel davon?']);
    expect(buttons().map((b) => b.text)).toEqual(['Abbrechen', 'Behalten', 'Löschen']);
    expect(buttons()[2].style).toBe('destructive');
    press(0, 'Behalten');
    expect(await taken).toBe('keep');
  });

  it('has two long answers in reversed on Android, which stacks the last one on top', async () => {
    const long = { rule: 'Montag, wie die Regel sagt', now: 'Dienstag, wie der Beginn' };
    const both = Object.values(long);
    for (const [n, os] of (['ios', 'android'] as const).entries()) {
      platform.OS = os;
      const taken = ask(long);
      await vi.waitFor(() => expect(alert).toHaveBeenCalledTimes(n + 1));
      const answers = os === 'ios' ? both : [...both].reverse();
      expect(buttons(n).map((b) => b.text)).toEqual(['Abbrechen', ...answers]);
      press(n, long.rule);
      expect(await taken).toBe('rule');
    }
  });

  it.each(['ios', 'android'] as const)(
    'is left with the button the core names, also where it is only read (%s)',
    async (os) => {
      platform.OS = os;
      const taken = ask({}, 'Schließen');
      await vi.waitFor(() => expect(alert).toHaveBeenCalledTimes(1));
      expect(buttons().map((b) => b.text)).toEqual(['Schließen']);
      press(0, 'Schließen');
      expect(await taken).toBeNull();
    },
  );

  it('has a line for each of many sentences', async () => {
    const asker = begin();
    const lines = ['Stimmt der Server?', 'Host: nas:22', 'Fingerabdruck: SHA256:abc', 'Vergleiche ihn'];
    const text = lines.flatMap(words);
    const taken = asker!.ask({ ...asks('server', 'Server', TWO), text });
    await vi.waitFor(() => expect(alert).toHaveBeenCalledTimes(1));
    expect(alert.mock.calls[0][1]).toBe(lines.join('\n\n'));
    press(0, 'Behalten');
    expect(await taken).toBe('keep');
    asker!.done();
  });

  it('waits until an alert can show', async () => {
    let show = (_waited: boolean) => {};
    canShow.mockReturnValueOnce(new Promise((resolve) => (show = resolve)));
    const taken = ask(TWO);
    await vi.waitFor(() => expect(canShow).toHaveBeenCalled());
    expect(alert).not.toHaveBeenCalled();
    show(true);
    await vi.waitFor(() => expect(alert).toHaveBeenCalledTimes(1));
    press(0, 'Behalten');
    expect(await taken).toBe('keep');
  });

  it('is one run at a time', async () => {
    const asker = begin();
    expect(begin()).toBeNull();
    asker!.done();
    const next = begin();
    expect(next).not.toBeNull();
    next!.done();
  });

  it('is left without an answer by Cancel, and by a tap outside', async () => {
    const cancelled = ask(TWO);
    await vi.waitFor(() => expect(alert).toHaveBeenCalledTimes(1));
    press(0, 'Abbrechen');
    expect(await cancelled).toBeNull();
    const dismissed = ask(TWO);
    await vi.waitFor(() => expect(alert).toHaveBeenCalledTimes(2));
    (alert.mock.calls[1][3] as { onDismiss: () => void }).onDismiss();
    expect(await dismissed).toBeNull();
  });

  it("with more choices than Android's alert has room for is the app's own dialog", async () => {
    platform.OS = 'android';
    const { registerEventScopeDialog } = (await import(/* @vite-ignore */ SCOPE)) as ScopeModule;
    const shown: Config[] = [];
    const off = registerEventScopeDialog((cfg) => shown.push(cfg));
    const taken = ask(THREE);
    await vi.waitFor(() => expect(shown).toHaveLength(1));
    expect(alert).not.toHaveBeenCalled();
    expect(shown[0].options.map((o) => o.label)).toEqual([
      'Nur diesen',
      'Alle folgenden',
      'Ganze Serie',
    ]);
    shown[0].options[1].run();
    expect(await taken).toBe('rest');
    const cancelled = ask(THREE);
    await vi.waitFor(() => expect(shown).toHaveLength(2));
    shown[1].onCancel?.();
    expect(await cancelled).toBeNull();
    off();
  });

  it('is a native alert with all its choices on iOS', async () => {
    const taken = ask(THREE);
    await vi.waitFor(() => expect(alert).toHaveBeenCalledTimes(1));
    expect(buttons()).toHaveLength(4);
    press(0, 'Ganze Serie');
    expect(await taken).toBe('all');
  });
});
