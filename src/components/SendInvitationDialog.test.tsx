import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { InvitationOffered, InvitationToSend, Said } from '@aperio/shared';

import { offered } from '@aperio/shared/testing/invitationSend';
import { anEvent } from '@aperio/shared/testing/items';
import { asks, words } from '@aperio/shared/testing/removals';
import { stored } from '@aperio/shared/testing/settingsHost';

/** The dialog that sends an invitation as a file (DESIGN-invitation-file.md): it shows what
 *  the core offers, and hands the mails over with the address the answers go to. */

const h = vi.hoisted(() => ({ invoke: vi.fn(), announced: [] as string[] }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: h.invoke }));
vi.mock('../a11y/announcerContext', () => ({
  useAnnouncer: () => (text: string) => void h.announced.push(text),
}));
import '../api/host';
import { SendInvitationDialog } from './SendInvitationDialog';

const MEETING = anEvent({ title: 'Planning', calendar_id: 'cal-ex' });
const done = (text: string, stands = 'whole') => ({ step: 'done', said: words(text), stands });

interface Sent {
  mail: InvitationToSend;
  replyTo: string;
  said: Said;
}
/** What was handed over so far, each time with the answers given. */
const sent = (): Sent[] =>
  h.invoke.mock.calls.filter(([name]) => name === 'send_invitation_mail').map(([, taken]) => taken);

/** What comes of each attempt, in order. */
function sending(...answers: (() => unknown)[]) {
  h.invoke.mockImplementation((name: string) => {
    if (name !== 'send_invitation_mail') return Promise.resolve(null);
    const next = answers.shift();
    if (!next) throw new Error('nothing more was to be sent');
    return Promise.resolve().then(next);
  });
}

beforeEach(() => {
  stored.own = 'me@example.com';
});
afterEach(() => {
  h.invoke.mockReset();
  h.announced.length = 0;
});

async function open(mail: InvitationOffered = offered('Jetzt verschicken?', { event: MEETING })) {
  const onClose = vi.fn();
  const view = render(<SendInvitationDialog isOpen onClose={onClose} offered={mail} />);
  const field = (await screen.findByRole('combobox', {
    name: 'Antworten an',
  })) as HTMLInputElement;
  await waitFor(() => expect(field.value).not.toBe(''));
  return { field, onClose, view };
}
const send = () => screen.getByRole('button', { name: 'Verschicken' });

describe('sending an invitation as a file', () => {
  it('shows the question, and hands the mail over with the address of the account', async () => {
    sending(() => done('Übergeben.'));
    const { field, onClose } = await open();
    expect(screen.getByText('Jetzt verschicken?')).toBeInTheDocument();
    expect(document.activeElement).toBe(send());
    expect(field.value).toBe('me@example.com');
    fireEvent.click(send());
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    const mail = offered('', { event: MEETING }).mail;
    expect(sent()).toEqual([
      { mail, replyTo: 'me@example.com', said: { answers: {}, go: false } },
    ]);
    expect(h.announced).toEqual(['Übergeben.']);
  });

  it('opens with the address of the calendar, changeable for this mail', async () => {
    stored.calendars['cal-ex'] = { reply_to: 'team@example.com' };
    sending(() => done('Übergeben.'));
    const { field, onClose } = await open();
    expect(field.value).toBe('team@example.com');
    fireEvent.change(field, { target: { value: 'special@example.com' } });
    fireEvent.click(send());
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(sent()[0].replyTo).toBe('special@example.com');
    expect(stored.calendars['cal-ex'].reply_to).toBe('team@example.com');
  });

  it('asks once more where the core does, and sends nothing after a No', async () => {
    const question = {
      ...asks('own-mails', 'Lea bekommt eine eigene Fassung.', { one: 'Doch' }),
      then: { in_steps: false },
    };
    sending(
      () => question,
      () => question,
      () => done('Übergeben.'),
    );
    const { onClose } = await open();
    fireEvent.click(send());
    expect(await screen.findByText('Lea bekommt eine eigene Fassung.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByText('Lea bekommt eine eigene Fassung.')).toBeNull());
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.click(send());
    fireEvent.click(await screen.findByRole('button', { name: 'Doch' }));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(sent().map(({ said }) => said)).toEqual([
      { answers: {}, go: false },
      { answers: {}, go: false },
      { answers: { 'own-mails': 'one' }, go: true },
    ]);
    expect(h.announced).toEqual(['Übergeben.']);
  });

  it('stays open where nothing went out, and says why each time', async () => {
    sending(
      () => ({ step: 'refused', why: words('Bitte eine Mail-Adresse eingeben.') }),
      () => done('Die Einladung konnte nicht verschickt werden.', 'nothing'),
      () => Promise.reject(new Error('kaputt')),
      () => done('Eine von zwei.', 'partly'),
    );
    const { onClose } = await open();
    const why = async (text: RegExp) => {
      fireEvent.click(send());
      await waitFor(() => expect(screen.getByRole('alert').textContent).toMatch(text));
    };
    await why(/Mail-Adresse/);
    await why(/nicht verschickt werden/);
    await why(/^Das hat nicht geklappt/);
    expect(onClose).not.toHaveBeenCalled();
    expect(h.announced).toEqual([]);
    // Sent again as a whole, some would get it twice.
    fireEvent.click(send());
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(h.announced).toEqual(['Eine von zwei.']);
  });

  it('sends once, and closes nothing where the answer comes after it was left', async () => {
    let finish: (answer: unknown) => void = () => {};
    sending(() => new Promise((resolve) => (finish = resolve)));
    const { onClose, view } = await open();
    fireEvent.click(send());
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(send()).toHaveAttribute('aria-disabled', 'true');
    fireEvent.click(send());
    fireEvent.click(screen.getByRole('button', { name: 'Später' }));
    expect(onClose).toHaveBeenCalledTimes(1);
    view.unmount();
    await act(async () => finish(done('Übergeben.')));
    expect(sent()).toHaveLength(1);
    expect(onClose).toHaveBeenCalledTimes(1);
    // It is said all the same.
    expect(h.announced).toEqual(['Übergeben.']);
  });
});
