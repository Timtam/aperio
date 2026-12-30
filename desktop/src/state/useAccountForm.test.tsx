import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';

const answers = vi.hoisted(() => ({}) as Record<string, (taken: never) => unknown>);
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string, taken?: unknown) => answers[cmd]?.(taken as never) ?? null,
}));
const announce = vi.hoisted(() => vi.fn());
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));

import type { AccountFormOn } from '@aperio/shared';

import { accountForm, field, outcome } from '@aperio/shared/testing/accounts';
import { useAccountForm } from './useAccountForm';

const setError = vi.fn();

/** Each adapter has a user of its own; the one that finds a server has a button for that. */
const FORMS: Record<string, ReturnType<typeof accountForm>> = {
  exchange: accountForm({
    fields: [field('username', 'Benutzername', { value: '' })],
    actions: [{ key: 'discover', label: 'Server suchen', busy_label: null, hint: null }],
  }),
  ftp: accountForm({
    fields: [
      field('username', 'Benutzername', { value: '' }),
      field('port', 'Port', { value: '21' }),
    ],
  }),
};

beforeEach(() => {
  vi.clearAllMocks();
  for (const call of Object.keys(answers)) delete answers[call];
  answers.account_form = ({ form }: { form: AccountFormOn }) =>
    form.opens === 'new' ? FORMS[form.adapter_kind] : null;
});

/** The hook on the form of Exchange, and a way to go on to that of FTP. */
async function onExchange() {
  const hook = renderHook(({ kind }) => useAccountForm({ kind }, setError), {
    initialProps: { kind: 'exchange' },
  });
  await waitFor(() => expect(hook.result.current.form).not.toBeNull());
  const toFtp = async () => {
    hook.rerender({ kind: 'ftp' });
    await waitFor(() => expect(hook.result.current.values.port).toBe('21'));
  };
  return { hook, toFtp };
}

describe('what comes back once another form is open', () => {
  it('drops the answer of a test, and the buttons work again at once', async () => {
    let answer: (it: unknown) => void = () => undefined;
    answers.test_account = () => new Promise((done) => (answer = done));
    const { hook, toFtp } = await onExchange();
    let test: Promise<void> = Promise.resolve();
    act(() => void (test = hook.result.current.test()));
    expect(hook.result.current.running).not.toBeNull();

    await toFtp();
    expect(hook.result.current.running).toBeNull();
    await act(async () => {
      answer(outcome('Verbindung in Ordnung.'));
      await test;
    });
    expect(hook.result.current.found).toBeNull();
    expect(announce).not.toHaveBeenCalled();
  });

  it('does not write what one adapter found into the form of another', async () => {
    let answer: (it: unknown) => void = () => undefined;
    answers.run_account_action = () => new Promise((done) => (answer = done));
    const { hook, toFtp } = await onExchange();
    let run: Promise<void> = Promise.resolve();
    const [button] = hook.result.current.form!.actions;
    act(() => void (run = hook.result.current.run(button)));
    await toFtp();
    act(() => hook.result.current.change('username', 'ada'));
    await act(async () => {
      answer({ ...outcome('Gefunden.'), values: { username: 'exchange-user' } });
      await run;
    });
    expect(hook.result.current.values).toEqual({ username: 'ada', port: '21' });
  });

  it('leaves what is typed there when the account of the first one was added', async () => {
    const { hook, toFtp } = await onExchange();
    const { reset } = hook.result.current;
    await toFtp();
    act(() => hook.result.current.change('username', 'ada'));
    act(() => void reset());
    expect(hook.result.current.values).toEqual({ username: 'ada', port: '21' });
    act(() => void hook.result.current.reset());
    expect(hook.result.current.values).toEqual({ username: '', port: '21' });
  });

  it('drops the answer of a test once the account was added', async () => {
    let answer: (it: unknown) => void = () => undefined;
    answers.test_account = () => new Promise((done) => (answer = done));
    const { hook } = await onExchange();
    let test: Promise<void> = Promise.resolve();
    act(() => void (test = hook.result.current.test()));
    act(() => void hook.result.current.reset());
    expect(hook.result.current.running).toBeNull();
    await act(async () => {
      answer(outcome('Kein Zugang.', 'nothing'));
      await test;
    });
    expect(setError).not.toHaveBeenCalledWith('Kein Zugang.');
  });
});
