import { useCallback, useEffect, useRef, useState } from 'react';

import {
  valuesOf,
  type AccountForm,
  type AccountFormAction,
  type AccountFormOn,
  type AccountToSave,
  type Became,
} from '@aperio/shared';

import { useAnnouncer } from '../a11y/announcerContext';
import { useAccountActions } from './useAccountActions';

/** What the test is called where the running button is named. */
export const TESTING = ' test';

type Values = Record<string, string | boolean>;

/** The form of an account while it is filled in. */
export interface OpenAccountForm {
  /** `null` until it is there. */
  form: AccountForm | null;
  values: Values;
  change: (key: string, value: string | boolean) => void;
  /** As it opened: another form, which a button still at work does not find. `false` where
   *  one of another account is open by now. */
  reset: () => boolean;
  /** The account as the form has it, called `name`; `null` where none is asked for. */
  typed: (name: string | null) => AccountToSave;
  /** The button at work: the key of its action, or `TESTING`. */
  running: string | null;
  /** What the last button brought. */
  found: string | null;
  run: (action: AccountFormAction) => Promise<void>;
  test: () => Promise<void>;
}

/** The form of the account `id`, or of a new one of `kind`; `''`: of none yet. What cannot
 *  be done goes to `setError`, which stays as it is between renders. */
export function useAccountForm(
  { kind, id }: { kind: string; id?: undefined } | { kind?: undefined; id: string },
  setError: (error: string | null) => void,
): OpenAccountForm {
  const announce = useAnnouncer();
  const actions = useAccountActions();
  const [form, setForm] = useState<AccountForm | null>(null);
  /** The form that is open now: what another one asked for finds it gone. */
  const opened = useRef<AccountForm | null>(null);
  const [values, setValues] = useState<Values>({});
  const [running, setRunning] = useState<string | null>(null);
  const [found, setFound] = useState<string | null>(null);

  // The values come with the form, so none of one adapter's field ends up in another's of
  // the same name.
  useEffect(() => {
    setForm(null);
    setValues({});
    setFound(null);
    setRunning(null);
    if (kind === '') return;
    let cancelled = false;
    const on: AccountFormOn =
      id === undefined
        ? { opens: 'new', adapter_kind: kind }
        : { opens: 'account', account_id: id };
    void actions.form(on).then(({ form, said }) => {
      if (cancelled) return;
      opened.current = form;
      setForm(form);
      if (form === null) setError(said);
      else setValues(valuesOf(form));
    });
    return () => {
      cancelled = true;
      opened.current = null;
    };
  }, [actions, id, kind, setError]);

  const typed = useCallback(
    (name: string | null): AccountToSave => ({
      form:
        id === undefined
          ? { opens: 'new', adapter_kind: kind }
          : { opens: 'account', account_id: id },
      name,
      values,
    }),
    [id, kind, values],
  );

  const work = async <T extends Became>(button: string, doing: () => Promise<T>) => {
    if (running !== null) return null;
    setError(null);
    setFound(null);
    setRunning(button);
    const told = await doing();
    if (opened.current !== form) return null;
    setRunning(null);
    if (told.stands === 'nothing') {
      setError(told.said);
      return null;
    }
    if (told.said !== '') {
      setFound(told.said);
      announce(told.said);
    }
    return told;
  };

  return {
    form,
    values,
    change: (key, value) => {
      setValues((held) => ({ ...held, [key]: value }));
      setFound(null);
    },
    reset: () => {
      if (form === null || opened.current !== form) return false;
      opened.current = { ...form };
      setForm(opened.current);
      setValues(valuesOf(form));
      setFound(null);
      setRunning(null);
      return true;
    },
    typed,
    running,
    found,
    run: async (action) => {
      const told = await work(action.key, () => actions.run(typed(null), action));
      if (told?.answer) setValues((held) => ({ ...held, ...told.answer?.values }));
    },
    test: async () => {
      await work(TESTING, () => actions.test(typed(null)));
    },
  };
}
