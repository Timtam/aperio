import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { CalendarEvent } from '../api/types';
import { MeetingControls } from './MeetingControls';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * Removing a meeting Aperio created deletes it at the provider too: the
 * button asks first, and nothing is removed before the answer (Toni,
 * 2026-11-30: "Meeting entfernen").
 */

const holdNext = vi.hoisted(() => ({ on: false }));
const detach = vi.hoisted(() => ({ leftover: false, release: null as null | (() => void) }));
/** The event has no meeting yet; `partly`: it gets one, but not its link. */
const attach = vi.hoisted(() => ({ none: false, partly: false }));
const { invokeMock } = vi.hoisted(() => ({
  invokeMock: vi.fn((command: string, _payload?: unknown) => {
    void _payload;
    if (command === 'list_accounts') {
      return Promise.resolve([
        { id: 'webex-1', display_name: 'Meine Webex', is_videoconference: true, kind_short_name: 'Webex' },
      ]);
    }
    if (command === 'inspect_event_meeting' && attach.none) {
      return Promise.resolve({ binding: null, meeting: null, account_id: null });
    }
    if (command === 'attach_meeting') {
      attach.none = false;
      return attach.partly
        ? Promise.reject(coreError(Facts.partlySaved('', Facts.busy())))
        : Promise.resolve({
            event: { id: 'ev-1' },
            meeting: { id: 'm-1', join_url: 'https://example.webex.com/meet/m-1' },
          });
    }
    if (command === 'inspect_event_meeting') {
      return Promise.resolve({
        binding: {
          event_id: 'ev-1',
          account_id: 'webex-1',
          meeting_id: 'm-1',
          join_url: 'https://example.webex.com/meet/m-1',
          created_at: '2026-11-30T09:00:00Z',
        },
        meeting: null,
        account_id: 'webex-1',
      });
    }
    if (command === 'detach_meeting') {
      if (detach.release === null && detach.leftover === false && holdNext.on) {
        holdNext.on = false;
        return new Promise((resolve) => {
          detach.release = () => resolve(null);
        });
      }
      return detach.leftover
        ? Promise.reject(coreError(Facts.partlySaved('', Facts.busy())))
        : Promise.resolve(null);
    }
    return Promise.resolve(null);
  }),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));

const EVENT = {
  id: 'ev-1',
  calendar_id: 'cal-1',
  title: 'Planning',
  start: '2026-12-14T09:00:00.000Z',
  end: '2026-12-14T10:00:00.000Z',
  all_day: false,
  attendees: [],
} as unknown as CalendarEvent;

const detached = () => invokeMock.mock.calls.filter((call) => call[0] === 'detach_meeting');

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
  attach.none = attach.partly = false;
  detach.leftover = false;
  detach.release = null;
  holdNext.on = false;
});

describe('MeetingControls → making a meeting', () => {
  it.each([
    ['Meeting erzeugen', false],
    ['Persönlichen Raum verlinken', false],
    // It stands without its link in the event: it is there to be removed.
    ['Persönlichen Raum verlinken', true],
  ])('offers to remove what "%s" made (in part: %s)', async (label, partly) => {
    Object.assign(attach, { none: true, partly });
    render(<MeetingControls event={EVENT} onEventChanged={() => {}} />);
    const make = await screen.findByRole('button', { name: label });
    await waitFor(() => expect(make.getAttribute('aria-disabled')).toBeNull());
    make.focus();
    fireEvent.click(make);
    const remove = await screen.findByRole('button', { name: 'Meeting entfernen' });
    await waitFor(() => expect(document.activeElement).toBe(remove));
    expect(screen.queryByText(/nur zum Teil/) !== null).toBe(partly);
  });
});

describe('MeetingControls → an event that is still to be created', () => {
  it('says why there is no meeting to make yet, and offers none', async () => {
    const waiting = { ...EVENT, id: 'aperio-new-1', was: 'aperio-new-1' };
    render(<MeetingControls event={waiting} onEventChanged={() => {}} />);
    await screen.findByText(/noch nicht beim Anbieter angekommen/);
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('offers one once it stands', async () => {
    render(<MeetingControls event={{ ...EVENT, was: 'aperio-new-1' }} onEventChanged={() => {}} />);
    await screen.findByRole('button', { name: 'Meeting entfernen' });
  });
});

describe('MeetingControls → removing a meeting asks first', () => {
  it('asks before removing, and removes nothing on "Abbrechen"', async () => {
    render(<MeetingControls event={EVENT} onEventChanged={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Meeting entfernen' }));
    const dialog = await screen.findByRole('dialog', { name: 'Meeting entfernen?' });
    // Names the provider, and stays true for a personal room.
    expect(dialog.textContent).toMatch(/löscht es bei Webex; ein persönlicher Raum bleibt bestehen/);
    expect(detached()).toHaveLength(0);
    fireEvent.click(screen.getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(detached()).toHaveLength(0);
  });

  it('removes the meeting once the answer is yes', async () => {
    render(<MeetingControls event={EVENT} onEventChanged={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Meeting entfernen' }));
    await screen.findByRole('dialog', { name: 'Meeting entfernen?' });
    fireEvent.click(screen.getByRole('button', { name: 'Entfernen' }));
    await waitFor(() => expect(detached()).toHaveLength(1));
    // The remove button is gone: the focus is on the create button that
    // takes its place, not on the page.
    await waitFor(() =>
      expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Meeting erzeugen' })),
    );
  });

  it('lands on the create button too when the meeting went but the link stayed', async () => {
    // Removed in part (decision 277): the remove button goes all the same.
    detach.leftover = true;
    render(<MeetingControls event={EVENT} onEventChanged={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Meeting entfernen' }));
    await screen.findByRole('dialog', { name: 'Meeting entfernen?' });
    fireEvent.click(screen.getByRole('button', { name: 'Entfernen' }));
    await waitFor(() => expect(detached()).toHaveLength(1));
    await waitFor(() =>
      expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Meeting erzeugen' })),
    );
  });

  it('leaves the focus where the person moved it while the provider answered', async () => {
    holdNext.on = true;
    render(
      <>
        <MeetingControls event={EVENT} onEventChanged={() => {}} />
        <textarea aria-label="Beschreibung" />
      </>,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Meeting entfernen' }));
    await screen.findByRole('dialog', { name: 'Meeting entfernen?' });
    fireEvent.click(screen.getByRole('button', { name: 'Entfernen' }));
    await waitFor(() => expect(detach.release).not.toBeNull());
    const description = screen.getByRole('textbox', { name: 'Beschreibung' });
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
    description.focus();
    await act(async () => detach.release?.());
    await screen.findByRole('button', { name: 'Meeting erzeugen' });
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
    expect(document.activeElement).toBe(description);
  });

  it('no longer warns in a sentence before the button', async () => {
    render(<MeetingControls event={EVENT} onEventChanged={() => {}} />);
    await screen.findByRole('button', { name: 'Meeting entfernen' });
    expect(document.body.textContent).toMatch(/Für diesen Termin wurde ein Meeting angelegt\./);
    expect(document.body.textContent).not.toMatch(/Beim Entfernen/);
  });
});
