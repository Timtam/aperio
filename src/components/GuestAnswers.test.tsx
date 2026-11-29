import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, render, screen } from '@testing-library/react';

import type { CalendarEvent } from '../api/types';

/**
 * "Guests' answers" of a meeting invited by file (DESIGN-invitation-file.md,
 * stage 6): one note naming each guest and their answer, as the host merged
 * them; nothing for a meeting its provider invites to.
 */

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

afterEach(() => {
  invokeMock.mockReset();
});

const meeting = (extra: Partial<CalendarEvent> = {}): CalendarEvent =>
  ({
    id: 'series-1',
    calendar_id: 'cal-1',
    title: 'Jour fixe',
    start: '2026-12-01T09:00:00Z',
    end: '2026-12-01T10:00:00Z',
    all_day: false,
    reminders: [],
    attendees: ['Lea Beispiel <lea@example.org>', 'bo@example.org'],
    etag: '"1"',
    invites_by_file: true,
    ...extra,
  }) as CalendarEvent;

async function shown(event: CalendarEvent) {
  const { GuestAnswers } = await import('./GuestAnswers');
  render(<GuestAnswers event={event} />);
  await act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));
}

describe('GuestAnswers', () => {
  it('names each guest with their answer in one note', async () => {
    invokeMock.mockResolvedValue([
      {
        guest: 'Lea Beispiel <lea@example.org>',
        address: 'lea@example.org',
        name: 'Lea Beispiel',
        status: 'accepted',
      },
      { guest: 'bo@example.org', address: 'bo@example.org', status: 'needs-action' },
    ]);
    await shown(meeting());
    expect(invokeMock).toHaveBeenCalledWith('invitation_guest_answers', {
      event: meeting(),
      occurrence: null,
    });
    const note = screen.getByText(
      'Antworten der Gäste: Lea Beispiel: zugesagt; bo@example.org: noch keine Antwort.',
    );
    // One stop, read whole in the dialog's focus mode.
    expect(note.getAttribute('tabindex')).toBe('0');
  });

  it('asks for the occurrence an expanded row shows', async () => {
    // Review round 6: what is kept for one occurrence counts there.
    invokeMock.mockResolvedValue([]);
    const occurrence = meeting({
      id: 'series-1@2026-12-08T09:00:00.000Z',
      series_id: 'series-1',
      occurrence_start: '2026-12-08T09:00:00.000Z',
    } as Partial<CalendarEvent>);
    await shown(occurrence);
    expect(invokeMock).toHaveBeenCalledWith('invitation_guest_answers', {
      event: occurrence,
      occurrence: '2026-12-08T09:00:00.000Z',
    });
  });

  it('asks nothing for a meeting its provider invites to', async () => {
    await shown(meeting({ invites_by_file: false }));
    expect(invokeMock).not.toHaveBeenCalled();
    expect(screen.queryByText(/Antworten der Gäste/)).toBeNull();
  });

  it('says when the answers could not be read', async () => {
    invokeMock.mockRejectedValue({ code: 'internal', message: 'locked' });
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    await shown(meeting());
    expect(screen.getByText('Die Antworten der Gäste ließen sich nicht laden.')).toBeTruthy();
    warn.mockRestore();
  });
});
