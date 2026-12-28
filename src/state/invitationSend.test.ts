import { describe, expect, it } from 'vitest';
import {
  goneFields,
  goneOccurrences,
  invitationOffer,
  isMailAddress,
  mailAddressee,
  knownReplyAddresses,
  parseAddressList,
  readGoneOccurrences,
  REPLY_ADDRESSES_KEPT,
  replyAddressOffers,
  occurrenceUpdateOffer,
  ownMailsSentence,
  removedGuests,
  sentMailsSentence,
  replyToPrefKey,
  sendsAfterSave,
  sendsByFile,
  withUsedAddress,
  type MailPlan,
} from '@aperio/shared';
import i18n from '../i18n';

// Cancellations to removed guests (DESIGN-invitation-file.md, stage 7).
describe('removedGuests and sendsAfterSave', () => {
  const meeting = {
    title: 'Planning',
    start: '2026-12-14T09:00:00Z',
    end: '2026-12-14T10:00:00Z',
    attendees: ['Ana <ana@example.org>', 'bo@example.org'],
    invites_by_file: true,
  };

  it('names the guests a save took off, by address', () => {
    const saved = { ...meeting, attendees: ['ANA@example.org'] };
    expect(removedGuests(saved, meeting)).toEqual(['bo@example.org']);
    // The same address under a new name is the same guest.
    const renamed = { ...meeting, attendees: ['Ana B. <ana@example.org>', 'bo@example.org'] };
    expect(removedGuests(renamed, meeting)).toEqual([]);
    // The last guests removed: the meeting reads as not invited by file now,
    // but they had the file.
    expect(removedGuests({ ...meeting, attendees: [], invites_by_file: false }, meeting)).toEqual([
      'Ana <ana@example.org>',
      'bo@example.org',
    ]);
  });

  it('names nobody where the provider invited before', () => {
    const saved = { ...meeting, attendees: ['ana@example.org'] };
    expect(removedGuests(saved, { ...meeting, invites_by_file: false })).toEqual([]);
    expect(removedGuests(saved, null)).toEqual([]);
    // Switched to the provider in the same save: the provider never invited
    // Bo, so the cancellation still comes from the file (review round 6).
    expect(removedGuests({ ...saved, invites_by_file: false }, meeting)).toEqual([
      'bo@example.org',
    ]);
  });

  it('offers the series update after a change to one occurrence, and only then', () => {
    const before = {
      ...meeting,
      start: '2026-12-14T09:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
    };
    const landed = { ...meeting, start: '2026-12-14T09:00:00Z', recurrence: null };
    // The rule the expanded row carries, and another spelling of the same
    // instant, are no change.
    expect(occurrenceUpdateOffer(landed, before, true)).toBeNull();
    // Nor are the series' zones the expanded row carries and a row of the
    // occurrence read before its provider carried them does not (T1, T9).
    expect(
      occurrenceUpdateOffer(
        { ...landed, tzid: null, end_tzid: null },
        { ...before, tzid: 'Europe/Berlin', end_tzid: 'America/New_York' },
        true,
      ),
    ).toBeNull();
    const moved = { ...landed, start: '2026-12-14T10:00:00Z' };
    // The update carries the occurrence as the guests know it: its series is
    // read again on sending, and its guests are whom it goes to (round 7).
    expect(occurrenceUpdateOffer(moved, before, true)).toEqual({ event: before, offer: 'update' });
    // Its last guest taken off: the others still hear of it.
    const empty = { ...landed, attendees: [], invites_by_file: false };
    expect(occurrenceUpdateOffer(empty, before, true)).toEqual({ event: before, offer: 'update' });
    // A surface may offer another row than the one it compares with.
    const series = { ...before, start: '2026-12-07T09:00:00Z' };
    expect(occurrenceUpdateOffer(moved, before, true, series)).toEqual({
      event: series,
      offer: 'update',
    });
    // Only its zone changed, the instants kept: the guests hear of it too
    // (E14), by the zones the editor wrote.
    const onBerlin = { ...before, tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' };
    const tokyo = { tzid: 'Asia/Tokyo', end_tzid: 'Asia/Tokyo' };
    expect(occurrenceUpdateOffer(landed, onBerlin, true, onBerlin, null, tokyo)).toEqual({
      event: onBerlin,
      offer: 'update',
    });
    // The end alone on another clock is a change too.
    expect(
      occurrenceUpdateOffer(landed, onBerlin, true, onBerlin, null, {
        tzid: 'Europe/Berlin',
        end_tzid: 'Asia/Tokyo',
      }),
    ).toEqual({ event: onBerlin, offer: 'update' });
    // Read as clocks: another name of the same zone, or a UTC name for none,
    // is no change.
    const onKiev = { ...before, tzid: 'Europe/Kiev', end_tzid: 'Europe/Kiev' };
    expect(
      occurrenceUpdateOffer(landed, onKiev, true, onKiev, null, {
        tzid: 'Europe/Kyiv',
        end_tzid: 'Europe/Kyiv',
      }),
    ).toBeNull();
    const onUtc = { ...before, tzid: 'Etc/UTC', end_tzid: 'UTC' };
    expect(
      occurrenceUpdateOffer(landed, onUtc, true, onUtc, null, { tzid: null, end_tzid: null }),
    ).toBeNull();
    // Left its series, or never invited by file: nothing.
    expect(occurrenceUpdateOffer(moved, before, false)).toBeNull();
    expect(occurrenceUpdateOffer(landed, onBerlin, false, onBerlin, null, tokyo)).toBeNull();
    expect(
      occurrenceUpdateOffer(
        { ...moved, invites_by_file: false },
        { ...before, invites_by_file: false },
        true,
      ),
    ).toBeNull();
  });

  it('cancels an occurrence to a guest taken off it alone, then offers the update', () => {
    const before = {
      ...meeting,
      start: '2026-12-21T09:00:00.000Z',
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
    };
    const landed = { ...before, attendees: ['Ana <ana@example.org>'], recurrence: null };
    expect(
      occurrenceUpdateOffer(landed, before, true, before, '2026-12-21T09:00:00.000Z'),
    ).toEqual({
      event: before,
      offer: 'cancel',
      to: ['bo@example.org'],
      occurrence: {
        slot: '2026-12-21T09:00:00.000Z',
        row: { ...before, attendees: ['bo@example.org'] },
      },
      then: { event: before, offer: 'update' },
    });
    // Without the slot nobody can be told which occurrence: the update alone.
    expect(occurrenceUpdateOffer(landed, before, true)).toEqual({ event: before, offer: 'update' });
  });

  it('offers the cancellation first, then the update', () => {
    const saved = { ...meeting, attendees: ['Ana <ana@example.org>'] };
    expect(sendsAfterSave(saved, meeting)).toEqual({
      event: saved,
      offer: 'cancel',
      to: ['bo@example.org'],
      then: { event: saved, offer: 'update' },
    });
    const empty = { ...meeting, attendees: [], invites_by_file: false };
    expect(sendsAfterSave(empty, meeting)).toEqual({
      event: empty,
      offer: 'cancel',
      to: meeting.attendees,
      then: null,
    });
    const moved = { ...meeting, start: '2026-12-14T10:00:00Z', end: '2026-12-14T11:00:00Z' };
    expect(sendsAfterSave(moved, meeting)).toEqual({ event: moved, offer: 'update' });
    expect(sendsAfterSave({ ...meeting }, meeting)).toBeNull();
  });
});

// Sending an invitation as a file (DESIGN-invitation-file.md, E9, E11).
describe('invitationOffer', () => {
  const meeting = {
    title: 'Planning',
    start: '2026-12-14T09:00:00Z',
    end: '2026-12-14T10:00:00Z',
    all_day: false,
    location: null,
    description: null,
    recurrence: null,
    attendees: ['ana@example.org'],
    invites_by_file: true,
  };

  it('offers the invitation where the guests have had none this way', () => {
    expect(invitationOffer(meeting, null)).toBe('invite');
    // First guests on a saved appointment.
    expect(invitationOffer(meeting, { ...meeting, attendees: [] })).toBe('invite');
    // Switched from the provider to the file.
    expect(invitationOffer(meeting, { ...meeting, invites_by_file: false })).toBe('invite');
  });

  it('offers an update where something the guests see changed', () => {
    expect(invitationOffer({ ...meeting, start: '2026-12-14T10:00:00Z' }, meeting)).toBe('update');
    expect(invitationOffer({ ...meeting, location: 'Room 2' }, meeting)).toBe('update');
    expect(
      invitationOffer({ ...meeting, attendees: ['ana@example.org', 'bo@example.org'] }, meeting),
    ).toBe('update');
    expect(
      invitationOffer(
        { ...meeting, recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] } },
        meeting,
      ),
    ).toBe('update');
    // Nothing the guests see: nothing to send.
    expect(invitationOffer({ ...meeting }, meeting)).toBeNull();
  });

  it('offers an update where only the series’ zone changed (T1)', () => {
    // The zone sits beside the rule, and the guests' copy repeats on it.
    const series = {
      ...meeting,
      recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [] },
      tzid: 'Europe/Berlin',
    };
    expect(invitationOffer({ ...series, tzid: 'America/New_York' }, series)).toBe('update');
    expect(invitationOffer({ ...series, tzid: null }, series)).toBe('update');
    // Another spelling of the same clock is no change.
    expect(
      invitationOffer({ ...series, tzid: 'Asia/Calcutta' }, { ...series, tzid: 'Asia/Kolkata' }),
    ).toBeNull();
    expect(invitationOffer({ ...series, tzid: 'UTC' }, { ...series, tzid: null })).toBeNull();
  });

  it('offers an update where the zone of a single event or of its end changed (3a)', () => {
    // Every event with times carries its zones now, and the guests' copy
    // shows its times on them (DESIGN-event-time-zone.md, T1).
    const flight = { ...meeting, tzid: 'Europe/Berlin', end_tzid: 'America/New_York' };
    expect(invitationOffer(flight, flight)).toBeNull();
    expect(invitationOffer({ ...flight, tzid: 'Europe/London' }, flight)).toBe('update');
    expect(invitationOffer({ ...flight, end_tzid: 'America/Chicago' }, flight)).toBe('update');
    expect(invitationOffer({ ...flight, end_tzid: null }, flight)).toBe('update');
    // Another spelling of the same clock is no change, on either edge.
    expect(
      invitationOffer(
        { ...flight, tzid: 'UTC', end_tzid: 'Asia/Calcutta' },
        { ...flight, tzid: null, end_tzid: 'Asia/Kolkata' },
      ),
    ).toBeNull();
  });

  it('reads no zone on an all-day event', () => {
    // An all-day event has no zone (T2): what it carries is no change.
    const day = { ...meeting, all_day: true, tzid: 'Europe/Berlin', end_tzid: 'Europe/Berlin' };
    expect(invitationOffer({ ...day, tzid: null, end_tzid: 'America/New_York' }, day)).toBeNull();
  });

  it('offers nothing where the provider invites, or nobody is invited', () => {
    expect(invitationOffer({ ...meeting, invites_by_file: false }, null)).toBeNull();
    expect(invitationOffer({ ...meeting, attendees: [] }, null)).toBeNull();
  });

  it('sends only the account’s own meeting invited by file', () => {
    const offers = { invites_by_file: true, read_only: false };
    expect(sendsByFile(meeting, offers)).toBe(true);
    expect(sendsByFile({ ...meeting, organized_elsewhere: true }, offers)).toBe(false);
    expect(sendsByFile({ ...meeting, attendees: [] }, offers)).toBe(false);
    expect(sendsByFile({ ...meeting, invites_by_file: false }, offers)).toBe(false);
    expect(sendsByFile(null, offers)).toBe(false);
  });

  it('sends nothing from a calendar without that way, or one that is read-only', () => {
    // A feed's attendees without an ORGANIZER (review round 1, finding 6).
    expect(sendsByFile(meeting, { invites_by_file: false, read_only: true })).toBe(false);
    expect(sendsByFile(meeting, { invites_by_file: true, read_only: true })).toBe(false);
    expect(sendsByFile(meeting, undefined)).toBe(false);
  });
});

describe('reply addresses', () => {
  it('reads one mail address', () => {
    expect(isMailAddress(' me@example.com ')).toBe(true);
    expect(isMailAddress('Me <me@example.com>')).toBe(false);
    expect(isMailAddress('me at example.com')).toBe(false);
    expect(isMailAddress('')).toBe(false);
  });

  it('keeps the used ones newest first, once, and not too many', () => {
    expect(withUsedAddress(['a@x.org', 'b@x.org'], 'B@x.org')).toEqual(['B@x.org', 'a@x.org']);
    expect(withUsedAddress(['a@x.org'], 'not an address')).toEqual(['a@x.org']);
    const many = Array.from({ length: 20 }, (_, i) => `u${i}@x.org`);
    expect(withUsedAddress(many, 'new@x.org')).toHaveLength(REPLY_ADDRESSES_KEPT);
    expect(parseAddressList('["a@x.org", 3, "nope"]')).toEqual(['a@x.org']);
    expect(parseAddressList('{')).toEqual([]);
    expect(parseAddressList(null)).toEqual([]);
  });

  it('offers the accounts’ addresses first, then the used ones, each once', () => {
    const known = knownReplyAddresses(['me@example.com', null, 'Me@Example.com'], [
      'team@example.com',
      'me@example.com',
    ]);
    expect(known).toEqual(['me@example.com', 'team@example.com']);
    expect(replyAddressOffers(known, 'team')).toEqual(['team@example.com']);
    // The one already in the field is not offered again.
    expect(replyAddressOffers(known, 'me@example.com')).toEqual([]);
    expect(replyAddressOffers(known, '')).toEqual(known);
    expect(replyToPrefKey('cal-1')).toBe('calendar.cal-1.replyTo');
  });
});

describe('mails of their own (Toni, 2026-11-29)', () => {
  const de = i18n.getFixedT('de') as unknown as (
    key: string,
    vars?: Record<string, unknown>,
  ) => string;
  // Where the occurrence is now, as the surfaces word it.
  const when = (o: { start: string; all_day: boolean }) =>
    `[${o.start.slice(0, 10)}${o.all_day ? '' : ' ' + o.start.slice(11, 16)}]`;
  const plan = (over: Partial<MailPlan>): MailPlan => ({
    recipients: [],
    occurrences: [],
    cancel: false,
    left_out: [],
    ...over,
  });
  const series = plan({ recipients: [{ name: 'Ana', address: 'ana@example.org' }] });
  const bo = plan({
    recipients: [{ name: null, address: 'bo@example.org' }, { name: 'Carl', address: 'c@x.org' }],
    // Moved from the 21st to the 22nd: named where it is now.
    occurrences: [{ slot: '2026-12-21T09:00:00Z', start: '2026-12-22T14:00:00Z', all_day: false }],
  });
  const dora = plan({
    recipients: [{ name: 'Dora', address: 'd@x.org' }],
    occurrences: [{ slot: '2026-12-28T00:00:00Z', start: '2026-12-28T00:00:00Z', all_day: true }],
  });

  it('names a cancellation of its own as one', () => {
    const cut = { ...dora, cancel: true };
    expect(ownMailsSentence([series, cut], true, de, when)).toBe(
      'Dazu eine eigene Absage an Dora, nur für den Termin am [2026-12-28].',
    );
  });

  it('says each mail as what it is: an update also hands over cancellations', () => {
    const said = (kind: string, cancelled: boolean) => `<${cancelled ? 'cancel' : 'invite'} ${kind}>`;
    expect(
      sentMailsSentence(
        [
          { ...series, sent: 'handed' },
          { ...dora, cancel: true, sent: 'handed' },
        ],
        said,
        de,
        when,
      ),
    ).toBe('<invite handed> An Dora, für den Termin am [2026-12-28]: <cancel handed>');
  });

  it('names the guests of each single occurrence and where it is now', () => {
    expect(ownMailsSentence([series, bo, dora], false, de, when)).toBe(
      'Dazu eine eigene Einladung an bo@example.org und Carl, nur für den Termin am [2026-12-22 14:00]. ' +
        'Dazu eine eigene Einladung an Dora, nur für den Termin am [2026-12-28].',
    );
    expect(ownMailsSentence([series, bo], true, de, when)).toMatch(/^Dazu eine eigene Aktualisierung/);
    expect(ownMailsSentence([series], false, de, when)).toBe('');
  });

  it('says each mail, the further ones by their guests and occurrence', () => {
    const said = (kind: string) => `<${kind}>`;
    expect(
      sentMailsSentence(
        [
          { ...series, sent: 'handed' },
          { ...bo, sent: 'saved' },
        ],
        said,
        de,
        when,
      ),
    ).toBe('<handed> An bo@example.org und Carl, für den Termin am [2026-12-22 14:00]: <saved>');
    // One mail alone, even one limited to an occurrence, says just itself.
    expect(sentMailsSentence([{ ...bo, sent: 'handed' }], said, de, when)).toBe('<handed>');
  });

  it('names whom a further mail goes to, and for which occurrence', () => {
    expect(mailAddressee(bo, de, when)).toBe(
      'An bo@example.org und Carl, für den Termin am [2026-12-22 14:00]',
    );
    expect(mailAddressee(series, de, when)).toBe('An Ana');
  });

  // Toni, 2026-11-30: "Eigene Serienfassung".
  const leftOut = plan({
    recipients: [{ name: 'Lea', address: 'lea@example.org' }],
    left_out: [{ slot: '2026-12-21T09:00:00Z', start: '2026-12-22T14:00:00Z', all_day: false }],
  });

  it('names a series of their own, without the occurrences they were taken off', () => {
    // Lea is counted in the question already: her version replaces, not adds.
    expect(ownMailsSentence([series, leftOut, bo], true, de, when)).toBe(
      'Lea bekommt eine eigene Fassung der Serie, ohne den Termin am [2026-12-22 14:00]. ' +
        'Dazu eine eigene Aktualisierung an bo@example.org und Carl, nur für den Termin am [2026-12-22 14:00].',
    );
    const two = { ...leftOut, recipients: [...leftOut.recipients, { name: 'Max', address: 'max@example.org' }] };
    expect(ownMailsSentence([series, two], false, de, when)).toBe(
      'Lea und Max bekommen eine eigene Fassung der Serie, ohne den Termin am [2026-12-22 14:00].',
    );
    // Every guest of the series is off it: the one series mail says so.
    expect(ownMailsSentence([leftOut], true, de, when)).toBe(
      'Die Serie geht ohne den Termin am [2026-12-22 14:00] hinaus.',
    );
    // Two left out: plural (review round 3).
    const twice = {
      ...leftOut,
      left_out: [
        ...leftOut.left_out,
        { slot: '2026-12-28T09:00:00Z', start: '2026-12-28T09:00:00Z', all_day: false },
      ],
    };
    expect(ownMailsSentence([series, twice], true, de, when)).toBe(
      'Lea bekommt eine eigene Fassung der Serie, ohne die Termine am [2026-12-22 14:00] und [2026-12-28 09:00].',
    );
    expect(mailAddressee(twice, de, when)).toBe(
      'An Lea, ohne die Termine am [2026-12-22 14:00] und [2026-12-28 09:00]',
    );
    expect(mailAddressee(leftOut, de, when)).toBe(
      'An Lea, ohne den Termin am [2026-12-22 14:00]',
    );
    const said = (kind: string) => `<${kind}>`;
    expect(
      sentMailsSentence(
        [
          { ...series, sent: 'handed' },
          { ...leftOut, sent: 'handed' },
        ],
        said,
        de,
        when,
      ),
    ).toBe('<handed> An Lea, ohne den Termin am [2026-12-22 14:00]: <handed>');
  });

  it('names every version where none leaves nothing out (review round 2)', () => {
    const ana = plan({
      recipients: [{ name: 'Ana', address: 'ana@example.org' }],
      left_out: [{ slot: '2026-12-28T09:00:00Z', start: '2026-12-28T09:00:00Z', all_day: false }],
    });
    const bo = plan({
      recipients: [{ name: 'Bo', address: 'bo@example.org' }],
      left_out: [{ slot: '2026-12-21T09:00:00Z', start: '2026-12-21T09:00:00Z', all_day: false }],
    });
    // The core puts Bo's first (the earlier slot); both are named.
    expect(ownMailsSentence([bo, ana], true, de, when)).toBe(
      'Bo bekommt eine eigene Fassung der Serie, ohne den Termin am [2026-12-21 09:00]. ' +
        'Ana bekommt eine eigene Fassung der Serie, ohne den Termin am [2026-12-28 09:00].',
    );
    const said = (kind: string) => `<${kind}>`;
    expect(
      sentMailsSentence(
        [
          { ...bo, sent: 'handed' },
          { ...ana, sent: 'handed' },
        ],
        said,
        de,
        when,
      ),
    ).toBe(
      'An Bo, ohne den Termin am [2026-12-21 09:00]: <handed> ' +
        'An Ana, ohne den Termin am [2026-12-28 09:00]: <handed>',
    );
  });
});

describe('readGoneOccurrences', () => {
  const series = { recurrence: { rrule: 'FREQ=WEEKLY' } };
  const own = { id: 'S::rid::2026-12-14T09:00:00Z', attendees: ['carl@example.org'] };
  const later = { id: 'S::rid::2026-12-28T09:00:00Z', attendees: ['dora@example.org'] };

  it('takes what the read gives, from the cut on', async () => {
    const read = await readGoneOccurrences(series, '2026-12-21T09:00:00Z', async () => [own, later], () => {});
    expect(read).toEqual({ gone: [later], unread: false });
    expect(goneFields(read)).toEqual({ gone: [later] });
  });

  it('says a read that failed, and reads no single appointment', async () => {
    const warned: unknown[] = [];
    let asked = false;
    const read = await readGoneOccurrences(
      series,
      null,
      async () => {
        asked = true;
        throw new Error('offline');
      },
      (err) => warned.push(err),
    );
    expect(asked).toBe(true);
    expect(read).toEqual({ gone: [], unread: true });
    expect(goneFields(read)).toEqual({ goneUnread: true });
    expect(warned).toHaveLength(1);
    let single = false;
    expect(
      await readGoneOccurrences({ recurrence: null }, null, async () => {
        single = true;
        return [own];
      }, () => {}),
    ).toEqual({ gone: [], unread: false });
    expect(single).toBe(false);
  });
});

describe('goneOccurrences', () => {
  const row = (slot: string, guests: string[], cancelled = false) => ({
    id: `S:IID|CK::rid::${slot}`,
    attendees: guests,
    cancelled,
  });
  const rows = [
    { id: 'S:IID|CK', attendees: ['ana@example.org'] },
    row('2026-12-14T09:00:00Z', ['carl@example.org']),
    row('2026-12-21T09:00:00Z', ['dora@example.org']),
    row('2026-12-28T09:00:00Z', ['eve@example.org'], true),
    row('2027-01-04T09:00:00Z', ['Nobody']),
  ];

  it('takes every changed occurrence with an addressed guest from a deleted series', () => {
    expect(goneOccurrences(rows).map((r) => r.id)).toEqual([
      'S:IID|CK::rid::2026-12-14T09:00:00Z',
      'S:IID|CK::rid::2026-12-21T09:00:00Z',
    ]);
  });

  it('takes only those from the cut on', () => {
    expect(goneOccurrences(rows, '2026-12-21T09:00:00.000Z').map((r) => r.id)).toEqual([
      'S:IID|CK::rid::2026-12-21T09:00:00Z',
    ]);
  });
});
