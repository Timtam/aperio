// What you do with accounts. The core fills in the form an adapter declares, checks what it
// holds, asks before one goes and says what became of it (`host_core::account_actions`); a
// frontend draws the fields, opens the page of a provider and says the words.

import { acting, type Became, type Outcome } from './acting';
import { readErrorMessage, writeFailureSentence } from './errors';
import type { AccountActionDone } from './generated/AccountActionDone';
import type { AccountDone } from './generated/AccountDone';
import type { AccountForm } from './generated/AccountForm';
import type { AccountFormAction } from './generated/AccountFormAction';
import type { AccountFormField } from './generated/AccountFormField';
import type { AccountFormOn } from './generated/AccountFormOn';
import type { AccountToSave } from './generated/AccountToSave';
import type { FormValues } from './generated/FormValues';
import type { PrivacyNotice } from './generated/PrivacyNotice';
import type { SignInTo } from './generated/SignInTo';
import { hostCall } from './hostCall';
import { say } from './say';
import type { Asker } from './steps';

export type {
  AccountActionDone,
  AccountDone,
  AccountForm,
  AccountFormAction,
  AccountFormField,
  AccountFormOn,
  AccountToSave,
  PrivacyNotice,
};

type Translate = (key: string, values?: Record<string, unknown>) => string;

export type AccountTold = Became<AccountDone>;

/** How an app signs in with a provider. */
export interface SignIn {
  /** For an account to be added. */
  add(save: AccountToSave): Promise<AccountDone>;
  /** For one that is there. `clientSecret`: of a registration of its own, where this device
   *  was asked for it. */
  again(accountId: string, clientSecret: string | null): Promise<AccountDone>;
}

/** Signing in on a page this app opens itself. `open` answers the address it came back to,
 *  or `null` where it was closed before. */
export function signInOnPage(
  open: (url: string) => Promise<string | null>,
  language: string,
): SignIn {
  const through = async (to: SignInTo): Promise<AccountDone> => {
    const begun = await hostCall('begin_sign_in', { to, lang: language });
    if (begun.step === 'done') return begun;
    const { authorize_url, pkce_verifier, state } = begun;
    const redirect = { url: await open(authorize_url), pkce_verifier, state };
    return hostCall('finish_sign_in', { to, redirect, lang: language });
  };
  return {
    add: (save) => through({ to: 'add', save }),
    again: (account_id, client_secret) => through({ to: 'renew', account_id, client_secret }),
  };
}

/** Each of them says what became of it and never rejects. */
export interface AccountActions {
  /** The form of an account, filled in; why there is none is said. */
  form(on: AccountFormOn): Promise<{ form: AccountForm | null; said: string }>;
  /** Why the form cannot be taken as it is; empty where it can. */
  refused(save: AccountToSave): Promise<string>;
  /** Add an account, or save the form of one. `signsIn`: its form says so. */
  save(save: AccountToSave, signsIn: boolean): Promise<AccountTold>;
  /** Try what the form holds, without keeping it. */
  test(save: AccountToSave): Promise<Became>;
  /** What a button of the form does; the answer holds what the form has then. */
  run(save: AccountToSave, action: AccountFormAction): Promise<Became<AccountActionDone>>;
  signInAgain(accountId: string, clientSecret: string | null): Promise<AccountTold>;
  /** Enter its password or token again. */
  enterSecret(accountId: string, secret: string): Promise<AccountTold>;
  /** Read everything of it anew. */
  resync(accountId: string): Promise<Became>;
  /** `null` where the question was left without an answer. */
  remove(accountId: string, asker: Asker): Promise<Became | null>;
  /** The calendars of this device, as an account. */
  addDevice(name: string): Promise<AccountTold>;
}

/** What you do with accounts, said in `language`. */
export function accountActions(t: Translate, language: string, signIn: SignIn): AccountActions {
  // The reason alone: no sentence about a change fits an account that cannot be reached.
  const { done, asked } = acting(t, language, (err) =>
    writeFailureSentence('dialogs.event.writeError.failed', err, t),
  );
  const lang = language;
  return {
    async form(on) {
      try {
        const form = await hostCall('account_form', { form: on, lang });
        return { form, said: form === null ? t('dialogs.accounts.pluginMissing') : '' };
      } catch (err) {
        return { form: null, said: readErrorMessage(err, t) };
      }
    },
    async refused(save) {
      try {
        const why = await hostCall('account_refused', { save, lang });
        return why === null ? '' : say(why, t, language);
      } catch (err) {
        return readErrorMessage(err, t);
      }
    },
    save: (save, signsIn) =>
      done(signsIn ? signIn.add(save) : hostCall('save_account', { save, lang })),
    test: (save) => done<Outcome>(hostCall('test_account', { save, lang })),
    run: (save, action) =>
      done(hostCall('run_account_action', { save, action_key: action.key, lang })),
    signInAgain: (accountId, clientSecret) => done(signIn.again(accountId, clientSecret)),
    enterSecret: (account_id, secret) =>
      done(hostCall('set_account_secret', { account_id, secret, lang })),
    resync: (account_id) => done<Outcome>(hostCall('reset_account_sync', { account_id })),
    remove: (account_id, asker) =>
      asked<Outcome>((said) => hostCall('delete_account', { account_id, said }), asker),
    addDevice: (display_name) => done(hostCall('add_device_calendar', { display_name, lang })),
  };
}

/** What the fields of a form hold as it opens. */
export const valuesOf = (form: AccountForm): FormValues =>
  Object.fromEntries(form.fields.map((field) => [field.key, field.value]));

/** The notice about contacts, in words. */
export function noticeWords(notice: PrivacyNotice, t: Translate, language: string) {
  const { title, lines, link, close } = notice;
  return {
    title: say(title, t, language),
    lines: lines.map((line) => say(line, t, language)),
    link: link && { label: say(link.label, t, language), url: link.url },
    close: say(close, t, language),
  };
}

/** It was read: it is not shown again. One that could not be noted is shown once more. */
export function noticeRead(): void {
  hostCall('close_privacy_notice').catch((err: unknown) =>
    console.warn('the notice about contacts could not be noted as read', err),
  );
}
