import { describe, expect, it } from 'vitest';
import {
  asksInvitationWay,
  attendeeNotice,
  cancellationNotice,
  effectiveInvitationWay,
  initialInvitationWay,
  invitationWayNow,
  invitationWayPrefKey,
  invitationWays,
  parseInvitationWay,
  providerWayLabel,
  savesInvitesByFile,
  sendsInvitations,
  settledWayNote,
} from '@aperio/shared';

// Who sends a meeting's invitations (DESIGN-invitation-file.md, E1, E5, E6).
describe('invitationWays', () => {
  it('offers what the calendar can do, the provider first', () => {
    const both = { supports_scheduling: true, invites_by_file: true };
    expect(invitationWays(both, false)).toEqual(['provider', 'file']);
    // A local calendar: nothing there mails anyone.
    expect(invitationWays({ supports_scheduling: false, invites_by_file: true }, false)).toEqual([
      'file',
    ]);
    // Microsoft 365: Graph always mails the attendees.
    expect(invitationWays({ supports_scheduling: true }, false)).toEqual(['provider']);
    expect(invitationWays(null, false)).toEqual([]);
    // Someone else's meeting: not the account's to send.
    expect(invitationWays(both, true)).toEqual([]);
  });
});

describe('initialInvitationWay', () => {
  const both = ['provider', 'file'] as const;
  const guests = { attendees: ['ana@example.org'] };

  it('keeps a meeting’s own way', () => {
    expect(
      initialInvitationWay({
        ways: both,
        original: { ...guests, invites_by_file: true },
        last: 'provider',
      }),
    ).toBe('file');
    expect(initialInvitationWay({ ways: both, original: guests, last: 'file' })).toBe('provider');
  });

  it('takes the calendar’s last way for anything without guests yet (E6)', () => {
    expect(initialInvitationWay({ ways: both, original: null, last: 'file' })).toBe('file');
    expect(initialInvitationWay({ ways: both, original: { attendees: [] }, last: 'file' })).toBe(
      'file',
    );
    expect(initialInvitationWay({ ways: both, original: null, last: null })).toBe('provider');
    // A remembered way the calendar no longer offers is no choice.
    expect(initialInvitationWay({ ways: ['provider'], original: null, last: 'file' })).toBe(
      'provider',
    );
  });

  it('is the only way, or none, for anything without guests yet', () => {
    expect(initialInvitationWay({ ways: ['file'], original: null, last: 'provider' })).toBe('file');
    expect(initialInvitationWay({ ways: [], original: null, last: 'file' })).toBeNull();
  });

  it('keeps a saved meeting’s own way even where the calendar offers only another', () => {
    // A CalDAV meeting with an ORGANIZER on a server that does not schedule
    // (review round 1, finding 16).
    expect(initialInvitationWay({ ways: ['file'], original: guests, last: 'file' })).toBe(
      'provider',
    );
    expect(
      invitationWayNow({
        ways: ['file'],
        original: { ...guests, calendar_id: 'cal-1' },
        calendarId: 'cal-1',
        picked: null,
        last: null,
      }),
    ).toBe('provider');
  });
});

describe('invitationWayNow', () => {
  const byFile = { attendees: ['ana@example.org'], invites_by_file: true, calendar_id: 'cal-1' };

  it('holds a meeting’s way in its calendar, and maps it in another', () => {
    const both = ['provider', 'file'] as const;
    expect(
      invitationWayNow({ ways: both, original: byFile, calendarId: 'cal-1', picked: null, last: null }),
    ).toBe('file');
    // Moved to Microsoft 365: the provider's way.
    expect(
      invitationWayNow({
        ways: ['provider'],
        original: byFile,
        calendarId: 'cal-365',
        picked: null,
        last: null,
      }),
    ).toBe('provider');
    // Moved to a local calendar: the file.
    expect(
      invitationWayNow({
        ways: ['file'],
        original: { ...byFile, invites_by_file: false },
        calendarId: 'cal-local',
        picked: null,
        last: null,
      }),
    ).toBe('file');
    // A pick holds where offered.
    expect(
      invitationWayNow({ ways: both, original: null, calendarId: 'cal-1', picked: 'file', last: 'provider' }),
    ).toBe('file');
    expect(
      invitationWayNow({ ways: [], original: null, calendarId: 'cal-1', picked: 'file', last: null }),
    ).toBeNull();
  });

  it('offers one occurrence of a series not invited by file only the provider’s way', () => {
    // Review round 1, finding 3.
    const both = { supports_scheduling: true, invites_by_file: true };
    expect(invitationWays(both, false, true)).toEqual(['provider']);
    // A local calendar has no provider way to fall back on.
    expect(invitationWays({ invites_by_file: true }, false, true)).toEqual(['file']);
  });
});

describe('the way a save takes', () => {
  it('writes the file way with guests', () => {
    expect(savesInvitesByFile('file', ['ana@example.org'], null)).toBe(true);
    expect(savesInvitesByFile('file', [], null)).toBe(false);
    expect(savesInvitesByFile('provider', ['ana@example.org'], null)).toBe(false);
    expect(savesInvitesByFile(null, ['ana@example.org'], null)).toBe(false);
    expect(effectiveInvitationWay(['provider'], 'file')).toBe('provider');
    expect(effectiveInvitationWay([], 'file')).toBeNull();
  });

  it('stays the file’s when the last guest of a meeting invited by file goes', () => {
    // Review round 1, finding 1: else the provider is asked to notify.
    const original = { attendees: ['ana@example.org'], invites_by_file: true };
    expect(savesInvitesByFile('file', [], original)).toBe(true);
    expect(
      attendeeNotice({
        calendar: { supports_scheduling: true },
        attendees: [],
        original,
        byFile: savesInvitesByFile('file', [], original),
      }),
    ).toBe('byFile');
  });

  it('asks only where the calendar offers both and someone is invited', () => {
    expect(asksInvitationWay(['provider', 'file'], ['ana@example.org'], null)).toBe(true);
    expect(asksInvitationWay(['provider', 'file'], [], null)).toBe(false);
    expect(asksInvitationWay(['file'], ['ana@example.org'], null)).toBe(false);
    // Guests added to a saved appointment that had none: still asked.
    expect(
      asksInvitationWay(['provider', 'file'], ['ana@example.org'], { attendees: [] }),
    ).toBe(true);
  });

  it('settles the way once a meeting is saved with guests', () => {
    const both = ['provider', 'file'] as const;
    const saved = { attendees: ['ana@example.org'], invites_by_file: true };
    expect(asksInvitationWay(both, ['ana@example.org', 'bo@example.org'], saved)).toBe(false);
    expect(settledWayNote(both, 'file', ['ana@example.org'], saved)).toBe(
      'dialogs.event.invitationWay.settledByFile',
    );
    // The provider's way: its own notice speaks.
    expect(
      settledWayNote(both, 'provider', ['ana@example.org'], { attendees: ['ana@example.org'] }),
    ).toBeNull();
    // A local calendar, where the file is the only way: nothing to tell apart.
    expect(settledWayNote(['file'], 'file', ['ana@example.org'], saved)).toBeNull();
    // Not settled yet: the choice is there instead.
    expect(settledWayNote(both, 'file', ['ana@example.org'], null)).toBeNull();
  });
});

describe('the stored way', () => {
  it('is a synced per-calendar preference', () => {
    expect(invitationWayPrefKey('cal-1')).toBe('calendar.cal-1.invitationWay');
    expect(parseInvitationWay('file')).toBe('file');
    expect(parseInvitationWay('provider')).toBe('provider');
    expect(parseInvitationWay('mail')).toBeNull();
    expect(parseInvitationWay(null)).toBeNull();
  });
});

describe('providerWayLabel', () => {
  it('names the service where the adapter knows it', () => {
    expect(providerWayLabel({ notifier_name: 'iCloud' })).toEqual({
      key: 'dialogs.event.invitationWay.byProviderNamed',
      values: { service: 'iCloud' },
    });
    expect(providerWayLabel({ notifier_name: ' ' })).toEqual({
      key: 'dialogs.event.invitationWay.byProvider',
      values: {},
    });
  });
});

describe('the notice for a meeting invited by file', () => {
  const offers = { supports_scheduling: true };
  const always = { supports_scheduling: true, always_notifies_attendees: true };
  const guests = ['ana@example.org'];

  it('neither switches nor speaks for the provider, which tells nobody', () => {
    for (const calendar of [offers, always, { supports_scheduling: false }]) {
      expect(attendeeNotice({ calendar, attendees: guests, original: null, byFile: true })).toBe(
        'byFile',
      );
    }
    expect(sendsInvitations('byFile', true)).toBe(false);
    // Nobody invited, or someone else's meeting: nothing to say at all.
    expect(attendeeNotice({ calendar: always, attendees: [], original: null, byFile: true })).toBe(
      'none',
    );
    expect(
      attendeeNotice({
        calendar: always,
        attendees: guests,
        original: { organized_elsewhere: true },
        byFile: true,
      }),
    ).toBe('none');
  });

  it('cancels nothing through the provider', () => {
    expect(cancellationNotice(always, { attendees: guests, invites_by_file: true })).toBe('byFile');
    expect(cancellationNotice(always, { attendees: guests })).toBe('always');
  });
});
