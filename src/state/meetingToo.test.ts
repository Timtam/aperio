import { beforeEach, describe, expect, it, vi } from 'vitest';

import { meetingTooChoice, meetingTooMessage, meetingTooReader } from '@aperio/shared';

import i18n from '../i18n';
import { anEvent } from '../testing/pendingChanges';

/** What the deletion of an event asks about its meeting
 *  (`shared/meetingRemoval.ts`): both devices read and say it here. */

const ask = vi.fn();
const accounts = vi.fn();
const warn = vi.fn();
const read = meetingTooReader({ ask, accounts, warn });
const de = i18n.getFixedT('de') as unknown as (
  key: string,
  values?: Record<string, unknown>,
) => string;

beforeEach(() => {
  ask.mockReset().mockResolvedValue({
    account_id: 'w',
    preselected: true,
    tells_guests: false,
    more: 0,
  });
  accounts
    .mockReset()
    .mockResolvedValue([{ id: 'w', adapter_kind: 'webex', kind_short_name: 'Webex' }]);
  warn.mockReset();
});

describe('the meeting that can go with its event', () => {
  it('is asked for under the id of the series, and named by its provider', async () => {
    const occurrence = { ...anEvent({ id: 'event-1' }), series_id: 'event-1' };
    expect(await read(occurrence)).toEqual({
      service: 'Webex',
      preselected: true,
      tellsGuests: false,
      more: 0,
    });
    const override = anEvent({ id: 'event-1::rid::2026-12-24T08:30:00Z' });
    await read(override);
    expect(ask.mock.calls).toEqual([
      [{ event_id: 'event-1', calendar_id: 'cal-1' }],
      [{ event_id: 'event-1', calendar_id: 'cal-1' }],
    ]);
  });

  it('is none where Aperio knows of none, and none of an account that is gone', async () => {
    ask.mockResolvedValueOnce(null);
    expect(await read(anEvent())).toBeNull();
    expect(accounts).not.toHaveBeenCalled();
    accounts.mockResolvedValueOnce([]);
    expect(await read(anEvent())).toBeNull();
    expect(warn).not.toHaveBeenCalled();
  });

  it('does not keep the event from being deleted where it cannot be read', async () => {
    ask.mockRejectedValueOnce(new Error('locked'));
    expect(await read(anEvent())).toBeNull();
    expect(warn).toHaveBeenCalledTimes(1);
  });

  it('is asked about in words, with who tells the guests', () => {
    const made = { service: 'Webex', preselected: true, tellsGuests: false, more: 0 };
    expect(meetingTooChoice(made, de)).toEqual({ label: 'Webex-Meeting auch löschen' });
    expect(meetingTooMessage(made, 'Planung', de)).toBe(
      'Aperio hat für „Planung" ein Webex-Meeting erzeugt. Soll es mit gelöscht werden?',
    );
    const linked = { service: 'Webex', preselected: false, tellsGuests: true, more: 0 };
    expect(meetingTooChoice({ ...linked, goesWith: 'series' }, de)).toEqual({
      label: 'Webex-Meeting auch löschen, wenn die ganze Serie gelöscht wird',
      note: 'Webex schickt den Teilnehmern dann selbst eine Absage.',
    });
    expect(meetingTooMessage(linked, 'Planung', de)).toBe(
      'Zu „Planung" gehört ein Webex-Meeting. Soll es mit gelöscht werden? ' +
        'Webex schickt den Teilnehmern dann selbst eine Absage.',
    );
  });

  it('of one date is its own alone', async () => {
    const slot = '2026-12-24T08:30:00.000Z';
    const own = { event_id: 'event-1::rid::2026-12-24T08:30:00Z', calendar_id: 'cal-1' };
    const occurrence = {
      ...anEvent({ id: 'event-1' }),
      series_id: 'event-1',
      occurrence_start: slot,
    };
    await read(occurrence, 'occurrence');
    await read(anEvent({ id: own.event_id }), 'occurrence');
    expect(ask.mock.calls).toEqual([[own], [own]]);
  });

  it('is read for both where the deletion still asks how far it reaches', async () => {
    const date = anEvent({ id: 'event-1::rid::2026-12-24T08:30:00Z' });
    const series = { event_id: 'event-1', calendar_id: 'cal-1' };
    const own = { event_id: date.id, calendar_id: 'cal-1' };
    // The date has one of its own: it goes with the date and with the series.
    expect(await read(date, 'asked')).toMatchObject({ goesWith: 'date_or_series' });
    expect(ask.mock.calls).toEqual(expect.arrayContaining([[series], [own]]));
    // Only the series has one.
    ask.mockImplementation((at: { event_id: string }) =>
      Promise.resolve(
        at.event_id === 'event-1'
          ? { account_id: 'w', preselected: true, tells_guests: false, more: 0 }
          : null,
      ),
    );
    expect(await read(date, 'asked')).toMatchObject({ goesWith: 'series' });
  });

  it('says how many more go with it', () => {
    const made = { service: 'Webex', preselected: true, tellsGuests: false, more: 2 };
    expect(meetingTooChoice(made, de).note).toMatch(/2/);
    expect(meetingTooMessage(made, 'Planung', de)).toMatch(/2/);
  });
});
