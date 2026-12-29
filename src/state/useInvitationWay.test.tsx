import { expect, it } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';
import { hostTold } from '@aperio/shared';

import { stored } from '../testing/settingsHost';
import { useInvitationWay } from './useInvitationWay';

it('stays with the way a form opened with, and takes another one for the next form', async () => {
  stored.calendars = { work: { invitation_way: 'file' } };
  const calendar = { supports_scheduling: true, invites_by_file: true };
  const { result } = renderHook(() =>
    useInvitationWay({
      calendarId: 'work',
      calendar,
      original: null,
      attendees: ['ana@example.org'],
    }),
  );
  await waitFor(() => expect(result.current.way).toBe('file'));
  // Chosen on another device meanwhile.
  stored.calendars = { work: { invitation_way: 'provider' } };
  await act(async () => hostTold({ kind: 'settings', of: ['invitations.lastWay'] }));
  expect(result.current.way).toBe('file');
  act(() => result.current.reset());
  await waitFor(() => expect(result.current.way).toBe('provider'));
});
