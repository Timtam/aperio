import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { CalendarEvent } from '../api/types';
import { ToastContext } from '../state/toastContext';
import { MeetingControls } from './MeetingControls';
import { Facts, coreError } from '../testing/coreErrors';

/**
 * Removing a meeting Aperio created deletes it at the provider too: the
 * button asks first, and nothing is removed before the answer (Toni,
 * 2026-11-30: "Meeting entfernen").
 */

const holdNext = vi.hoisted(() => ({ on: false }));
const detach = vi.hoisted(() => ({
  leftover: false,
  /** The event as it stands after a removal in part. */
  now: null as null | { id: string; description: string },
  release: null as null | (() => void),
  /** What was written to take the link away: the event first, then its copies. */
  saved: [] as object[],
}));
/** The event has no meeting yet; `partly`: it gets one, but not its link. */
const attach = vi.hoisted(() => ({
  none: false,
  partly: false,
  /** Set: the provider takes its time, and answers when this is resolved. */
  held: null as null | Promise<void>,
}));
/** Set: what the event has is known once this is resolved. */
const inspect = vi.hoisted(() => ({ held: null as null | Promise<object> }));
const { invokeMock } = vi.hoisted(() => ({
  invokeMock: vi.fn((command: string, _payload?: unknown) => {
    void _payload;
    if (command === 'list_accounts') {
      return Promise.resolve([
        { id: 'webex-1', display_name: 'Meine Webex', is_videoconference: true, kind_short_name: 'Webex' },
      ]);
    }
    if (command === 'inspect_event_meeting' && inspect.held) return inspect.held;
    if (command === 'inspect_event_meeting' && attach.none) {
      return Promise.resolve({ binding: null, meeting: null, account_id: null });
    }
    if (command === 'attach_meeting') {
      const { held } = attach;
      if (held) {
        const event = { id: 'ev-1' };
        const meeting = { id: 'm-1', join_url: 'https://example.webex.com/meet/m-1' };
        return held.then(() => ({ event, meeting }));
      }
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
    if (command === 'get_event_by_id') return Promise.resolve(detach.now);
    if (command === 'pending_changes') return Promise.resolve({ accounts: [], changes: [] });
    if (command === 'detach_meeting') {
      if (detach.release === null && detach.leftover === false && holdNext.on) {
        holdNext.on = false;
        return new Promise((resolve) => {
          detach.release = () => resolve(detach.saved);
        });
      }
      return detach.leftover
        ? Promise.reject(coreError(Facts.partlySaved('', Facts.busy())))
        : Promise.resolve(detach.saved);
    }
    return Promise.resolve(null);
  }),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
const announce = vi.hoisted(() => vi.fn());
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));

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
  announce.mockClear();
  attach.none = attach.partly = false;
  attach.held = null;
  inspect.held = null;
  detach.leftover = false;
  detach.now = null;
  detach.release = null;
  detach.saved = [];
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

describe('MeetingControls → a second press', () => {
  it('makes one meeting only, also before the button shows that it works', async () => {
    let answer = () => {};
    attach.none = true;
    attach.held = new Promise((resolve) => (answer = resolve));
    render(<MeetingControls event={EVENT} onEventChanged={() => {}} />);
    const make = await screen.findByRole('button', { name: 'Meeting erzeugen' });
    await waitFor(() => expect(make.getAttribute('aria-disabled')).toBeNull());
    fireEvent.click(make);
    // The button stays pressable for the keyboard while it works (aria-disabled).
    fireEvent.click(make);
    fireEvent.click(screen.getByRole('button', { name: 'Persönlichen Raum verlinken' }));
    await act(async () => answer());
    await screen.findByRole('button', { name: 'Meeting entfernen' });
    const made = invokeMock.mock.calls.filter((call) => call[0] === 'attach_meeting');
    expect(made).toHaveLength(1);
  });
});

describe('MeetingControls → before it is known what the event has', () => {
  const link = 'https://example.webex.com/meet/m-1';
  const meeting = { id: 'm-1', join_url: link, invitees: [] };
  const binding = { event_id: 'ev-1', account_id: 'webex-1', meeting_id: 'm-1', join_url: link };

  it.each([
    ['Meeting übernehmen', { binding: null, meeting, account_id: 'webex-1' }],
    ['Meeting entfernen', { binding, meeting: null, account_id: 'webex-1' }],
  ])('makes none, and moves the focus on to "%s"', async (then, known) => {
    let answer: (known: object) => void = () => {};
    inspect.held = new Promise((resolve) => (answer = resolve));
    render(<MeetingControls event={EVENT} onEventChanged={() => {}} />);
    const make = await screen.findByRole('button', {
      name: 'Meeting erzeugen',
      description: /sieht noch nach, ob dieser Termin schon ein Meeting hat/,
    });
    expect(make.getAttribute('aria-disabled')).toBe('true');
    make.focus();
    fireEvent.click(make);
    fireEvent.click(screen.getByRole('button', { name: 'Persönlichen Raum verlinken' }));
    await act(async () => answer(known));
    const now = await screen.findByRole('button', { name: then });
    await waitFor(() => expect(document.activeElement).toBe(now));
    expect(screen.queryByText(/sieht noch nach/)).toBeNull();
    expect(invokeMock.mock.calls.some((call) => call[0] === 'attach_meeting')).toBe(false);
  });

  it('offers one once that cannot be found out', async () => {
    let fail = () => {};
    inspect.held = new Promise((_, reject) => (fail = () => reject(new Error('no'))));
    render(<MeetingControls event={EVENT} onEventChanged={() => {}} />);
    const make = await screen.findByRole('button', { name: 'Meeting erzeugen' });
    expect(make.getAttribute('aria-disabled')).toBe('true');
    await act(async () => fail());
    await waitFor(() => expect(make.getAttribute('aria-disabled')).toBeNull());
  });
});

describe('MeetingControls → an answer that comes late', () => {
  it('shows a failure where the editor is closed by then', async () => {
    let fail = (_: unknown) => {};
    attach.none = true;
    attach.held = new Promise((_, reject) => (fail = reject));
    const showToast = vi.fn();
    const view = render(
      <ToastContext.Provider value={{ showToast, dismissToast: () => {} }}>
        <MeetingControls event={EVENT} onEventChanged={() => {}} />
      </ToastContext.Provider>,
    );
    const make = await screen.findByRole('button', { name: 'Meeting erzeugen' });
    await waitFor(() => expect(make.getAttribute('aria-disabled')).toBeNull());
    fireEvent.click(make);
    view.unmount();
    await act(async () => fail(coreError(Facts.busy())));
    await waitFor(() => expect(showToast).toHaveBeenCalledTimes(1));
    const [{ message, announced, durationMs }] = showToast.mock.calls[0];
    // Said once, and there to be read until it is closed.
    expect(announce.mock.calls.map((call) => call[0])).toEqual([message]);
    expect({ announced, durationMs }).toEqual({ announced: true, durationMs: 0 });
  });

  it.each([
    ['shows another event', true],
    ['is closed', false],
  ])('says the meeting, and writes nothing into an editor that %s', async (_, other) => {
    let answer = () => {};
    attach.none = true;
    attach.held = new Promise((resolve) => (answer = resolve));
    const changed = vi.fn();
    const view = render(<MeetingControls event={EVENT} onEventChanged={changed} />);
    const make = await screen.findByRole('button', { name: 'Meeting erzeugen' });
    await waitFor(() => expect(make.getAttribute('aria-disabled')).toBeNull());
    fireEvent.click(make);
    const next = { ...EVENT, id: 'ev-2' };
    if (other) view.rerender(<MeetingControls event={next} onEventChanged={changed} />);
    else view.unmount();
    await act(async () => answer());
    await waitFor(() => expect(announce).toHaveBeenCalledTimes(1));
    expect(changed).not.toHaveBeenCalled();
    expect(screen.queryByRole('button', { name: 'Meeting entfernen' })).toBeNull();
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

  it('says it of a copy whose calendar gets the change later', async () => {
    detach.saved = [EVENT, { ...EVENT, id: 'copy', calendar_id: 'cal-2', pending: 'not_sent' }];
    render(<MeetingControls event={EVENT} onEventChanged={() => {}} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Meeting entfernen' }));
    await screen.findByRole('dialog', { name: 'Meeting entfernen?' });
    fireEvent.click(screen.getByRole('button', { name: 'Entfernen' }));
    await waitFor(() => expect(announce).toHaveBeenCalledTimes(1));
    expect(announce.mock.calls[0][0]).toMatch(
      /^Meeting entfernt\. 1 Änderung ist bisher nur auf diesem Gerät gespeichert\./,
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

  it('hands over the event as it stands when only another one kept the link', async () => {
    // The editor would show, and save again, a link that is gone.
    detach.leftover = true;
    detach.now = { id: 'ev-1', description: '' };
    const changed = vi.fn();
    render(<MeetingControls event={EVENT} onEventChanged={changed} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Meeting entfernen' }));
    await screen.findByRole('dialog', { name: 'Meeting entfernen?' });
    fireEvent.click(screen.getByRole('button', { name: 'Entfernen' }));
    await waitFor(() => expect(changed).toHaveBeenCalledWith(detach.now));
    await screen.findByText(/nur zum Teil/);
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
