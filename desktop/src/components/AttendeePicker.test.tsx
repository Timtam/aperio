import { act, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { GuestOffer } from '@aperio/shared';

import '../i18n';
import { AttendeePicker } from './AttendeePicker';

const h = vi.hoisted(() => ({
  said: [] as string[],
  offers: [] as unknown[],
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (command: string) =>
    Promise.resolve(command === 'guest_offers' ? h.offers : null),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../a11y/announcerContext', () => {
  const announce = (text: string) => h.said.push(text);
  return { useAnnouncer: () => announce };
});
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({ dataVersion: 1 }),
}));

const KIM: GuestOffer = {
  id: 'kim',
  list_id: 'book',
  was: null,
  entry: 'Kim <joakim@example.com>',
  name: 'Kim',
  address: 'joakim@example.com',
  is_first_choice: true,
};
const ANN = 'Ann <ann@example.com>';

function Guests({ organizer = 'me@example.com' }: { organizer?: string | null }) {
  const [guests, setGuests] = useState([ANN]);
  // The form says what comes of it.
  const take = (next: string[], tell: (words: string) => void) => {
    if (next.length > guests.length) tell('Google schreibt ihnen.');
    setGuests(next);
  };
  return <AttendeePicker value={guests} onChange={take} organizer={organizer} />;
}

const field = () => screen.getByRole<HTMLInputElement>('combobox');
const guests = () => screen.getAllByRole('listitem').map((it) => it.firstChild?.textContent);
const type = (text: string) => fireEvent.change(field(), { target: { value: text } });
const enter = () => fireEvent.keyDown(field(), { key: 'Enter' });

beforeEach(() => {
  h.said = [];
  h.offers = [];
});

describe('the guests of an event', () => {
  it('invites who has a mail address', () => {
    render(<Guests />);
    type(' bob@example.com ');
    enter();
    expect(guests()).toEqual([ANN, 'bob@example.com']);
    expect(h.said).toEqual(['bob@example.com hinzugefügt. Google schreibt ihnen.']);
    expect(field().value).toBe('');
  });

  it('keeps the organizer in the field, and says that they are part of it', () => {
    render(<Guests />);
    type('me@example.com');
    enter();
    const why = 'Das ist der Organisator. Er gehört ohnehin zum Termin.';
    expect([guests(), field().value, h.said]).toEqual([[ANN], 'me@example.com', [why]]);
    expect(field()).toHaveAccessibleDescription(why);
  });

  it('lets them in where the event goes to a calendar with another organizer', () => {
    const { rerender } = render(<Guests />);
    type('me@example.com');
    enter();
    rerender(<Guests organizer={null} />);
    expect(field().getAttribute('aria-invalid')).toBeNull();
    enter();
    expect(guests()).toEqual([ANN, 'me@example.com']);
  });

  it('keeps what invites nobody, and says why', () => {
    render(<Guests />);
    type('Raum 3');
    enter();
    const why = 'Gib eine gültige E-Mail-Adresse ein.';
    expect(guests()).toEqual([ANN]);
    expect(h.said).toEqual([why]);
    expect(field().value).toBe('Raum 3');
    expect(field().getAttribute('aria-invalid')).toBe('true');
    const described = field().getAttribute('aria-describedby') ?? '';
    expect(document.getElementById(described)?.textContent).toBe(why);

    type('Raum 3 ');
    expect(screen.queryByText(why)).toBeNull();
    expect(field().getAttribute('aria-invalid')).toBeNull();
  });

  it('invites nobody twice', () => {
    render(<Guests />);
    type('ANN@example.com');
    enter();
    expect(guests()).toEqual([ANN]);
    expect(h.said).toEqual(['Steht bereits auf der Teilnehmerliste.']);
    expect(field().value).toBe('');
  });

  it('takes the offer it goes on with', async () => {
    h.offers = [KIM];
    render(<Guests />);
    type('ki');
    await screen.findByRole('option', { selected: true });
    enter();
    expect(guests()).toEqual([ANN, KIM.entry]);
  });

  it('takes what was typed where no offer is highlighted', async () => {
    h.offers = [{ ...KIM, is_first_choice: false }];
    render(<Guests />);
    type('kim@example.com');
    await screen.findByRole('option', { selected: false });
    enter();
    expect(guests()).toEqual([ANN, 'kim@example.com']);
  });

  it('takes no offer for what was typed before', async () => {
    h.offers = [KIM];
    render(<Guests />);
    type('ki');
    await screen.findByRole('option', { selected: true });
    type('kira@example.com');
    enter();
    expect(guests()).toEqual([ANN, 'kira@example.com']);
    await act(async () => {});
  });
});
