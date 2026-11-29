import { describe, expect, it } from 'vitest';
import {
  invitationOffer,
  isMailAddress,
  knownReplyAddresses,
  parseAddressList,
  REPLY_ADDRESSES_KEPT,
  replyAddressOffers,
  occurrenceUpdateOffer,
  removedGuests,
  replyToPrefKey,
  sendsAfterSave,
  sendsByFile,
  withUsedAddress,
} from '@aperio/shared';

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
    // Left its series, or never invited by file: nothing.
    expect(occurrenceUpdateOffer(moved, before, false)).toBeNull();
    expect(
      occurrenceUpdateOffer(
        { ...moved, invites_by_file: false },
        { ...before, invites_by_file: false },
        true,
      ),
    ).toBeNull();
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
        { ...meeting, recurrence: { rrule: 'FREQ=WEEKLY', exceptions: [], tzid: null } },
        meeting,
      ),
    ).toBe('update');
    // Nothing the guests see: nothing to send.
    expect(invitationOffer({ ...meeting }, meeting)).toBeNull();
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
